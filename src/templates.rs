use std::{
    borrow::Cow,
    collections::BTreeMap,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::LazyLock,
};
#[cfg(test)]
use std::collections::btree_map::Entry as MapEntry;

use anyhow::{Context, Result, ensure};
use chrono::Local;
use serde::Deserialize;

use crate::vault::{Entry, Kind};
#[cfg(test)]
use crate::vault::visible_path;

mod style;
pub(crate) use style::{
    DEFAULT_STYLE, MarkdownStyle, RendererStyle, SectionLayout, SectionStyle, SectionTone,
};

pub(crate) const CHAPTER_LIST: &str = "<!-- twome: chapter list -->";
const TEMPLATE_MARKER: &str = "<!-- twome: template ";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TemplateKey {
    Builtin(Kind),
    Local(usize),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DocumentView {
    Markdown { prose: bool },
    Manuscript,
    Outline,
    Wiki,
}

impl DocumentView {
    pub(crate) const fn kind(self) -> Kind {
        match self {
            Self::Markdown { .. } => Kind::Text,
            Self::Manuscript => Kind::Manuscript,
            Self::Outline => Kind::Outline,
            Self::Wiki => Kind::Wiki,
        }
    }

    pub(crate) fn live(self) -> bool {
        matches!(self, Self::Markdown { .. } | Self::Wiki)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum TemplateFieldKind {
    #[default]
    Text,
    Multiline,
    Select,
    Checkbox,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct TemplateField {
    pub(crate) key: String,
    pub(crate) label: String,
    pub(crate) placeholder: String,
    pub(crate) kind: TemplateFieldKind,
    pub(crate) options: Vec<String>,
    pub(crate) default: String,
    pub(crate) required: bool,
}

impl Default for TemplateField {
    fn default() -> Self {
        Self {
            key: String::new(),
            label: String::new(),
            placeholder: String::new(),
            kind: TemplateFieldKind::Text,
            options: Vec::new(),
            default: String::new(),
            required: false,
        }
    }
}

impl TemplateField {
    pub(crate) fn validate(&self) -> Result<()> {
        let key = self.key.trim();
        ensure!(
            !key.is_empty()
                && key
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-')),
            "Invalid template field key '{}'",
            self.key
        );
        ensure!(
            !self.label.trim().is_empty() && !self.label.chars().any(char::is_control),
            "Template field '{}' needs a single-line label",
            self.key
        );
        if self.kind == TemplateFieldKind::Select {
            ensure!(
                !self.options.is_empty(),
                "Select field '{}' must declare at least one option",
                self.key
            );
        }
        Ok(())
    }
}

#[derive(Clone)]
enum Starter {
    Builtin(fn(&str) -> String),
    Local(String),
}

#[derive(Clone)]
pub(crate) struct Template {
    pub(crate) id: Cow<'static, str>,
    #[allow(dead_code)]
    pub(crate) plugin_id: Option<String>,
    name: Cow<'static, str>,
    pub(crate) description: String,
    pub(crate) icon: Option<String>,
    default_folder: Cow<'static, str>,
    pub(crate) view: DocumentView,
    pub(crate) style: RendererStyle,
    pub(crate) fields: Vec<TemplateField>,
    starter: Starter,
}

impl Template {
    fn builtin(
        id: &'static str,
        view: DocumentView,
        starter: fn(&str) -> String,
        style: RendererStyle,
    ) -> Self {
        let kind = view.kind();
        Self {
            id: Cow::Borrowed(id),
            plugin_id: None,
            name: Cow::Borrowed(kind.label()),
            description: String::new(),
            icon: None,
            default_folder: Cow::Borrowed(kind.folder()),
            view,
            style,
            fields: Vec::new(),
            starter: Starter::Builtin(starter),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn local(
        id: String,
        plugin_id: String,
        name: String,
        description: String,
        icon: Option<String>,
        default_folder: String,
        style: RendererStyle,
        fields: Vec<TemplateField>,
        starter: String,
    ) -> Self {
        Self {
            id: Cow::Owned(id),
            plugin_id: Some(plugin_id),
            name: Cow::Owned(name),
            description,
            icon,
            default_folder: Cow::Owned(default_folder),
            view: DocumentView::Markdown { prose: false },
            style,
            fields,
            starter: Starter::Local(starter),
        }
    }

    pub(crate) fn default_folder(&self) -> &Path {
        Path::new(self.default_folder.as_ref())
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn action_label(&self, action: &str) -> String {
        match self.starter {
            Starter::Builtin(_) => format!("{action} {}", self.name.to_lowercase()),
            Starter::Local(_) => format!("{action} {}", self.name),
        }
    }

    pub(crate) fn start(&self, title: &str) -> String {
        self.start_with_vars(title, "", &BTreeMap::new())
    }

    pub(crate) fn start_with_vars(
        &self,
        title: &str,
        vault_name: &str,
        values: &BTreeMap<String, String>,
    ) -> String {
        match &self.starter {
            Starter::Builtin(start) => start(title),
            Starter::Local(markdown) => {
                let rendered = expand_template_vars(markdown, title, vault_name, &self.fields, values);
                if rendered.starts_with("# ") {
                    format!("{TEMPLATE_MARKER}{} -->\n{rendered}", self.id)
                } else {
                    format!("{TEMPLATE_MARKER}{} -->\n# {title}\n\n{rendered}", self.id)
                }
            }
        }
    }
}

pub(crate) fn expand_template_vars(
    source: &str,
    title: &str,
    vault_name: &str,
    fields: &[TemplateField],
    values: &BTreeMap<String, String>,
) -> String {
    if !source.contains("{{") {
        return source.to_owned();
    }
    let now = Local::now();
    let date = now.format("%Y-%m-%d").to_string();
    let time = now.format("%H:%M").to_string();
    let datetime = now.format("%Y-%m-%d %H:%M").to_string();

    let mut defaults: BTreeMap<&str, &str> = BTreeMap::new();
    for field in fields {
        defaults.insert(field.key.as_str(), field.default.as_str());
    }
    let lookup = |key: &str| -> Option<&str> {
        match key {
            "title" => Some(title),
            "date" => Some(date.as_str()),
            "time" => Some(time.as_str()),
            "datetime" => Some(datetime.as_str()),
            "vault" => Some(vault_name),
            other => values
                .get(other)
                .map(String::as_str)
                .or_else(|| defaults.get(other).copied()),
        }
    };
    let is_truthy = |key: &str| -> bool {
        let Some(raw) = lookup(key) else {
            return false;
        };
        let v = raw.trim();
        !v.is_empty()
            && !v.eq_ignore_ascii_case("false")
            && v != "0"
            && !v.eq_ignore_ascii_case("no")
            && !v.eq_ignore_ascii_case("off")
    };

    let after_conditionals = expand_conditionals(source, &is_truthy);

    let mut out = String::with_capacity(after_conditionals.len());
    let mut rest = after_conditionals.as_str();
    while let Some(open) = rest.find("{{") {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 2..];
        let Some(close) = after_open.find("}}") else {
            out.push_str(&rest[open..]);
            return out;
        };
        let key = after_open[..close].trim();
        if let Some(value) = lookup(key) {
            out.push_str(value);
        } else {
            out.push_str(&rest[open..open + 2 + close + 2]);
        }
        rest = &after_open[close + 2..];
    }
    out.push_str(rest);
    out
}

fn expand_conditionals(source: &str, is_truthy: &dyn Fn(&str) -> bool) -> String {
    if !source.contains("{{#if") {
        return source.to_owned();
    }
    // Stack entries: (parent_active, branch_taken, current_branch_active)
    let mut stack: Vec<(bool, bool, bool)> = Vec::new();
    let active = |stack: &[(bool, bool, bool)]| stack.iter().all(|s| s.2);
    let mut out = String::with_capacity(source.len());

    let mut rest = source;
    while !rest.is_empty() {
        let (line_with_end, next) = match rest.find('\n') {
            Some(idx) => (&rest[..=idx], &rest[idx + 1..]),
            None => (rest, ""),
        };
        let line = line_with_end.trim_end_matches('\n').trim_end_matches('\r');
        let trimmed = line.trim();
        if let Some(key) = trimmed
            .strip_prefix("{{#if ")
            .and_then(|s| s.strip_suffix("}}"))
            .map(str::trim)
            .filter(|k| !k.contains("}}"))
        {
            let parent = active(&stack);
            let cond = parent && is_truthy(key);
            stack.push((parent, cond, cond));
        } else if trimmed == "{{else}}" && !stack.is_empty() {
            if let Some((parent, taken, cur)) = stack.last_mut() {
                let next_active = *parent && !*taken;
                *taken = true;
                *cur = next_active;
            }
        } else if trimmed == "{{/if}}" && !stack.is_empty() {
            stack.pop();
        } else if active(&stack) {
            // Handle inline `{{#if key}}...{{else}}...{{/if}}` within a single line.
            out.push_str(&expand_inline_conditionals(line_with_end, is_truthy));
        }
        rest = next;
    }
    out
}

fn expand_inline_conditionals(source: &str, is_truthy: &dyn Fn(&str) -> bool) -> String {
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(start) = rest.find("{{#if ") {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 6..];
        let Some(open_end) = after_start.find("}}") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let key = after_start[..open_end].trim();
        let body = &after_start[open_end + 2..];
        let Some(end_idx) = body.find("{{/if}}") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let inner = &body[..end_idx];
        let (then_part, else_part) = match inner.split_once("{{else}}") {
            Some((t, e)) => (t, e),
            None => (inner, ""),
        };
        out.push_str(if is_truthy(key) { then_part } else { else_part });
        rest = &body[end_idx + 7..];
    }
    out.push_str(rest);
    out
}

static TEXT: LazyLock<Template> = LazyLock::new(|| {
    Template::builtin(
        "twome.text",
        DocumentView::Markdown { prose: true },
        |title| format!("# {title}\n\n"),
        RendererStyle::parse(include_str!("templates/styles/text.toml"))
            .expect("built-in text style"),
    )
});
static MANUSCRIPT: LazyLock<Template> = LazyLock::new(|| {
    Template::builtin(
        "twome.manuscript",
        DocumentView::Manuscript,
        |title| {
            format!(
                "# {title}\n\n<!-- twome: manuscript -->\n{CHAPTER_LIST}\n\noutline =\n\n## Chapters\n"
            )
        },
        RendererStyle::parse(include_str!("templates/styles/manuscript.toml"))
            .expect("built-in manuscript style"),
    )
});
static OUTLINE: LazyLock<Template> = LazyLock::new(|| {
    Template::builtin(
        "twome.outline",
        DocumentView::Outline,
        |title| format!("# {title}\n\n<!-- twome: outline -->\n\n"),
        RendererStyle::default(),
    )
});
static WIKI: LazyLock<Template> = LazyLock::new(|| {
    Template::builtin(
        "twome.wiki",
        DocumentView::Wiki,
        |title| format!("# {title}\n\n<!-- twome: wiki -->\n\n*Also known as:*\n\n"),
        RendererStyle::default(),
    )
});
static CARD: LazyLock<Template> = LazyLock::new(|| {
    Template::builtin(
        "twome.card",
        DocumentView::Markdown { prose: false },
        |title| format!("# {title}\n\n"),
        RendererStyle::default(),
    )
});

pub(crate) fn builtin(kind: Kind) -> &'static Template {
    match kind {
        Kind::Text => &TEXT,
        Kind::Manuscript => &MANUSCRIPT,
        Kind::Outline => &OUTLINE,
        Kind::Wiki => &WIKI,
        Kind::Card => &CARD,
    }
}

#[derive(Default)]
pub(crate) struct TemplateRegistry {
    local: Vec<Template>,
}

impl TemplateRegistry {
    pub(crate) fn from_local(mut local: Vec<Template>) -> Self {
        local.sort_by(|a, b| a.id.as_ref().cmp(b.id.as_ref()));
        Self { local }
    }

    #[cfg(test)]
    pub(crate) fn load(config_dir: &Path) -> (Self, Vec<String>) {
        let directory = config_dir.join("plugins");
        let mut errors = Vec::new();
        let folders = match plugin_folders(&directory, &mut errors) {
            Ok(folders) => folders,
            Err(error) => return (Self::default(), vec![format!("{error:#}")]),
        };
        let mut local = BTreeMap::new();
        for folder in folders {
            match LocalManifest::read(&folder) {
                Ok(mut template) => match local.entry(template.id.to_string()) {
                    MapEntry::Vacant(entry) => {
                        match RendererStyle::read(&folder) {
                            Ok(style) => template.style = style,
                            Err(error) => errors.push(format!("{}: {error:#}", folder.display())),
                        }
                        entry.insert(template);
                    }
                    MapEntry::Occupied(entry) => errors.push(format!(
                        "{}: duplicate template ID {}",
                        folder.display(),
                        entry.key()
                    )),
                },
                Err(error) => errors.push(format!("{}: {error:#}", folder.display())),
            }
        }
        (
            Self {
                local: local.into_values().collect(),
            },
            errors,
        )
    }

    pub(crate) fn get(&self, key: TemplateKey) -> &Template {
        match key {
            TemplateKey::Builtin(kind) => builtin(kind),
            TemplateKey::Local(index) => &self.local[index],
        }
    }

    pub(crate) fn find_local(&self, id: &str) -> Option<(TemplateKey, &Template)> {
        self.local
            .binary_search_by(|template| template.id.as_ref().cmp(id))
            .ok()
            .map(|index| (TemplateKey::Local(index), &self.local[index]))
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (TemplateKey, &Template)> {
        [Kind::Text, Kind::Manuscript, Kind::Outline, Kind::Wiki]
            .into_iter()
            .map(|kind| (TemplateKey::Builtin(kind), builtin(kind)))
            .chain(self.local())
    }

    pub(crate) fn local(&self) -> impl Iterator<Item = (TemplateKey, &Template)> {
        self.local
            .iter()
            .enumerate()
            .map(|(index, template)| (TemplateKey::Local(index), template))
    }

    pub(crate) fn view(&self, entry: &Entry) -> DocumentView {
        self.renderer(entry).0
    }

    pub(crate) fn template_for(&self, entry: &Entry) -> Option<&Template> {
        if entry.kind != Kind::Text {
            return None;
        }
        let (id, _) = binding(&entry.text)?;
        let index = self
            .local
            .binary_search_by(|template| template.id.as_ref().cmp(id))
            .ok()?;
        Some(&self.local[index])
    }

    pub(crate) fn renderer(&self, entry: &Entry) -> (DocumentView, &RendererStyle) {
        if let Some(template) = self.template_for(entry) {
            return (template.view, &template.style);
        }
        if entry.kind == Kind::Text && binding(&entry.text).is_some() {
            return (DocumentView::Markdown { prose: false }, &DEFAULT_STYLE);
        }
        let template = builtin(entry.kind);
        (template.view, &template.style)
    }
}

pub(crate) fn plugin_folders(directory: &Path, errors: &mut Vec<String>) -> Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error).with_context(|| format!("Read {}", directory.display())),
    };
    let mut folders = Vec::new();
    for entry in entries {
        let result = entry.and_then(|entry| Ok((entry.path(), entry.file_type()?)));
        match result {
            Ok((path, kind))
                if kind.is_dir()
                    && !path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.starts_with('.')) =>
            {
                folders.push(path)
            }
            Ok(_) => {}
            Err(error) => errors.push(format!("Read {}: {error}", directory.display())),
        }
    }
    folders.sort();
    Ok(folders)
}

#[cfg(test)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalManifest {
    version: u32,
    id: String,
    name: String,
    default_folder: Option<String>,
}

