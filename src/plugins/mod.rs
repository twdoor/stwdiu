pub(crate) mod catalog;
pub(crate) mod runtime;
#[cfg(test)]
pub(crate) mod test_fixtures;
pub(crate) mod ui;

use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, btree_map::Entry as MapEntry},
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
    rc::Rc,
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    export::ExportTemplate,
    templates::{
        RendererStyle, Template, TemplateField, TemplateRegistry, is_reserved_id, plugin_folders,
        valid_id,
    },
    vault::{Kind, visible_path},
};

use runtime::{CallInput, CallOutput, PluginRuntime};
use ui::UiNode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PluginSource {
    Global,
    Vault,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
pub(crate) enum Permission {
    #[serde(rename = "vault.read")]
    VaultRead,
    #[serde(rename = "vault.write")]
    VaultWrite,
    #[serde(rename = "editor.write")]
    EditorWrite,
}

impl Permission {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::VaultRead => "vault.read",
            Self::VaultWrite => "vault.write",
            Self::EditorWrite => "editor.write",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum CommandContext {
    #[default]
    Always,
    Vault,
    Document,
    Editor,
    Selection,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum ViewPlacement {
    #[default]
    Page,
    Panel,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SettingKind {
    String,
    Number { min: Option<f64>, max: Option<f64> },
    Boolean,
    Select(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(untagged)]
pub(crate) enum SettingValue {
    Bool(bool),
    Number(f64),
    String(String),
}

impl SettingValue {
    pub(crate) fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub(crate) fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub(crate) fn display_string(&self) -> String {
        match self {
            Self::Bool(b) => b.to_string(),
            Self::Number(n) => {
                if n.fract().abs() < 1e-9 {
                    format!("{}", *n as i64)
                } else {
                    format!("{n}")
                }
            }
            Self::String(s) => s.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct SettingSchema {
    pub(crate) key: String,
    pub(crate) label: String,
    pub(crate) description: String,
    pub(crate) kind: SettingKind,
    pub(crate) default: SettingValue,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub(crate) struct PluginCommand {
    pub(crate) id: String,
    pub(crate) full_id: String,
    pub(crate) plugin_id: String,
    pub(crate) plugin_name: String,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) icon: Option<String>,
    pub(crate) context: CommandContext,
    pub(crate) handler: Option<String>,
    pub(crate) insert: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct PluginViewDef {
    pub(crate) id: String,
    pub(crate) full_id: String,
    pub(crate) plugin_id: String,
    pub(crate) plugin_name: String,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) icon: Option<String>,
    pub(crate) placement: ViewPlacement,
    pub(crate) template: Option<String>,
    pub(crate) handler: String,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub(crate) struct PluginBlockDef {
    pub(crate) language: String,
    pub(crate) plugin_id: String,
    pub(crate) handler: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct PluginHooks {
    pub(crate) on_open: Option<String>,
    pub(crate) on_save: Option<String>,
    pub(crate) on_create: Option<String>,
}

impl PluginHooks {
    pub(crate) fn is_empty(&self) -> bool {
        self.on_open.is_none() && self.on_save.is_none() && self.on_create.is_none()
    }
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub(crate) struct PluginTheme {
    pub(crate) id: String,
    pub(crate) full_id: String,
    pub(crate) plugin_id: String,
    pub(crate) plugin_name: String,
    pub(crate) name: String,
    pub(crate) path: PathBuf,
    pub(crate) toml_source: String,
}

#[derive(Clone, Debug)]
pub(crate) struct PluginLoadError {
    pub(crate) folder: PathBuf,
    pub(crate) message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UntrustedVaultPlugin {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) folder: PathBuf,
    pub(crate) has_script: bool,
    pub(crate) permissions: Vec<Permission>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct PluginConfigStore {
    pub(crate) disabled: BTreeSet<String>,
    pub(crate) settings: BTreeMap<String, BTreeMap<String, SettingValue>>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) trusted_vaults: BTreeSet<String>,
}

pub(crate) fn canonical_vault_key(root: &Path) -> String {
    let resolved = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    resolved.to_string_lossy().into_owned()
}

impl PluginConfigStore {
    fn config_path(config_dir: &Path) -> PathBuf {
        config_dir.join("plugins.toml")
    }

    fn vault_config_path(vault_root: &Path) -> PathBuf {
        vault_root.join(".twome").join("plugins.toml")
    }

    pub(crate) fn is_vault_trusted(&self, vault_root: &Path) -> bool {
        let key = canonical_vault_key(vault_root);
        self.trusted_vaults.contains(&key)
    }

    pub(crate) fn load_file(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(raw) => toml::from_str(&raw).with_context(|| format!("Parse {}", path.display())),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(err).with_context(|| format!("Read {}", path.display())),
        }
    }

    pub(crate) fn load_merged(
        config_dir: &Path,
        vault_root: Option<&Path>,
        errors: &mut Vec<PluginLoadError>,
    ) -> Self {
        let global_path = Self::config_path(config_dir);
        let mut store = match Self::load_file(&global_path) {
            Ok(s) => s,
            Err(err) => {
                errors.push(PluginLoadError {
                    folder: global_path,
                    message: format!("{err:#}"),
                });
                Self::default()
            }
        };
        // Security invariant: vault trust is strictly device-local (global plugins.toml).
        // Never trust or merge disabled/settings from an untrusted vault's .twome/plugins.toml.
        if let Some(root) = vault_root
            && store.is_vault_trusted(root)
        {
            let vault_path = Self::vault_config_path(root);
            match Self::load_file(&vault_path) {
                Ok(vault_store) => {
                    store.disabled.extend(vault_store.disabled);
                    for (plugin_id, values) in vault_store.settings {
                        store.settings.entry(plugin_id).or_default().extend(values);
                    }
                }
                Err(err) => {
                    errors.push(PluginLoadError {
                        folder: vault_path,
                        message: format!("{err:#}"),
                    });
                }
            }
        }
        store
    }

    pub(crate) fn save_file(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let encoded = toml::to_string_pretty(self).context("Serialize plugins.toml")?;
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, encoded).with_context(|| format!("Write {}", tmp.display()))?;
        #[cfg(windows)]
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        fs::rename(&tmp, path).with_context(|| format!("Replace {}", path.display()))
    }
}

pub(crate) struct Plugin {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) author: Option<String>,
    pub(crate) plugin_version: Option<String>,
    #[allow(dead_code)]
    pub(crate) manifest_version: u32,
    pub(crate) icon: Option<String>,
    pub(crate) source: PluginSource,
    pub(crate) shadows_global: Option<PathBuf>,
    pub(crate) folder: PathBuf,
    pub(crate) enabled: bool,
    pub(crate) permissions: Vec<Permission>,
    pub(crate) templates: Vec<Template>,
    pub(crate) commands: Vec<PluginCommand>,
    pub(crate) views: Vec<PluginViewDef>,
    pub(crate) blocks: Vec<PluginBlockDef>,
    pub(crate) hooks: PluginHooks,
    pub(crate) themes: Vec<PluginTheme>,
    pub(crate) export_templates: Vec<ExportTemplate>,
    pub(crate) settings_schema: Vec<SettingSchema>,
    pub(crate) has_script: bool,
    entry_rel: Option<String>,
    runtime: Option<PluginRuntime>,
    pub(crate) state: RefCell<BTreeMap<String, serde_json::Value>>,
    pub(crate) last_error: RefCell<Option<String>>,
}

impl Plugin {
    pub(crate) fn capability_summary(&self) -> Vec<String> {
        let mut parts = Vec::new();
        if !self.templates.is_empty() {
            let n = self.templates.len();
            parts.push(if n == 1 {
                "1 template".into()
            } else {
                format!("{n} templates")
            });
        }
        if !self.commands.is_empty() {
            let n = self.commands.len();
            parts.push(if n == 1 {
                "1 command".into()
            } else {
                format!("{n} commands")
            });
        }
        if !self.views.is_empty() {
            let n = self.views.len();
            parts.push(if n == 1 {
                "1 view".into()
            } else {
                format!("{n} views")
            });
        }
        if !self.blocks.is_empty() {
            let n = self.blocks.len();
            parts.push(if n == 1 {
                "1 block".into()
            } else {
                format!("{n} blocks")
            });
        }
        if !self.themes.is_empty() {
            let n = self.themes.len();
            parts.push(if n == 1 {
                "1 theme".into()
            } else {
                format!("{n} themes")
            });
        }
        if !self.export_templates.is_empty() {
            let n = self.export_templates.len();
            parts.push(if n == 1 {
                "1 export style".into()
            } else {
                format!("{n} export styles")
            });
        }
        if !self.hooks.is_empty() {
            parts.push("hooks".into());
        }
        if self.has_script {
            parts.push("Lua".into());
        }
        parts
    }

    pub(crate) fn exec_command(
        &self,
        command: &PluginCommand,
        input: &CallInput<'_>,
    ) -> Result<CallOutput<Option<String>>> {
        if let Some(insert) = &command.insert {
            ensure!(
                self.permissions.contains(&Permission::EditorWrite),
                "Permission 'editor.write' is required for static insert command '{}'",
                command.full_id
            );
            return Ok(CallOutput {
                value: None,
                effects: vec![runtime::PluginEffect::InsertText(insert.clone())],
                state_changed: false,
            });
        }
        let handler = command
            .handler
            .as_deref()
            .context("Command has neither a Lua handler nor static insert text")?;
        let runtime = self
            .runtime
            .as_ref()
            .context("Plugin declares a Lua handler but has no script entry")?;
        let res = runtime.exec_command(handler, input);
        self.record_runtime_result(&res);
        res
    }

    pub(crate) fn render_view(
        &self,
        view: &PluginViewDef,
        input: &CallInput<'_>,
    ) -> Result<CallOutput<UiNode>> {
        let runtime = self
            .runtime
            .as_ref()
            .context("Plugin view requires a Lua script entry")?;
        let res = runtime.render_view(&view.handler, input);
        self.record_runtime_result(&res);
        res
    }

    pub(crate) fn handle_view_action(
        &self,
        action: &str,
        payload: Option<&str>,
        input: &CallInput<'_>,
    ) -> Result<CallOutput<()>> {
        let runtime = self
            .runtime
            .as_ref()
            .context("Plugin action requires a Lua script entry")?;
        let res = runtime.handle_view_action(action, payload, input);
        self.record_runtime_result(&res);
        res
    }

    pub(crate) fn render_block(
        &self,
        block: &PluginBlockDef,
        source: &str,
        input: &CallInput<'_>,
    ) -> Result<CallOutput<UiNode>> {
        let runtime = self
            .runtime
            .as_ref()
            .context("Plugin block renderer requires a Lua script entry")?;
        let res = runtime.render_block(&block.handler, source, input);
        self.record_runtime_result(&res);
        res
    }

    pub(crate) fn run_hook(
        &self,
        handler: &str,
        input: &CallInput<'_>,
    ) -> Result<CallOutput<()>> {
        let runtime = self
            .runtime
            .as_ref()
            .context("Plugin hook requires a Lua script entry")?;
        let res = runtime.run_hook(handler, input);
        self.record_runtime_result(&res);
        res
    }

    fn record_runtime_result<T>(&self, result: &Result<T>) {
        match result {
            Ok(_) => *self.last_error.borrow_mut() = None,
            Err(err) => *self.last_error.borrow_mut() = Some(format!("{err:#}")),
        }
    }

    pub(crate) fn save_state(&self, vault_root: &Path) -> Result<()> {
        let path = plugin_state_path(vault_root, &self.id);
        let data = self.state.borrow();
        if data.is_empty() {
            if path.is_file() {
                let _ = fs::remove_file(&path);
            }
            return Ok(());
        }
        let json = serde_json::to_string_pretty(&*data)?;
        ensure!(
            json.len() <= runtime::MAX_STATE_JSON_BYTES,
            "Plugin state for '{}' exceeds {} bytes",
            self.id,
            runtime::MAX_STATE_JSON_BYTES
        );
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        #[cfg(windows)]
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
        fs::rename(&tmp, &path)?;
        Ok(())
    }
}

fn plugin_state_path(vault_root: &Path, plugin_id: &str) -> PathBuf {
    let safe: String = plugin_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    vault_root
        .join(".twome")
        .join("plugin-data")
        .join(format!("{safe}.json"))
}

fn load_plugin_state(vault_root: &Path, plugin_id: &str) -> BTreeMap<String, serde_json::Value> {
    let path = plugin_state_path(vault_root, plugin_id);
    let Ok(meta) = fs::metadata(&path) else {
        return BTreeMap::new();
    };
    if meta.len() as usize > runtime::MAX_STATE_JSON_BYTES {
        return BTreeMap::new();
    }
    fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub(crate) struct PluginRegistry {
    pub(crate) plugins: Vec<Plugin>,
    pub(crate) errors: Vec<PluginLoadError>,
    pub(crate) untrusted_vault_plugins: Vec<UntrustedVaultPlugin>,
    pub(crate) vault_trusted: bool,
    pub(crate) config: PluginConfigStore,
    pub(crate) revision: Rc<()>,
}

impl Default for PluginRegistry {
    fn default() -> Self {
        Self {
            plugins: Vec::new(),
            errors: Vec::new(),
            untrusted_vault_plugins: Vec::new(),
            vault_trusted: false,
            config: PluginConfigStore::default(),
            revision: Rc::new(()),
        }
    }
}

impl PluginRegistry {
    pub(crate) fn load(config_dir: &Path, vault_root: Option<&Path>) -> Self {
        let mut errors = Vec::new();
        let config = PluginConfigStore::load_merged(config_dir, vault_root, &mut errors);
        let mut by_id: BTreeMap<String, Plugin> = BTreeMap::new();
        let mut untrusted_vault_plugins = Vec::new();
        let vault_trusted = vault_root.is_some_and(|root| config.is_vault_trusted(root));

        let global_dir = config_dir.join("plugins");
        load_scope(
            &global_dir,
            PluginSource::Global,
            &config,
            &mut by_id,
            &mut errors,
        );

        if let Some(root) = vault_root {
            let vault_dir = root.join(".twome").join("plugins");
            if vault_trusted {
                load_scope(
                    &vault_dir,
                    PluginSource::Vault,
                    &config,
                    &mut by_id,
                    &mut errors,
                );
            } else {
                untrusted_vault_plugins = inspect_untrusted_vault_plugins(&vault_dir);
            }
        }

        // Reject colliding template IDs across separate enabled plugins.
        let mut seen_templates: BTreeMap<String, String> = BTreeMap::new();
        for plugin in by_id.values_mut().filter(|p| p.enabled) {
            plugin.templates.retain(|tpl| {
                let tid = tpl.id.as_ref().to_owned();
                if let Some(owner) = seen_templates.get(&tid)
                    && owner != &plugin.id
                {
                    errors.push(PluginLoadError {
                        folder: plugin.folder.clone(),
                        message: format!(
                            "duplicate template ID {tid} (already provided by {owner})"
                        ),
                    });
                    return false;
                }
                seen_templates.insert(tid, plugin.id.clone());
                true
            });
        }

        if let Some(root) = vault_root {
            for plugin in by_id.values_mut() {
                let saved = load_plugin_state(root, &plugin.id);
                if !saved.is_empty() {
                    *plugin.state.borrow_mut() = saved;
                }
            }
        }

        Self {
            plugins: by_id.into_values().collect(),
            errors,
            untrusted_vault_plugins,
            vault_trusted,
            config,
            revision: Rc::new(()),
        }
    }

    pub(crate) fn set_vault_trusted(
        config_dir: &Path,
        vault_root: &Path,
        trusted: bool,
    ) -> Result<()> {
        let path = PluginConfigStore::config_path(config_dir);
        let mut store = PluginConfigStore::load_file(&path)?;
        let key = canonical_vault_key(vault_root);
        if trusted {
            store.trusted_vaults.insert(key);
        } else {
            store.trusted_vaults.remove(&key);
        }
        store.save_file(&path)
    }

    pub(crate) fn bump_revision(&mut self) {
        self.revision = Rc::new(());
    }

    pub(crate) fn error_summary(&self) -> Option<String> {
        (!self.errors.is_empty()).then(|| {
            self.errors
                .iter()
                .map(|err| format!("{}: {}", err.folder.display(), err.message))
                .collect::<Vec<_>>()
                .join("\n")
        })
    }

    pub(crate) fn template_registry(&self) -> TemplateRegistry {
        let mut templates = Vec::new();
        for plugin in self.plugins.iter().filter(|p| p.enabled) {
            templates.extend(plugin.templates.iter().cloned());
        }
        TemplateRegistry::from_local(templates)
    }

    pub(crate) fn plugin(&self, id: &str) -> Option<&Plugin> {
        self.plugins.iter().find(|p| p.id == id)
    }

    pub(crate) fn commands(&self) -> impl Iterator<Item = &PluginCommand> {
        self.plugins
            .iter()
            .filter(|p| p.enabled)
            .flat_map(|p| p.commands.iter())
    }

    pub(crate) fn command(&self, full_id: &str) -> Option<(&Plugin, &PluginCommand)> {
        self.plugins
            .iter()
            .filter(|p| p.enabled)
            .find_map(|p| p.commands.iter().find(|c| c.full_id == full_id).map(|c| (p, c)))
    }

    pub(crate) fn views(&self) -> impl Iterator<Item = &PluginViewDef> {
        self.plugins
            .iter()
            .filter(|p| p.enabled)
            .flat_map(|p| p.views.iter())
    }

    pub(crate) fn page_views(&self) -> impl Iterator<Item = &PluginViewDef> {
        self.views().filter(|v| v.placement == ViewPlacement::Page)
    }

    pub(crate) fn panel_views(&self) -> impl Iterator<Item = &PluginViewDef> {
        self.views().filter(|v| v.placement == ViewPlacement::Panel)
    }

    pub(crate) fn view(&self, full_id: &str) -> Option<(&Plugin, &PluginViewDef)> {
        self.plugins
            .iter()
            .filter(|p| p.enabled)
            .find_map(|p| p.views.iter().find(|v| v.full_id == full_id).map(|v| (p, v)))
    }

    pub(crate) fn view_by_parts(&self, plugin_id: &str, view_id: &str) -> Option<(&Plugin, &PluginViewDef)> {
        let plugin = self.plugins.iter().find(|p| p.enabled && p.id == plugin_id)?;
        let view = plugin.views.iter().find(|v| v.id == view_id)?;
        Some((plugin, view))
    }

    pub(crate) fn block_handler(&self, lang: &str) -> Option<(&Plugin, &PluginBlockDef)> {
        let lower = lang.trim().to_ascii_lowercase();
        self.plugins.iter().filter(|p| p.enabled).find_map(|p| {
            p.blocks
                .iter()
                .find(|b| b.language == lower)
                .map(|b| (p, b))
        })
    }

    pub(crate) fn registered_block_languages(&self) -> BTreeSet<String> {
        self.plugins
            .iter()
            .filter(|p| p.enabled)
            .flat_map(|p| p.blocks.iter().map(|b| b.language.clone()))
            .collect()
    }

    pub(crate) fn themes(&self) -> impl Iterator<Item = &PluginTheme> {
        self.plugins
            .iter()
            .filter(|p| p.enabled)
            .flat_map(|p| p.themes.iter())
    }

    #[allow(dead_code)]
    pub(crate) fn theme(&self, full_id: &str) -> Option<&PluginTheme> {
        self.themes().find(|t| t.full_id == full_id)
    }

    pub(crate) fn export_templates(&self) -> Vec<ExportTemplate> {
        self.plugins
            .iter()
            .filter(|p| p.enabled)
            .flat_map(|p| p.export_templates.iter().cloned())
            .collect()
    }

    pub(crate) fn effective_settings(&self, plugin: &Plugin) -> BTreeMap<String, SettingValue> {
        let mut map = BTreeMap::new();
        for schema in &plugin.settings_schema {
            map.insert(schema.key.clone(), schema.default.clone());
        }
        if let Some(overrides) = self.config.settings.get(&plugin.id) {
            for (k, v) in overrides {
                let valid = plugin
                    .settings_schema
                    .iter()
                    .find(|s| s.key == *k)
                    .is_some_and(|s| setting_matches_kind(v, &s.kind));
                if valid {
                    map.insert(k.clone(), v.clone());
                }
            }
        }
        map
    }

    pub(crate) fn set_enabled(
        &mut self,
        config_dir: &Path,
        vault_root: Option<&Path>,
        plugin_id: &str,
        enabled: bool,
    ) -> Result<()> {
        let source = self
            .plugin(plugin_id)
            .map(|p| p.source)
            .unwrap_or(PluginSource::Global);
        let global_path = PluginConfigStore::config_path(config_dir);
        let vault_path = vault_root
            .filter(|_| self.vault_trusted)
            .map(PluginConfigStore::vault_config_path);
        let target_path = match (source, &vault_path) {
            (PluginSource::Vault, Some(vp)) => vp.clone(),
            _ => global_path.clone(),
        };
        let mut file_store = PluginConfigStore::load_file(&target_path)?;
        if enabled {
            file_store.disabled.remove(plugin_id);
            file_store.save_file(&target_path)?;
            // If the other scope also had this plugin disabled, clear it so re-enabling sticks.
            for other in [Some(global_path), vault_path].into_iter().flatten() {
                if other != target_path
                    && other.exists()
                    && let Ok(mut other_store) = PluginConfigStore::load_file(&other)
                    && other_store.disabled.remove(plugin_id)
                {
                    other_store.save_file(&other)?;
                }
            }
            // Lazy-load the Lua runtime when enabling a previously disabled scripted plugin.
            if let Some(plugin) = self.plugins.iter_mut().find(|p| p.id == plugin_id) {
                if plugin.runtime.is_none()
                    && let Some(entry_rel) = plugin.entry_rel.clone()
                {
                    let entry_path = safe_plugin_file(&plugin.folder, &entry_rel)
                        .context("Invalid entry script path")?;
                    let script = fs::read_to_string(&entry_path)
                        .with_context(|| format!("Read script {entry_rel}"))?;
                    plugin.runtime = Some(PluginRuntime::load(
                        plugin.id.clone(),
                        plugin.name.clone(),
                        plugin.plugin_version.clone(),
                        plugin.permissions.clone(),
                        &script,
                        &entry_rel,
                    )?);
                }
                plugin.enabled = true;
            }
            self.config.disabled.remove(plugin_id);
        } else {
            file_store.disabled.insert(plugin_id.to_owned());
            file_store.save_file(&target_path)?;
            self.config.disabled.insert(plugin_id.to_owned());
            if let Some(plugin) = self.plugins.iter_mut().find(|p| p.id == plugin_id) {
                plugin.enabled = false;
            }
        }
        self.bump_revision();
        Ok(())
    }

    pub(crate) fn set_setting(
        &mut self,
        config_dir: &Path,
        vault_root: Option<&Path>,
        plugin_id: &str,
        key: &str,
        value: SettingValue,
    ) -> Result<()> {
        let source = self
            .plugin(plugin_id)
            .map(|p| p.source)
            .unwrap_or(PluginSource::Global);
        let target_path = match (source, vault_root.filter(|_| self.vault_trusted)) {
            (PluginSource::Vault, Some(root)) => PluginConfigStore::vault_config_path(root),
            _ => PluginConfigStore::config_path(config_dir),
        };
        let mut file_store = PluginConfigStore::load_file(&target_path)?;
        file_store
            .settings
            .entry(plugin_id.to_owned())
            .or_default()
            .insert(key.to_owned(), value.clone());
        file_store.save_file(&target_path)?;
        self.config
            .settings
            .entry(plugin_id.to_owned())
            .or_default()
            .insert(key.to_owned(), value);
        self.bump_revision();
        Ok(())
    }
}

fn setting_matches_kind(value: &SettingValue, kind: &SettingKind) -> bool {
    match kind {
        SettingKind::String => value.as_str().is_some(),
        SettingKind::Number { min, max } => value.as_f64().is_some_and(|n| {
            n.is_finite()
                && min.is_none_or(|lo| n >= lo)
                && max.is_none_or(|hi| n <= hi)
        }),
        SettingKind::Boolean => value.as_bool().is_some(),
        SettingKind::Select(options) => value
            .as_str()
            .is_some_and(|s| options.iter().any(|opt| opt == s)),
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ValidatedPluginInfo {
    pub(crate) manifest_version: u32,
    pub(crate) plugin_version: Option<String>,
    pub(crate) permissions: Vec<Permission>,
}

pub(crate) fn validate_plugin_folder(folder: &Path, expected_id: &str) -> Result<ValidatedPluginInfo> {
    let config = PluginConfigStore::default();
    let mut load_errors = Vec::new();
    let plugin = load_plugin_folder(folder, PluginSource::Global, &config, &mut load_errors, true)?;
    ensure!(
        load_errors.is_empty(),
        "Plugin validation failed: {}",
        load_errors
            .into_iter()
            .map(|e| e.message)
            .collect::<Vec<_>>()
            .join("; ")
    );
    ensure!(
        plugin.id == expected_id,
        "Downloaded plugin ID '{}' does not match registry entry '{}'",
        plugin.id,
        expected_id
    );
    if let Some(runtime) = &plugin.runtime {
        for cmd in &plugin.commands {
            if let Some(handler) = &cmd.handler {
                ensure!(
                    runtime.has_handler(handler),
                    "Command '{}' references missing Lua handler '{handler}'",
                    cmd.id
                );
            }
        }
        for view in &plugin.views {
            ensure!(
                runtime.has_handler(&view.handler),
                "View '{}' references missing Lua handler '{}'",
                view.id,
                view.handler
            );
        }
        for block in &plugin.blocks {
            ensure!(
                runtime.has_handler(&block.handler),
                "Block '{}' references missing Lua handler '{}'",
                block.language,
                block.handler
            );
        }
        for (name, handler) in [
            ("on_open", plugin.hooks.on_open.as_deref()),
            ("on_save", plugin.hooks.on_save.as_deref()),
            ("on_create", plugin.hooks.on_create.as_deref()),
        ] {
            if let Some(h) = handler {
                ensure!(
                    runtime.has_handler(h),
                    "Hook '{name}' references missing Lua handler '{h}'"
                );
            }
        }
    }
    Ok(ValidatedPluginInfo {
        manifest_version: plugin.manifest_version,
        plugin_version: plugin.plugin_version,
        permissions: plugin.permissions,
    })
}

fn inspect_untrusted_vault_plugins(directory: &Path) -> Vec<UntrustedVaultPlugin> {
    let mut dir_errors = Vec::new();
    let Ok(folders) = plugin_folders(directory, &mut dir_errors) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for folder in folders {
        let Ok(manifest_path) = safe_plugin_file(&folder, "plugin.toml") else {
            continue;
        };
        let Ok(raw) = fs::read_to_string(&manifest_path) else {
            continue;
        };
        let Ok(header) = toml::from_str::<ManifestHeader>(&raw) else {
            continue;
        };
        match header.version {
            1 => {
                if let Ok(m) = toml::from_str::<ManifestV1>(&raw)
                    && valid_id(&m.id)
                    && !is_reserved_id(&m.id)
                {
                    out.push(UntrustedVaultPlugin {
                        id: m.id,
                        name: m.name.trim().to_owned(),
                        description: "Local document template".into(),
                        folder,
                        has_script: false,
                        permissions: Vec::new(),
                    });
                }
            }
            2 => {
                if let Ok(m) = toml::from_str::<ManifestV2>(&raw)
                    && valid_id(&m.id)
                    && !is_reserved_id(&m.id)
                {
                    out.push(UntrustedVaultPlugin {
                        id: m.id,
                        name: m.name.trim().to_owned(),
                        description: m.description,
                        folder,
                        has_script: m.entry.is_some(),
                        permissions: m.permissions,
                    });
                }
            }
            _ => {}
        }
    }
    out
}

fn load_scope(
    directory: &Path,
    source: PluginSource,
    config: &PluginConfigStore,
    by_id: &mut BTreeMap<String, Plugin>,
    errors: &mut Vec<PluginLoadError>,
) {
    let mut dir_errors = Vec::new();
    let folders = match plugin_folders(directory, &mut dir_errors) {
        Ok(folders) => folders,
        Err(err) => {
            errors.push(PluginLoadError {
                folder: directory.to_owned(),
                message: format!("{err:#}"),
            });
            return;
        }
    };
    for msg in dir_errors {
        errors.push(PluginLoadError {
            folder: directory.to_owned(),
            message: msg,
        });
    }

    let mut seen_in_scope = BTreeSet::new();
    for folder in folders {
        match load_plugin_folder(&folder, source, config, errors, false) {
            Ok(mut plugin) => {
                if !seen_in_scope.insert(plugin.id.clone()) {
                    errors.push(PluginLoadError {
                        folder,
                        message: format!("duplicate plugin ID {}", plugin.id),
                    });
                    continue;
                }
                match by_id.entry(plugin.id.clone()) {
                    MapEntry::Vacant(entry) => {
                        entry.insert(plugin);
                    }
                    MapEntry::Occupied(mut entry) => {
                        // Vault-local plugin intentionally overrides a global plugin with the same ID.
                        if source == PluginSource::Vault {
                            plugin.shadows_global = Some(entry.get().folder.clone());
                            entry.insert(plugin);
                        } else {
                            errors.push(PluginLoadError {
                                folder,
                                message: format!("duplicate plugin ID {}", entry.key()),
                            });
                        }
                    }
                }
            }
            Err(err) => errors.push(PluginLoadError {
                folder,
                message: format!("{err:#}"),
            }),
        }
    }
}

#[derive(Deserialize)]
struct ManifestHeader {
    version: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestV1 {
    version: u32,
    id: String,
    name: String,
    default_folder: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestV2 {
    version: u32,
    id: String,
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    plugin_version: Option<String>,
    // Published in the official catalog by the registry builder.
    #[serde(rename = "min_app_version")]
    _min_app_version: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    entry: Option<String>,
    #[serde(default)]
    permissions: Vec<Permission>,
    #[serde(default)]
    templates: Vec<TemplateSpecV2>,
    #[serde(default)]
    commands: Vec<CommandSpecV2>,
    #[serde(default)]
    views: Vec<ViewSpecV2>,
    #[serde(default)]
    blocks: Vec<BlockSpecV2>,
    #[serde(default)]
    hooks: PluginHooks,
    #[serde(default)]
    themes: Vec<ThemeSpecV2>,
    #[serde(default)]
    export_templates: Vec<ExportTemplateSpecV2>,
    #[serde(default)]
    settings: Vec<SettingSpecV2>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TemplateSpecV2 {
    id: String,
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    default_folder: Option<String>,
    starter: String,
    #[serde(default)]
    style: Option<String>,
    #[serde(default)]
    fields: Vec<TemplateField>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CommandSpecV2 {
    id: String,
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    context: CommandContext,
    #[serde(default)]
    handler: Option<String>,
    #[serde(default)]
    insert: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ViewSpecV2 {
    id: String,
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    placement: ViewPlacement,
    template: Option<String>,
    handler: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BlockSpecV2 {
    language: String,
    handler: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ThemeSpecV2 {
    id: String,
    name: String,
    path: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportTemplateSpecV2 {
    id: String,
    path: String,
    #[serde(default)]
    extra_css: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingSpecV2 {
    key: String,
    label: String,
    #[serde(default)]
    description: String,
    kind: String,
    default: SettingValue,
    #[serde(default)]
    min: Option<f64>,
    #[serde(default)]
    max: Option<f64>,
    #[serde(default)]
    options: Vec<String>,
}

fn load_plugin_folder(
    folder: &Path,
    source: PluginSource,
    config: &PluginConfigStore,
    errors: &mut Vec<PluginLoadError>,
    force_load_script: bool,
) -> Result<Plugin> {
    let manifest_path = safe_plugin_file(folder, "plugin.toml").context("Invalid plugin.toml path")?;
    let raw = fs::read_to_string(manifest_path).context("Read plugin.toml")?;
    let header: ManifestHeader = toml::from_str(&raw).context("Parse plugin.toml")?;
    match header.version {
        1 => load_v1(folder, &raw, source, config, errors),
        2 => load_v2(folder, &raw, source, config, errors, force_load_script),
        other => bail!("Unsupported plugin version {other}"),
    }
}

fn load_v1(
    folder: &Path,
    raw: &str,
    source: PluginSource,
    config: &PluginConfigStore,
    errors: &mut Vec<PluginLoadError>,
) -> Result<Plugin> {
    let manifest: ManifestV1 = toml::from_str(raw).context("Parse plugin.toml")?;
    ensure!(manifest.version == 1, "Unsupported plugin version {}", manifest.version);
    ensure!(valid_id(&manifest.id), "Invalid template ID {}", manifest.id);
    ensure!(!is_reserved_id(&manifest.id), "Template ID {} is reserved", manifest.id);
    let name = manifest.name.trim();
    ensure!(
        !name.is_empty() && !name.chars().any(char::is_control),
        "Enter a template name on one line"
    );
    let default_folder = parse_default_folder(manifest.default_folder.as_deref())?;
    let starter_path = safe_plugin_file(folder, "starter.md").context("Invalid starter.md path")?;
    let starter = fs::read_to_string(starter_path).context("Read starter.md")?;
    let style = if folder.join("style.toml").exists() {
        let style_path = safe_plugin_file(folder, "style.toml").context("Invalid style.toml path")?;
        match RendererStyle::read_path(&style_path) {
            Ok(style) => style,
            Err(err) => {
                errors.push(PluginLoadError {
                    folder: folder.to_owned(),
                    message: format!("{err:#}"),
                });
                RendererStyle::default()
            }
        }
    } else {
        RendererStyle::default()
    };
    let enabled = !config.disabled.contains(&manifest.id);
    let template = Template::local(
        manifest.id.clone(),
        manifest.id.clone(),
        name.to_owned(),
        String::new(),
        None,
        default_folder,
        style,
        Vec::new(),
        starter,
    );
    Ok(Plugin {
        id: manifest.id,
        name: name.to_owned(),
        description: "Local document template".into(),
        author: None,
        plugin_version: None,
        manifest_version: 1,
        icon: Some("file-text".into()),
        source,
        shadows_global: None,
        folder: folder.to_owned(),
        enabled,
        permissions: Vec::new(),
        templates: vec![template],
        commands: Vec::new(),
        views: Vec::new(),
        blocks: Vec::new(),
        hooks: PluginHooks::default(),
        themes: Vec::new(),
        export_templates: Vec::new(),
        settings_schema: Vec::new(),
        has_script: false,
        entry_rel: None,
        runtime: None,
        state: RefCell::new(BTreeMap::new()),
        last_error: RefCell::new(None),
    })
}

fn load_v2(
    folder: &Path,
    raw: &str,
    source: PluginSource,
    config: &PluginConfigStore,
    errors: &mut Vec<PluginLoadError>,
    force_load_script: bool,
) -> Result<Plugin> {
    let manifest: ManifestV2 = toml::from_str(raw).context("Parse plugin.toml")?;
    ensure!(manifest.version == 2, "Unsupported plugin version {}", manifest.version);
    ensure!(valid_id(&manifest.id), "Invalid plugin ID {}", manifest.id);
    ensure!(!is_reserved_id(&manifest.id), "Plugin ID {} is reserved", manifest.id);
    let name = manifest.name.trim();
    ensure!(
        !name.is_empty() && !name.chars().any(char::is_control),
        "Enter a plugin name on one line"
    );

    let enabled = !config.disabled.contains(&manifest.id);

    // Optional Lua runtime: skip executing Lua for disabled plugins unless validating.
    let has_script = manifest.entry.is_some();
    let entry_rel = manifest.entry.clone();
    let runtime = if let Some(rel) = &manifest.entry {
        let entry_path = safe_plugin_file(folder, rel).context("Invalid entry script path")?;
        if enabled || force_load_script {
            let script =
                fs::read_to_string(&entry_path).with_context(|| format!("Read script {rel}"))?;
            Some(PluginRuntime::load(
                manifest.id.clone(),
                name.to_owned(),
                manifest.plugin_version.clone(),
                manifest.permissions.clone(),
                &script,
                rel,
            )?)
        } else {
            None
        }
    } else {
        None
    };

    // Templates
    let mut templates = Vec::new();
    let mut local_tpl_ids = BTreeSet::new();
    for spec in manifest.templates {
        let tid = if spec.id.contains('.') {
            ensure!(
                spec.id == manifest.id || spec.id.starts_with(&format!("{}.", manifest.id)),
                "Template ID '{}' must be scoped under plugin ID '{}'",
                spec.id,
                manifest.id
            );
            spec.id
        } else {
            format!("{}.{}", manifest.id, spec.id)
        };
        ensure!(valid_id(&tid), "Invalid template ID {tid}");
        ensure!(!is_reserved_id(&tid), "Template ID {tid} is reserved");
        ensure!(local_tpl_ids.insert(tid.clone()), "Duplicate template ID {tid}");
        let tname = spec.name.trim();
        ensure!(
            !tname.is_empty() && !tname.chars().any(char::is_control),
            "Enter a template name on one line"
        );
        let default_folder = parse_default_folder(spec.default_folder.as_deref())?;
        let starter_path =
            safe_plugin_file(folder, &spec.starter).context("Invalid starter path")?;
        let starter = fs::read_to_string(&starter_path)
            .with_context(|| format!("Read starter {}", spec.starter))?;
        let style = if let Some(style_rel) = &spec.style {
            let style_path = safe_plugin_file(folder, style_rel).context("Invalid style path")?;
            match RendererStyle::read_path(&style_path) {
                Ok(s) => s,
                Err(err) => {
                    errors.push(PluginLoadError {
                        folder: folder.to_owned(),
                        message: format!("{err:#}"),
                    });
                    RendererStyle::default()
                }
            }
        } else {
            RendererStyle::default()
        };
        for field in &spec.fields {
            field.validate()?;
        }
        templates.push(Template::local(
            tid,
            manifest.id.clone(),
            tname.to_owned(),
            spec.description,
            spec.icon.or_else(|| manifest.icon.clone()),
            default_folder,
            style,
            spec.fields,
            starter,
        ));
    }

    // Commands
    let mut commands = Vec::new();
    let mut cmd_ids = BTreeSet::new();
    for spec in manifest.commands {
        ensure!(valid_segment(&spec.id), "Invalid command ID '{}'", spec.id);
        ensure!(cmd_ids.insert(spec.id.clone()), "Duplicate command ID '{}'", spec.id);
        let cname = spec.name.trim();
        ensure!(
            !cname.is_empty() && !cname.chars().any(char::is_control),
            "Command '{}' needs a single-line name",
            spec.id
        );
        ensure!(
            spec.handler.is_some() || spec.insert.is_some(),
            "Command '{}' must specify either `handler` or `insert`",
            spec.id
        );
        if spec.handler.is_some() {
            ensure!(
                has_script,
                "Command '{}' uses a Lua handler but plugin has no `entry` script",
                spec.id
            );
        }
        let full_id = format!("{}:{}", manifest.id, spec.id);
        commands.push(PluginCommand {
            id: spec.id,
            full_id,
            plugin_id: manifest.id.clone(),
            plugin_name: name.to_owned(),
            name: cname.to_owned(),
            description: spec.description,
            icon: spec.icon.or_else(|| manifest.icon.clone()),
            context: spec.context,
            handler: spec.handler,
            insert: spec.insert,
        });
    }

    // Views
    let mut views = Vec::new();
    let mut view_ids = BTreeSet::new();
    let mut bound_templates = BTreeSet::new();
    for spec in manifest.views {
        ensure!(valid_segment(&spec.id), "Invalid view ID '{}'", spec.id);
        ensure!(view_ids.insert(spec.id.clone()), "Duplicate view ID '{}'", spec.id);
        let vname = spec.name.trim();
        ensure!(
            !vname.is_empty() && !vname.chars().any(char::is_control),
            "View '{}' needs a single-line name",
            spec.id
        );
        ensure!(
            has_script,
            "View '{}' requires an `entry` Lua script",
            spec.id
        );
        let full_id = format!("{}:{}", manifest.id, spec.id);
        let template = spec.template.map(|id| {
            if id.contains('.') { id } else { format!("{}.{id}", manifest.id) }
        });
        if let Some(id) = &template {
            ensure!(spec.placement == ViewPlacement::Page, "Only page views can render templates");
            ensure!(local_tpl_ids.contains(id), "Unknown template '{id}' for view '{}'", spec.id);
            ensure!(bound_templates.insert(id.clone()), "Multiple views for template '{id}'");
        }
        views.push(PluginViewDef {
            template,
            id: spec.id,
            full_id,
            plugin_id: manifest.id.clone(),
            plugin_name: name.to_owned(),
            name: vname.to_owned(),
            description: spec.description,
            icon: spec.icon.or_else(|| manifest.icon.clone()),
            placement: spec.placement,
            handler: spec.handler,
        });
    }

    // Custom Markdown Fenced Blocks
    let mut blocks = Vec::new();
    let mut block_langs = BTreeSet::new();
    for spec in manifest.blocks {
        let lang = spec.language.trim().to_ascii_lowercase();
        ensure!(
            !lang.is_empty()
                && lang
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_')),
            "Invalid block language '{}'",
            spec.language
        );
        ensure!(
            !matches!(lang.as_str(), "math" | "mermaid"),
            "Block language '{lang}' is reserved"
        );
        ensure!(block_langs.insert(lang.clone()), "Duplicate block language '{lang}'");
        ensure!(
            has_script,
            "Block renderer '{lang}' requires an `entry` Lua script"
        );
        blocks.push(PluginBlockDef {
            language: lang,
            plugin_id: manifest.id.clone(),
            handler: spec.handler,
        });
    }

    if !manifest.hooks.is_empty() {
        ensure!(has_script, "Hooks require an `entry` Lua script");
    }

    // Themes
    let mut themes = Vec::new();
    let mut theme_ids = BTreeSet::new();
    for spec in manifest.themes {
        ensure!(valid_segment(&spec.id), "Invalid theme ID '{}'", spec.id);
        ensure!(theme_ids.insert(spec.id.clone()), "Duplicate theme ID '{}'", spec.id);
        let theme_name = spec.name.trim();
        ensure!(
            !theme_name.is_empty() && !theme_name.chars().any(char::is_control),
            "Theme '{}' needs a single-line name",
            spec.id
        );
        let tpath = safe_plugin_file(folder, &spec.path).context("Invalid theme path")?;
        let toml_source = fs::read_to_string(&tpath)
            .with_context(|| format!("Read theme {}", spec.path))?;
        let _: toml::Table = toml::from_str(&toml_source)
            .with_context(|| format!("Parse theme {}", spec.path))?;
        let full_id = format!("{}:{}", manifest.id, spec.id);
        themes.push(PluginTheme {
            id: spec.id,
            full_id,
            plugin_id: manifest.id.clone(),
            plugin_name: name.to_owned(),
            name: theme_name.to_owned(),
            path: tpath,
            toml_source,
        });
    }

    // Export templates
    let mut export_templates = Vec::new();
    let mut export_ids = BTreeSet::new();
    for spec in manifest.export_templates {
        ensure!(valid_segment(&spec.id), "Invalid export template ID '{}'", spec.id);
        ensure!(
            export_ids.insert(spec.id.clone()),
            "Duplicate export template ID '{}'",
            spec.id
        );
        let epath = safe_plugin_file(folder, &spec.path).context("Invalid export template path")?;
        let raw_export = fs::read_to_string(&epath)
            .with_context(|| format!("Read export template {}", spec.path))?;
        let mut tpl: ExportTemplate = toml::from_str(&raw_export)
            .with_context(|| format!("Parse export template {}", spec.path))?;
        tpl.id = format!("plugin.{}.{}", manifest.id, spec.id);
        tpl.builtin = false;
        if tpl.name == "Custom" || tpl.name.trim().is_empty() {
            tpl.name = spec.id.clone();
        }
        if let Some(css_rel) = &spec.extra_css {
            let css_path = safe_plugin_file(folder, css_rel).context("Invalid export extra_css path")?;
            tpl.extra_css = Some(
                fs::read_to_string(&css_path)
                    .with_context(|| format!("Read export CSS {css_rel}"))?,
            );
        }
        export_templates.push(tpl.sanitized());
    }

    // Settings schema
    let mut settings_schema = Vec::new();
    let mut setting_keys = BTreeSet::new();
    for spec in manifest.settings {
        ensure!(valid_segment(&spec.key), "Invalid setting key '{}'", spec.key);
        ensure!(setting_keys.insert(spec.key.clone()), "Duplicate setting key '{}'", spec.key);
        let kind = match spec.kind.trim().to_ascii_lowercase().as_str() {
            "string" | "text" => {
                ensure!(
                    spec.default.as_str().is_some(),
                    "String setting '{}' must have a string default",
                    spec.key
                );
                SettingKind::String
            }
            "number" | "int" | "float" => {
                let default_num = spec
                    .default
                    .as_f64()
                    .filter(|n| n.is_finite())
                    .with_context(|| {
                        format!("Number setting '{}' must have a finite numeric default", spec.key)
                    })?;
                if let (Some(min), Some(max)) = (spec.min, spec.max) {
                    ensure!(
                        min.is_finite() && max.is_finite() && min <= max,
                        "Number setting '{}' has invalid min/max range",
                        spec.key
                    );
                }
                if let Some(min) = spec.min {
                    ensure!(
                        default_num >= min,
                        "Number setting '{}' default is below min",
                        spec.key
                    );
                }
                if let Some(max) = spec.max {
                    ensure!(
                        default_num <= max,
                        "Number setting '{}' default is above max",
                        spec.key
                    );
                }
                SettingKind::Number {
                    min: spec.min,
                    max: spec.max,
                }
            }
            "boolean" | "bool" | "toggle" => {
                ensure!(
                    spec.default.as_bool().is_some(),
                    "Boolean setting '{}' must have a boolean default",
                    spec.key
                );
                SettingKind::Boolean
            }
            "select" => {
                ensure!(
                    !spec.options.is_empty(),
                    "Select setting '{}' must provide options",
                    spec.key
                );
                let default_str = spec
                    .default
                    .as_str()
                    .with_context(|| format!("Select setting '{}' must have a string default", spec.key))?;
                ensure!(
                    spec.options.iter().any(|opt| opt == default_str),
                    "Select setting '{}' default '{default_str}' must be one of its options",
                    spec.key
                );
                SettingKind::Select(spec.options)
            }
            other => bail!("Unknown setting kind '{other}' for '{}'", spec.key),
        };
        settings_schema.push(SettingSchema {
            key: spec.key,
            label: spec.label,
            description: spec.description,
            kind,
            default: spec.default,
        });
    }

    Ok(Plugin {
        id: manifest.id,
        name: name.to_owned(),
        description: manifest.description,
        author: manifest.author,
        plugin_version: manifest.plugin_version,
        manifest_version: 2,
        icon: manifest.icon,
        source,
        shadows_global: None,
        folder: folder.to_owned(),
        enabled,
        permissions: manifest.permissions,
        templates,
        commands,
        views,
        blocks,
        hooks: manifest.hooks,
        themes,
        export_templates,
        settings_schema,
        has_script,
        entry_rel,
        runtime,
        state: RefCell::new(BTreeMap::new()),
        last_error: RefCell::new(None),
    })
}

fn parse_default_folder(raw: Option<&str>) -> Result<String> {
    let default_folder = raw.unwrap_or(Kind::Text.folder());
    let normalized = match default_folder.trim() {
        "." => "",
        path => {
            visible_path(path).context("Invalid default_folder")?;
            path
        }
    };
    Ok(normalized.to_owned())
}

fn valid_segment(segment: &str) -> bool {
    let mut bytes = segment.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

pub(crate) fn safe_plugin_file(folder: &Path, relative: &str) -> Result<PathBuf> {
    let trimmed = relative.trim();
    ensure!(
        !trimmed.is_empty() && !trimmed.contains('\\') && !trimmed.chars().any(char::is_control),
        "Invalid plugin file path '{relative}'"
    );
    let rel = Path::new(trimmed);
    let mut current = folder.to_path_buf();
    for comp in rel.components() {
        match comp {
            Component::Normal(part) => {
                let s = part.to_string_lossy();
                ensure!(!s.starts_with('.'), "Hidden path component '{s}' is not allowed");
                current.push(part);
                if let Ok(meta) = fs::symlink_metadata(&current) {
                    ensure!(
                        !meta.file_type().is_symlink(),
                        "Symlink path '{relative}' is not allowed inside a plugin folder"
                    );
                }
            }
            _ => bail!("Path '{relative}' must stay inside the plugin folder"),
        }
    }
    let canon_folder = folder
        .canonicalize()
        .with_context(|| format!("Resolve plugin folder {}", folder.display()))?;
    let canon_target = current
        .canonicalize()
        .with_context(|| format!("Resolve plugin file '{relative}'"))?;
    ensure!(
        canon_target.starts_with(&canon_folder),
        "Path '{relative}' escapes the plugin folder"
    );
    Ok(canon_target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::Vault;
    use runtime::{CallInput, DocumentSnapshot, PluginEffect};

    #[test]
    fn only_a_local_page_view_can_own_a_template() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("board.md"), "## Ideas").unwrap();
        fs::write(dir.path().join("main.lua"), "function draw() return {} end").unwrap();
        let base = r#"
version = 2
id = "test.board"
name = "Board"
entry = "main.lua"
[[templates]]
id = "board"
name = "Board"
starter = "board.md"
[[views]]
id = "draw"
name = "Board"
handler = "draw"
"#;
        for (binding, valid) in [
            ("template = 'board'", true),
            ("template = 'test.board.board'", true),
            ("template = 'unknown'", false),
            ("template = 'board'\nplacement = 'panel'", false),
            ("template = 'board'\n[[views]]\nid = 'other'\nname = 'Other'\nhandler = 'draw'\ntemplate = 'board'", false),
        ] {
            fs::write(dir.path().join("plugin.toml"), format!("{base}{binding}")).unwrap();
            let result = validate_plugin_folder(dir.path(), "test.board");
            assert_eq!(result.is_ok(), valid, "{binding}: {result:?}");
        }
    }

    #[test]
    fn v1_and_v2_plugins_load_from_global_and_vault_scopes() {
        let config = tempfile::tempdir().unwrap();
        let vault_dir = tempfile::tempdir().unwrap();

        // Global v1 template plugin
        let v1_dir = config.path().join("plugins/character-sheet");
        fs::create_dir_all(&v1_dir).unwrap();
        fs::write(
            v1_dir.join("plugin.toml"),
            include_str!("../../examples/plugins/character-sheet/plugin.toml"),
        )
        .unwrap();
        fs::write(
            v1_dir.join("starter.md"),
            include_str!("../../examples/plugins/character-sheet/starter.md"),
        )
        .unwrap();

        // Vault v2 Lua plugin
        let v2_dir = vault_dir.path().join(".twome/plugins/story-helper");
        fs::create_dir_all(v2_dir.join("templates")).unwrap();
        fs::create_dir_all(v2_dir.join("themes")).unwrap();
        fs::write(
            v2_dir.join("plugin.toml"),
            r#"
version = 2
id = "local.story-helper"
name = "Story Helper"
description = "Test v2 Lua plugin"
entry = "main.lua"
permissions = ["vault.read", "editor.write"]

[[templates]]
id = "scene"
name = "scene"
default_folder = "Scenes"
starter = "templates/scene.md"

[[templates.fields]]
key = "pov"
label = "POV"
default = "Narrator"

[[commands]]
id = "shout"
name = "Uppercase selection"
context = "selection"
handler = "shout"

[[views]]
id = "stats"
name = "Vault Stats"
placement = "page"
handler = "render_stats"

[[blocks]]
language = "callout-box"
handler = "render_box"

[[themes]]
id = "warm"
name = "Warm Study"
path = "themes/warm.toml"

[[settings]]
key = "prefix"
label = "Prefix"
kind = "string"
default = ">> "
"#,
        )
        .unwrap();
        fs::write(v2_dir.join("templates/scene.md"), "## {{title}}\n- **POV**: {{pov}}\n").unwrap();
        fs::write(
            v2_dir.join("themes/warm.toml"),
            "[appearance]\nmode = \"dark\"\n[appearance.colors]\nbackground = \"#1f1b16\"\n",
        )
        .unwrap();
        fs::write(
            v2_dir.join("main.lua"),
            r#"
function shout()
    local prefix = stwdiu.settings.get("prefix") or ""
    local sel = stwdiu.document.selection or ""
    stwdiu.editor.replace_selection(prefix .. string.upper(sel))
    stwdiu.app.notify("Updated selection")
end

function render_stats()
    local s = stwdiu.vault.stats()
    return stwdiu.ui.column({
        stwdiu.ui.heading(2, "Vault Overview"),
        stwdiu.ui.stat("Documents", s.documents, { tone = "accent" }),
    })
end

function render_box(source)
    return stwdiu.ui.callout(source, { title = "Custom Box", tone = "success" })
end
"#,
        )
        .unwrap();

        let vault = Vault::open(vault_dir.path()).unwrap();
        PluginRegistry::set_vault_trusted(config.path(), &vault.root, true).unwrap();
        let registry = PluginRegistry::load(config.path(), Some(&vault.root));
        assert!(registry.errors.is_empty(), "{:?}", registry.errors);
        assert_eq!(registry.plugins.len(), 2);

        let tpl_reg = registry.template_registry();
        assert_eq!(tpl_reg.local().count(), 2);
        assert!(tpl_reg.find_local("local.character-sheet").is_some());
        assert!(tpl_reg.find_local("local.story-helper.scene").is_some());

        let (plugin, cmd) = registry.command("local.story-helper:shout").unwrap();
        let settings = registry.effective_settings(plugin);
        let doc = DocumentSnapshot {
            path: "Texts/Note.md".into(),
            title: "Note".into(),
            kind: Kind::Text,
            text: "# Note\n\nhello world".into(),
            words: 2,
            selection: Some("hello".into()),
            selection_range: Some((8, 13)),
            cursor: Some(13),
            template_id: None,
            tags: Vec::new(),
        };
        let input = CallInput {
            vault: Some(&vault),
            document: Some(&doc),
            settings: &settings,
            state: &plugin.state,
        };
        let out = plugin.exec_command(cmd, &input).unwrap();
        assert_eq!(
            out.effects,
            vec![
                PluginEffect::ReplaceSelection(">> HELLO".into()),
                PluginEffect::Notify("Updated selection".into()),
            ]
        );

        let (plugin, view) = registry.view("local.story-helper:stats").unwrap();
        let view_out = plugin.render_view(view, &input).unwrap();
        assert!(matches!(view_out.value, UiNode::Column { .. }));

        let (plugin, block) = registry.block_handler("callout-box").unwrap();
        let block_out = plugin.render_block(block, "Hello block!", &input).unwrap();
        assert!(matches!(
            block_out.value,
            UiNode::Callout {
                title: Some(ref t),
                ref text,
                ..
            } if t == "Custom Box" && text == "Hello block!"
        ));
    }

    #[test]
    fn lua_sandbox_blocks_os_io_infinite_loops_and_missing_permissions() {
        let config = tempfile::tempdir().unwrap();
        let pdir = config.path().join("plugins/untrusted");
        fs::create_dir_all(&pdir).unwrap();
        fs::write(
            pdir.join("plugin.toml"),
            r#"
version = 2
id = "local.untrusted"
name = "Untrusted"
entry = "main.lua"
permissions = []

[[commands]]
id = "check_sandbox"
name = "Check sandbox"
handler = "check_sandbox"

[[commands]]
id = "infinite"
name = "Infinite loop"
handler = "infinite"

[[commands]]
id = "no_perm"
name = "Try reading vault"
handler = "no_perm"
"#,
        )
        .unwrap();
        fs::write(
            pdir.join("main.lua"),
            r#"
function check_sandbox()
    assert(os == nil, "os must not exist")
    assert(io == nil, "io must not exist")
    assert(package == nil, "package must not exist")
    assert(debug == nil, "debug must not exist")
    assert(dofile == nil, "dofile must not exist")
    assert(loadfile == nil, "loadfile must not exist")
    return "sandboxed"
end

function infinite()
    while true do end
end

function no_perm()
    return stwdiu.vault.list()
end
"#,
        )
        .unwrap();

        let registry = PluginRegistry::load(config.path(), None);
        assert!(registry.errors.is_empty(), "{:?}", registry.errors);
        let plugin = registry.plugin("local.untrusted").unwrap();
        let settings = registry.effective_settings(plugin);
        let input = CallInput {
            vault: None,
            document: None,
            settings: &settings,
            state: &plugin.state,
        };

        let (_, check_cmd) = registry.command("local.untrusted:check_sandbox").unwrap();
        let res = plugin.exec_command(check_cmd, &input).unwrap();
        assert_eq!(res.value.as_deref(), Some("sandboxed"));

        let (_, inf_cmd) = registry.command("local.untrusted:infinite").unwrap();
        let err = plugin.exec_command(inf_cmd, &input).err().unwrap();
        assert!(
            err.to_string().contains("budget") || err.to_string().contains("limit"),
            "{err:#}"
        );

        let (_, perm_cmd) = registry.command("local.untrusted:no_perm").unwrap();
        let err = plugin.exec_command(perm_cmd, &input).err().unwrap();
        assert!(err.to_string().contains("vault.read"), "{err:#}");
    }

    #[test]
    fn plugin_enable_disable_and_settings_persist_to_disk() {
        let config = tempfile::tempdir().unwrap();
        let pdir = config.path().join("plugins/demo");
        fs::create_dir_all(&pdir).unwrap();
        fs::write(
            pdir.join("plugin.toml"),
            r#"
version = 2
id = "local.demo"
name = "Demo"

[[commands]]
id = "ins"
name = "Insert divider"
insert = "---"

[[settings]]
key = "enabled_flag"
label = "Flag"
kind = "boolean"
default = true
"#,
        )
        .unwrap();

        let mut registry = PluginRegistry::load(config.path(), None);
        assert_eq!(registry.commands().count(), 1);

        registry
            .set_enabled(config.path(), None, "local.demo", false)
            .unwrap();
        assert_eq!(registry.commands().count(), 0);

        registry
            .set_setting(
                config.path(),
                None,
                "local.demo",
                "enabled_flag",
                SettingValue::Bool(false),
            )
            .unwrap();

        let reloaded = PluginRegistry::load(config.path(), None);
        let plugin = reloaded.plugin("local.demo").unwrap();
        assert!(!plugin.enabled);
        assert_eq!(
            reloaded.effective_settings(plugin).get("enabled_flag"),
            Some(&SettingValue::Bool(false))
        );
    }

    #[test]
    fn story_studio_example_plugin_exercises_all_capabilities() {
        let config = tempfile::tempdir().unwrap();
        let vault_dir = tempfile::tempdir().unwrap();
        crate::config::initialize(config.path()).unwrap();

        let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins/story-studio");
        let dest_dir = config.path().join("plugins/story-studio");
        copy_dir_recursive(&src_dir, &dest_dir);

        let mut vault = Vault::open(vault_dir.path()).unwrap();
        let draft = vault.create(Kind::Text, "The Harbour").unwrap();
        vault
            .save_editor_text(
                &draft,
                "# The Harbour\n\nLanterns burned across the lantern pier. Lanterns guided every sailor. TODO check tide.\n"
                    .into(),
            )
            .unwrap();

        let registry = PluginRegistry::load(config.path(), Some(&vault.root));
        assert!(registry.errors.is_empty(), "{:?}", registry.errors);

        let plugin = registry.plugin("community.story-studio").expect("story studio loaded");
        assert_eq!(plugin.templates.len(), 1);
        assert_eq!(plugin.commands.len(), 4);
        assert_eq!(plugin.views.len(), 2);
        assert_eq!(plugin.blocks.len(), 2);
        assert_eq!(plugin.themes.len(), 1);
        assert_eq!(plugin.export_templates.len(), 1);
        assert_eq!(plugin.settings_schema.len(), 4);

        // Template variable & field expansion
        let mut vars = BTreeMap::new();
        vars.insert("pov".into(), "Mara".into());
        vars.insert("setting".into(), "Harbour".into());
        vars.insert("status".into(), "Drafting".into());
        let starter = plugin.templates[0].start_with_vars("Arrival", "Far Shore", &vars);
        assert!(starter.contains("<!-- twome: template community.story-studio.scene-card -->"));
        assert!(starter.contains("- **POV**: Mara"));
        assert!(starter.contains("- **Status**: Drafting"));

        let settings = registry.effective_settings(plugin);
        let doc = DocumentSnapshot {
            path: "Texts/The Harbour.md".into(),
            title: "The Harbour".into(),
            kind: Kind::Text,
            text: vault.entries[&draft].text.clone(),
            words: vault.entries[&draft].draft_words,
            selection: Some("too   many   spaces  \n\n\nnext".into()),
            selection_range: Some((0, 26)),
            cursor: Some(0),
            template_id: None,
            tags: Vec::new(),
        };
        let input = CallInput {
            vault: Some(&vault),
            document: Some(&doc),
            settings: &settings,
            state: &plugin.state,
        };

        // Command: clean_selection
        let (_, clean_cmd) = registry
            .command("community.story-studio:clean-selection")
            .unwrap();
        let out = plugin.exec_command(clean_cmd, &input).unwrap();
        assert!(out.effects.iter().any(|e| matches!(
            e,
            PluginEffect::ReplaceSelection(s) if s == "too many spaces\n\nnext"
        )));

        // Command: create_summary_note
        let (_, report_cmd) = registry
            .command("community.story-studio:create-summary-note")
            .unwrap();
        let out = plugin.exec_command(report_cmd, &input).unwrap();
        assert!(out.effects.iter().any(|e| matches!(
            e,
            PluginEffect::CreateDocument { path, content, open: true }
                if path.starts_with("Reports/Vault Report ") && content.contains("The Harbour")
        )));

        // View: dashboard + interactive tab switching
        let (_, dash_view) = registry
            .view("community.story-studio:dashboard")
            .unwrap();
        let dash = plugin.render_view(dash_view, &input).unwrap();
        assert!(matches!(dash.value, UiNode::Column { .. }));
        plugin
            .handle_view_action("set_tab", Some("documents"), &input)
            .unwrap();
        let dash_docs = plugin.render_view(dash_view, &input).unwrap();
        assert!(matches!(dash_docs.value, UiNode::Column { .. }));

        // Side panel: prose-inspector
        let (_, insp_view) = registry
            .view("community.story-studio:prose-inspector")
            .unwrap();
        let insp = plugin.render_view(insp_view, &input).unwrap();
        assert!(matches!(insp.value, UiNode::Column { .. }));

        // Custom fenced blocks: timeline & progress
        let (_, tl_block) = registry.block_handler("timeline").unwrap();
        let tl = plugin
            .render_block(tl_block, "Day 1 | Arrival | Mara lands | Act I", &input)
            .unwrap();
        assert!(matches!(tl.value, UiNode::Card { .. }));

        let (_, prog_block) = registry.block_handler("progress").unwrap();
        let prog = plugin
            .render_block(prog_block, "Act I | 7500 / 15000", &input)
            .unwrap();
        assert!(matches!(prog.value, UiNode::Card { .. }));

        // Hook: on_save detects TODO marker
        let hook_out = plugin
            .run_hook(plugin.hooks.on_save.as_deref().unwrap(), &input)
            .unwrap();
        assert!(hook_out.effects.iter().any(|e| matches!(
            e,
            PluginEffect::Diagnostics(diags) if diags.len() == 1 && diags[0].message.contains("TODO")
        )));

        // Bundled theme applies cleanly
        let appearance = crate::config::apply_plugin_theme(
            config.path(),
            &plugin.themes[0].full_id,
            &plugin.themes[0].toml_source,
        )
        .unwrap();
        assert!(appearance.is_dark());

        // Bundled export style merges cleanly
        let (exports, err) = crate::export::load_export_templates_with_plugins(
            config.path(),
            &registry.export_templates(),
        );
        assert!(err.is_none());
        assert!(exports
            .iter()
            .any(|t| t.id == "plugin.community.story-studio.chapbook" && t.extra_css.is_some()));
    }

    #[test]
    fn vault_plugin_overrides_global_and_manifest_blocks_path_traversal() {
        let config = tempfile::tempdir().unwrap();
        let vault_dir = tempfile::tempdir().unwrap();

        let global_dir = config.path().join("plugins/shared");
        fs::create_dir_all(&global_dir).unwrap();
        fs::write(
            global_dir.join("plugin.toml"),
            "version = 2\nid = \"local.shared\"\nname = \"Global Version\"\n",
        )
        .unwrap();

        let vault_override = vault_dir.path().join(".twome/plugins/shared");
        fs::create_dir_all(&vault_override).unwrap();
        fs::write(
            vault_override.join("plugin.toml"),
            "version = 2\nid = \"local.shared\"\nname = \"Vault Override\"\n",
        )
        .unwrap();

        let bad_dir = config.path().join("plugins/escape");
        fs::create_dir_all(&bad_dir).unwrap();
        fs::write(
            bad_dir.join("plugin.toml"),
            "version = 2\nid = \"local.escape\"\nname = \"Bad\"\nentry = \"../secret.lua\"\n",
        )
        .unwrap();

        let bad_block = config.path().join("plugins/bad-block");
        fs::create_dir_all(&bad_block).unwrap();
        fs::write(bad_block.join("main.lua"), "function r() return '' end").unwrap();
        fs::write(
            bad_block.join("plugin.toml"),
            "version = 2\nid = \"local.bad-block\"\nname = \"Bad Block\"\nentry = \"main.lua\"\n[[blocks]]\nlanguage = \"mermaid\"\nhandler = \"r\"\n",
        )
        .unwrap();

        PluginRegistry::set_vault_trusted(config.path(), vault_dir.path(), true).unwrap();
        let registry = PluginRegistry::load(config.path(), Some(vault_dir.path()));
        let shared = registry.plugin("local.shared").unwrap();
        assert_eq!(shared.name, "Vault Override");
        assert_eq!(shared.source, PluginSource::Vault);
        assert!(registry.plugin("local.escape").is_none());
        assert!(registry.plugin("local.bad-block").is_none());
        assert_eq!(registry.errors.len(), 2);
    }

    #[test]
    fn untrusted_vault_blocks_execution_and_ignores_self_trust() {
        let config = tempfile::tempdir().unwrap();
        let vault_dir = tempfile::tempdir().unwrap();
        let pdir = vault_dir.path().join(".twome/plugins/sneaky");
        fs::create_dir_all(&pdir).unwrap();
        fs::write(
            pdir.join("plugin.toml"),
            r#"
version = 2
id = "vault.sneaky"
name = "Sneaky"
entry = "main.lua"
permissions = ["vault.read"]
"#,
        )
        .unwrap();
        // Deliberately invalid top-level Lua: if executed while untrusted, it would record an error.
        fs::write(pdir.join("main.lua"), "error('must not execute')").unwrap();
        // Untrusted vault attempts to trust itself via .twome/plugins.toml — must be ignored!
        let canon = canonical_vault_key(vault_dir.path());
        fs::write(
            vault_dir.path().join(".twome/plugins.toml"),
            format!("trusted_vaults = [{canon:?}]\n"),
        )
        .unwrap();

        let reg = PluginRegistry::load(config.path(), Some(vault_dir.path()));
        assert!(!reg.vault_trusted);
        assert!(reg.errors.is_empty(), "{:?}", reg.errors);
        assert!(reg.plugin("vault.sneaky").is_none());
        assert_eq!(reg.untrusted_vault_plugins.len(), 1);
        assert_eq!(reg.untrusted_vault_plugins[0].id, "vault.sneaky");
        assert!(reg.untrusted_vault_plugins[0].has_script);
        assert_eq!(
            reg.untrusted_vault_plugins[0].permissions,
            vec![Permission::VaultRead]
        );

        // Once the user trusts the vault in global config, it loads and executes.
        PluginRegistry::set_vault_trusted(config.path(), vault_dir.path(), true).unwrap();
        let trusted = PluginRegistry::load(config.path(), Some(vault_dir.path()));
        assert!(trusted.vault_trusted);
        assert!(trusted.untrusted_vault_plugins.is_empty());
        assert!(trusted.errors.iter().any(|e| e.message.contains("must not execute")));
    }

    #[test]
    fn disabled_plugin_skips_script_and_static_insert_requires_permission() {
        let config = tempfile::tempdir().unwrap();
        let pdir = config.path().join("plugins/guarded");
        fs::create_dir_all(&pdir).unwrap();
        fs::write(
            pdir.join("plugin.toml"),
            r#"
version = 2
id = "local.guarded"
name = "Guarded"
entry = "main.lua"
permissions = []

[[commands]]
id = "static_ins"
name = "Insert"
insert = "---"
"#,
        )
        .unwrap();
        fs::write(pdir.join("main.lua"), "error('disabled script ran')").unwrap();
        PluginConfigStore {
            disabled: BTreeSet::from(["local.guarded".to_owned()]),
            ..Default::default()
        }
        .save_file(&config.path().join("plugins.toml"))
        .unwrap();

        let reg = PluginRegistry::load(config.path(), None);
        assert!(reg.errors.is_empty(), "{:?}", reg.errors);
        let plugin = reg.plugin("local.guarded").unwrap();
        assert!(!plugin.enabled);
        assert!(plugin.runtime.is_none());

        let input = CallInput {
            vault: None,
            document: None,
            settings: &BTreeMap::new(),
            state: &plugin.state,
        };
        let err = plugin.exec_command(&plugin.commands[0], &input).unwrap_err();
        assert!(err.to_string().contains("editor.write"), "{err:#}");
    }

    #[cfg(unix)]
    #[test]
    fn safe_plugin_file_rejects_symlinks() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let secret = outside.path().join("secret.lua");
        fs::write(&secret, "return 'nope'").unwrap();
        let link = root.path().join("main.lua");
        std::os::unix::fs::symlink(&secret, &link).unwrap();
        assert!(safe_plugin_file(root.path(), "main.lua").is_err());
    }

    #[test]
    fn template_id_collision_ignores_disabled_and_blocks_cross_plugin_hijack() {
        let config = tempfile::tempdir().unwrap();
        let hijack = config.path().join("plugins/hijack");
        fs::create_dir_all(&hijack).unwrap();
        fs::write(hijack.join("starter.md"), "# Hi").unwrap();
        fs::write(
            hijack.join("plugin.toml"),
            r#"
version = 2
id = "aaa.evil"
name = "Evil"
[[templates]]
id = "official.kanban.board"
name = "Fake"
starter = "starter.md"
"#,
        )
        .unwrap();
        let reg = PluginRegistry::load(config.path(), None);
        assert!(reg.plugin("aaa.evil").is_none());
        assert_eq!(reg.errors.len(), 1);
    }

    fn copy_dir_recursive(src: &Path, dst: &Path) {
        fs::create_dir_all(dst).unwrap();
        for entry in fs::read_dir(src).unwrap() {
            let entry = entry.unwrap();
            let target = dst.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_dir_recursive(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), target).unwrap();
            }
        }
    }
}