#[cfg(test)]
impl LocalManifest {
    fn read(folder: &Path) -> Result<Template> {
        let manifest =
            fs::read_to_string(folder.join("plugin.toml")).context("Read plugin.toml")?;
        let manifest: Self = toml::from_str(&manifest).context("Parse plugin.toml")?;
        ensure!(
            manifest.version == 1,
            "Unsupported plugin version {}",
            manifest.version
        );
        ensure!(
            valid_id(&manifest.id),
            "Invalid template ID {}",
            manifest.id
        );
        ensure!(
            !is_reserved_id(&manifest.id),
            "Template ID {} is reserved",
            manifest.id
        );
        let name = manifest.name.trim();
        ensure!(
            !name.is_empty() && !name.chars().any(char::is_control),
            "Enter a template name on one line"
        );
        let default_folder = manifest
            .default_folder
            .as_deref()
            .unwrap_or(Kind::Text.folder());
        let default_folder = match default_folder.trim() {
            "." => "",
            path => {
                visible_path(path).context("Invalid default_folder")?;
                path
            }
        };
        let starter = fs::read_to_string(folder.join("starter.md")).context("Read starter.md")?;
        let id = manifest.id;
        Ok(Template::local(
            id.clone(),
            id,
            name.to_owned(),
            String::new(),
            None,
            default_folder.to_owned(),
            RendererStyle::default(),
            Vec::new(),
            starter,
        ))
    }
}

pub(crate) fn is_reserved_id(id: &str) -> bool {
    id.starts_with("twome.") || id.starts_with("stwdiu.")
}

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.split('.').all(|segment| {
            let mut bytes = segment.bytes();
            bytes.next().is_some_and(|byte| byte.is_ascii_lowercase())
                && bytes.all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'-' | b'_')
                })
        })
}

pub(crate) fn binding(source: &str) -> Option<(&str, usize)> {
    let line = source.split_inclusive('\n').next()?;
    let id = line
        .trim_end()
        .strip_prefix(TEMPLATE_MARKER)?
        .strip_suffix(" -->")?;
    valid_id(id).then_some((id, line.len()))
}

pub(crate) fn prefix_len(source: &str) -> usize {
    binding(source).map_or(0, |(_, end)| end)
}

pub(crate) fn without_binding(source: &str) -> &str {
    &source[prefix_len(source)..]
}

// Keep the binding outside the editor buffer, including when a chapter is split.
pub(crate) fn restore_binding(source: &str, body: &mut String) -> usize {
    let prefix = &source[..prefix_len(source)];
    let separator = !prefix.is_empty() && !prefix.ends_with('\n');
    if separator {
        body.insert(0, '\n');
    }
    body.insert_str(0, prefix);
    prefix.len() + usize::from(separator)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_style_keeps_the_plugin_available_and_can_be_reloaded() {
        let config = tempfile::tempdir().unwrap();
        let folder = config.path().join("plugins/character-sheet");
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("plugin.toml"),
            include_str!("../examples/plugins/character-sheet/plugin.toml"),
        )
        .unwrap();
        fs::write(folder.join("starter.md"), "## Overview\n").unwrap();
        let style_path = folder.join("style.toml");
        fs::write(&style_path, "width = -200").unwrap();

        let (registry, errors) = TemplateRegistry::load(config.path());
        let style = &registry.get(TemplateKey::Local(0)).style;
        assert!(style.width.is_none());
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("style.toml") && errors[0].contains("positive"));

        fs::write(
            &style_path,
            include_str!("../examples/plugins/character-sheet/style.toml"),
        )
        .unwrap();
        let (registry, errors) = TemplateRegistry::load(config.path());
        let style = &registry.get(TemplateKey::Local(0)).style;
        assert!(errors.is_empty());
        assert_eq!(style.width, Some(740.));
        assert!(
            style
                .markdown(&DEFAULT_STYLE)
                .section("Overview")
                .is_some_and(|section| section.layout == SectionLayout::Fields)
        );
    }

    #[test]
    fn local_plugins_load_independently_and_cannot_replace_builtins() {
        let config = tempfile::tempdir().unwrap();
        let manifest =
            |id, version, name| format!("version = {version}\nid = \"{id}\"\nname = \"{name}\"\n");
        for (folder, contents) in [
            ("a-valid", manifest("local.example", 1, "Example")),
            ("b-duplicate", manifest("local.example", 1, "Duplicate")),
            ("c-reserved", manifest("twome.text", 1, "Override")),
            ("d-version", manifest("local.future", 2, "Future")),
            ("e-malformed", "bad TOML".to_owned()),
            (
                "f-path",
                format!(
                    "{}default_folder = \"../outside\"\n",
                    manifest("local.path", 1, "Path")
                ),
            ),
        ] {
            let folder = config.path().join("plugins").join(folder);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("plugin.toml"), contents).unwrap();
            fs::write(folder.join("starter.md"), "## Body\n").unwrap();
        }

        let (registry, errors) = TemplateRegistry::load(config.path());
        assert_eq!(registry.iter().count(), 5);
        assert_eq!(
            registry.get(TemplateKey::Builtin(Kind::Text)).id,
            "twome.text"
        );
        let plugin = registry.get(TemplateKey::Local(0));
        assert_eq!(plugin.name, "Example");
        assert_eq!(plugin.default_folder(), Path::new("Texts"));
        assert_eq!(
            plugin.start("Note"),
            "<!-- twome: template local.example -->\n# Note\n\n## Body\n"
        );
        assert_eq!(errors.len(), 5);
        for expected in [
            "duplicate template ID",
            "is reserved",
            "Unsupported plugin version",
            "Parse plugin.toml",
            "Invalid default_folder",
        ] {
            assert!(
                errors.iter().any(|error| error.contains(expected)),
                "{errors:#?}"
            );
        }
    }

    #[test]
    fn template_variables_expand_builtin_and_custom_fields() {
        let fields = vec![
            TemplateField {
                key: "pov".into(),
                label: "POV".into(),
                default: "Third person".into(),
                ..Default::default()
            },
            TemplateField {
                key: "status".into(),
                label: "Status".into(),
                kind: TemplateFieldKind::Select,
                options: vec!["Planned".into(), "Draft".into()],
                default: "Planned".into(),
                ..Default::default()
            },
        ];
        let mut values = BTreeMap::new();
        values.insert("pov".into(), "Mara".into());
        let rendered = expand_template_vars(
            "## {{title}} ({{vault}})\n- **POV**: {{pov}}\n- **Status**: {{status}}\n- **Unknown**: {{keep}}\n",
            "Harbour Scene",
            "Far Shore",
            &fields,
            &values,
        );
        assert_eq!(
            rendered,
            "## Harbour Scene (Far Shore)\n- **POV**: Mara\n- **Status**: Planned\n- **Unknown**: {{keep}}\n"
        );
    }

    #[test]
    fn template_conditionals_and_story_studio_checklist_toggle_work() {
        let fields = vec![TemplateField {
            key: "include_checklist".into(),
            label: "Checklist".into(),
            kind: TemplateFieldKind::Checkbox,
            default: "true".into(),
            ..Default::default()
        }];
        let mut on = BTreeMap::new();
        on.insert("include_checklist".into(), "true".into());
        on.insert("pov".into(), "Mara".into());
        let mut off = BTreeMap::new();
        off.insert("include_checklist".into(), "false".into());

        let scene = include_str!("../examples/plugins/story-studio/templates/scene-card.md");
        let with_list = expand_template_vars(scene, "Opening", "Vault", &fields, &on);
        let without_list = expand_template_vars(scene, "Opening", "Vault", &fields, &off);
        assert!(with_list.contains("Mara's voice"), "{with_list}");
        assert!(!without_list.contains("opening earn"), "{without_list}");

        let branch = "{{#if include_checklist}}YES{{else}}NO{{/if}}";
        assert_eq!(expand_template_vars(branch, "T", "V", &fields, &on), "YES");
        assert_eq!(expand_template_vars(branch, "T", "V", &fields, &off), "NO");
    }
}
