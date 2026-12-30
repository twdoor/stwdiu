use std::path::{Path, PathBuf};

use contwr::controls::{Button, ButtonVariant, InputEvent, ScrollArea, TextInput};
use contwr::icons::{IconName, resolve_icon};
use contwr::theme::{ActiveTheme, ControlSize, corner_radius, page_radius};
use gpui::{
    AnyElement, App, Context, Div, FontWeight, IntoElement, ParentElement,
    SharedString, Styled, Window, div, prelude::*, px, relative,
};

use crate::{
    config,
    plugins::{
        PluginRegistry, PluginSource, ViewPlacement,
        catalog::{self, CatalogPlugin},
        runtime::{CallInput, DocumentSnapshot, PluginEffect},
        ui::{StwdiuNode, UiNode, UiNodeExt, UiTone},
    },
    templates,
    vault::{portable_path, word_count},
};

use super::{
    Form, Page, Workspace,
    documents::SidePanel,
    plugin_whiteboard::WhiteboardView,
    view::icon_button,
};
use contwr::layout::{column, icon, row, small_label};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(clippy::enum_variant_names)]
pub(super) enum PluginHookEvent {
    OnOpen,
    OnSave,
    OnCreate,
}

const MAX_DOC_PLUGIN_HISTORY: usize = 50;

#[derive(Default)]
pub(super) struct DocPluginHistory {
    path: Option<PathBuf>,
    undo: Vec<String>,
    redo: Vec<String>,
}

impl DocPluginHistory {
    fn record(&mut self, path: &Path, before: String) {
        if self.path.as_deref() != Some(path) {
            self.path = Some(path.to_owned());
            self.undo.clear();
            self.redo.clear();
        }
        if self.undo.last().map(String::as_str) == Some(before.as_str()) {
            return;
        }
        self.undo.push(before);
        if self.undo.len() > MAX_DOC_PLUGIN_HISTORY {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
}

type ViewCacheProbe = (
    Option<std::rc::Rc<()>>,
    Option<PathBuf>,
    Option<(u64, std::ops::Range<usize>, usize)>,
);

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct PluginViewCacheKey {
    slot: usize,
    plugin_id: String,
    view_id: String,
}

pub(super) struct CachedPluginView {
    plugins_rev: std::rc::Rc<()>,
    vault_rev: Option<std::rc::Rc<()>>,
    doc_path: Option<PathBuf>,
    editor_state: Option<(u64, std::ops::Range<usize>, usize)>,
    countdown_sec: Option<i64>,
    pub(super) result: Result<UiNode, String>,
}

fn opt_rc_ptr_eq(a: &Option<std::rc::Rc<()>>, b: &Option<std::rc::Rc<()>>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => std::rc::Rc::ptr_eq(x, y),
        (None, None) => true,
        _ => false,
    }
}

// gpui-mobile delivers hardware typing as key events. Plugin inputs live
// outside the draft/form focus paths handled by mobile_key.
pub(super) fn plugin_typing(
    input: gpui::Entity<TextInput>,
) -> impl Fn(&gpui::KeyDownEvent, &mut Window, &mut App) {
    move |event, window, cx| {
        let key = &event.keystroke;
        if cfg!(target_os = "android")
            && !key.modifiers.control
            && !key.modifiers.platform
            && !key.modifiers.alt
            && let Some(text) = key.key_char.as_deref()
            && !text.chars().any(char::is_control)
            && input.read(cx).focus().is_focused(window)
        {
            input.update(cx, |input, cx| input.insert(text, window, cx));
            cx.stop_propagation();
        }
    }
}

impl Workspace {
    pub(super) fn plugin_view_prefix(&self, slot: usize, plugin_id: &str, view_id: &str) -> String {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        if let Some(vault) = &self.vault {
            vault.root.hash(&mut hasher);
        }
        if let Some(doc) = self.panes[slot].document() {
            doc.hash(&mut hasher);
        }
        format!("pview-{slot}-{:016x}-{plugin_id}-{view_id}", hasher.finish())
    }

    pub(super) fn trust_current_vault_plugins(&mut self, trusted: bool, cx: &mut Context<Self>) {
        let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) else {
            return;
        };
        if let Err(err) = PluginRegistry::set_vault_trusted(&self.config_dir, &root, trusted) {
            self.set_status(err, cx);
            return;
        }
        self.vault_trust_banner_dismissed = false;
        self.reload_plugins(cx);
        let message = if trusted {
            "Trusted plugins in this vault"
        } else {
            "Revoked plugin trust for this vault"
        };
        self.set_notice(message, cx);
    }

    pub(super) fn vault_trust_banner(&self, compact: bool, cx: &Context<Self>) -> Option<Div> {
        if self.plugins.untrusted_vault_plugins.is_empty() || self.vault_trust_banner_dismissed {
            return None;
        }
        let colors = &cx.theme().colors;
        let count = self.plugins.untrusted_vault_plugins.len();
        let label = if count == 1 {
            "1 vault plugin is paused until you trust this vault."
        } else {
            "Vault plugins are paused until you trust this vault."
        };
        let summary = if count == 1 {
            label.to_owned()
        } else {
            format!("{count} vault plugins are paused until you trust this vault.")
        };
        let size = if compact {
            ControlSize::Lg
        } else {
            ControlSize::Sm
        };
        Some(
            row()
                .debug_selector(|| "vault-trust-banner".into())
                .w_full()
                .flex_shrink_0()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .px_3()
                .py_2()
                .bg(colors.surface)
                .border_b_1()
                .border_color(colors.warning.opacity(0.55))
                .child(
                    row()
                        .min_w_0()
                        .flex_1()
                        .gap_2()
                        .items_center()
                        .child(icon(IconName::TriangleAlert, colors.warning))
                        .child(
                            div()
                                .min_w_0()
                                .text_size(px(12.5))
                                .text_color(colors.fg)
                                .child(summary),
                        ),
                )
                .child(
                    row()
                        .flex_shrink_0()
                        .gap_1p5()
                        .child(
                            Button::new("vault-trust-review", "Review")
                                .variant(ButtonVariant::Ghost)
                                .size(size)
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.open_settings_tab(
                                        super::settings::Tab::Plugins,
                                        window,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("vault-trust-allow", if compact { "Trust" } else { "Trust vault" })
                                .variant(ButtonVariant::Primary)
                                .size(size)
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.trust_current_vault_plugins(true, cx);
                                })),
                        )
                        .child(
                            Button::new("vault-trust-dismiss", if compact { "Later" } else { "Dismiss" })
                                .variant(ButtonVariant::Ghost)
                                .size(size)
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.vault_trust_banner_dismissed = true;
                                    cx.notify();
                                })),
                        ),
                ),
        )
    }

    pub(super) fn reconcile_plugin_ui(&mut self, cx: &mut Context<Self>) {
        self.templates = self.plugins.template_registry();
        self.template_error = self.plugins.error_summary();
        self.plugin_block_cache.borrow_mut().clear();
        self.plugin_view_cache.borrow_mut().clear();
        self.plugin_kanban_scrolls.borrow_mut().clear();
        self.plugin_diagnostics.borrow_mut().clear();
        self.kanban_drag = None;
        self.kanban_edit = [None, None];
        self.plugin_link_input = None;
        self.clear_plugin_inputs();
        for pane in &mut self.panes {
            pane.markdown = Default::default();
            pane.doc_plugin_history = Default::default();
            pane.history.retain(|page| match page {
                Page::PluginView { plugin_id, view_id } => {
                    self.plugins.view_by_parts(plugin_id, view_id).is_some()
                }
                _ => true,
            });
            pane.forward.retain(|page| match page {
                Page::PluginView { plugin_id, view_id } => {
                    self.plugins.view_by_parts(plugin_id, view_id).is_some()
                }
                _ => true,
            });
            if let Page::PluginView { plugin_id, view_id } = &pane.page
                && self.plugins.view_by_parts(plugin_id, view_id).is_none()
            {
                pane.page = Page::Home;
            }
            if let Some(SidePanel::Plugin(plugin_id, view_id)) = &pane.panel
                && self.plugins.view_by_parts(plugin_id, view_id).is_none()
            {
                pane.panel = None;
            }
            if let Some(SidePanel::Plugin(plugin_id, view_id)) = &pane.last_right_panel
                && self.plugins.view_by_parts(plugin_id, view_id).is_none()
            {
                pane.last_right_panel = None;
            }
        }
        if let Some(phone) = self.mobile.as_mut() {
            phone.forward.retain(|loc| match loc {
                crate::mobile_storage::Location::PluginView {
                    plugin_id, view_id, ..
                } => self.plugins.view_by_parts(plugin_id, view_id).is_some(),
                _ => true,
            });
            if let crate::mobile_storage::Location::PluginView {
                id,
                plugin_id,
                view_id,
            } = &phone.library.current
                && self.plugins.view_by_parts(plugin_id, view_id).is_none()
            {
                phone.library.current = crate::mobile_storage::Location::Home { id: *id };
            }
        }
        if self.closing_form.is_some_and(|exit| {
            matches!(exit.form, Form::New(crate::templates::TemplateKey::Local(_)))
        }) {
            self.closing_form = None;
            self.creation_fields = Default::default();
        }
        self.refresh_export_templates();
        if let Some(theme_id) = self
            .appearance
            .theme
            .as_deref()
            .and_then(|t| t.strip_prefix("plugin:"))
            .map(str::to_owned)
        {
            let found = self
                .plugins
                .themes()
                .find(|t| t.full_id == theme_id)
                .map(|t| t.toml_source.clone());
            match found {
                None => match config::write_preset(&self.config_dir, self.appearance.is_dark()) {
                    Ok(appearance) => {
                        self.update_theme(Ok(appearance), cx);
                        self.set_notice(
                            "Reverted to default theme because its plugin is unavailable",
                            cx,
                        );
                    }
                    Err(err) => self.set_status(err, cx),
                },
                Some(toml_source) => {
                    let prev = self.appearance.clone();
                    if let Ok(appearance) =
                        config::apply_plugin_theme(&self.config_dir, &theme_id, &toml_source)
                        && appearance != prev
                    {
                        self.update_theme(Ok(appearance), cx);
                    }
                }
            }
        }
        cx.notify();
    }

    pub(super) fn reload_plugins(&mut self, cx: &mut Context<Self>) {
        let vault_root = self.vault.as_ref().map(|v| v.root.as_path());
        self.plugins = PluginRegistry::load(&self.config_dir, vault_root);
        self.plugin_browser.collapse();
        self.reconcile_plugin_ui(cx);
    }

    pub(super) fn set_official_plugins_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.official_plugins_enabled == enabled {
            return;
        }
        match config::write_official_plugin_registry(&self.config_dir, enabled) {
            Ok(()) => {
                self.official_plugins_enabled = enabled;
                self.plugin_browser = Default::default();
                self.form_error = None;
                if enabled {
                    self.refresh_plugin_catalog(cx);
                } else {
                    self._plugin_catalog_task = None;
                    self.plugin_catalog = None;
                    self.plugin_catalog_loading = false;
                    self.plugin_catalog_error = None;
                    cx.notify();
                }
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    pub(super) fn ensure_plugin_catalog_loaded(&mut self, cx: &mut Context<Self>) {
        if self.official_plugins_enabled
            && self.plugin_catalog.is_none()
            && !self.plugin_catalog_loading
        {
            self.refresh_plugin_catalog(cx);
        }
    }

    pub(super) fn refresh_plugin_catalog(&mut self, cx: &mut Context<Self>) {
        if !self.official_plugins_enabled {
            return;
        }
        self.plugin_catalog_loading = true;
        self.plugin_catalog_error = None;
        let provider = self.mobile.as_ref().map(|phone| phone.provider.clone());
        let task = cx.background_spawn(async move { catalog::fetch_catalog(provider.as_deref()) });
        self._plugin_catalog_task = Some(cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |view, cx| {
                view.plugin_catalog_loading = false;
                if !view.official_plugins_enabled {
                    cx.notify();
                    return;
                }
                match result {
                    Ok(loaded) => {
                        view.plugin_catalog = Some(loaded);
                        view.plugin_catalog_error = None;
                    }
                    Err(error) => {
                        view.plugin_catalog_error = Some(format!("{error:#}"));
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn install_catalog_plugin(
        &mut self,
        entry: CatalogPlugin,
        cx: &mut Context<Self>,
    ) {
        if self.plugin_installing.is_some() {
            return;
        }
        let replace_folder = self.plugins.plugin(&entry.id).and_then(|plugin| {
            if plugin.source == PluginSource::Global {
                Some(plugin.folder.clone())
            } else {
                plugin.shadows_global.clone()
            }
        });
        let plugin_name = entry.name.clone();
        let entry_id = entry.id.clone();
        self.plugin_installing = Some(entry.id.clone());
        self.plugin_catalog_error = None;
        let config_dir = self.config_dir.clone();
        let provider = self.mobile.as_ref().map(|phone| phone.provider.clone());
        let task = cx.background_spawn(async move {
            catalog::install_plugin(
                &config_dir,
                &entry,
                replace_folder.as_deref(),
                provider.as_deref(),
            )
        });
        self._plugin_install_task = Some(cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |view, cx| {
                view.plugin_installing = None;
                match result {
                    Ok(_) => {
                        view.plugin_catalog_error = None;
                        view.reload_plugins(cx);
                        let notice = if view
                            .plugins
                            .plugin(&entry_id)
                            .is_some_and(|p| p.source == PluginSource::Vault)
                        {
                            format!("Installed {plugin_name} globally (vault copy takes precedence)")
                        } else {
                            format!("Installed {plugin_name}")
                        };
                        view.set_notice(notice, cx);
                    }
                    Err(error) => {
                        view.plugin_catalog_error =
                            Some(format!("Could not install {plugin_name}: {error:#}"));
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn uninstall_global_plugin(&mut self, plugin_id: &str, cx: &mut Context<Self>) {
        let Some((folder, name)) = self
            .plugins
            .plugin(plugin_id)
            .filter(|plugin| plugin.source == PluginSource::Global)
            .map(|plugin| (plugin.folder.clone(), plugin.name.clone()))
        else {
            return;
        };
        match catalog::uninstall_global_plugin(&self.config_dir, &folder) {
            Ok(()) => {
                self.reload_plugins(cx);
                self.set_notice(format!("Uninstalled {name}"), cx);
                cx.notify();
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    pub(super) fn build_document_snapshot(
        &self,
        slot: usize,
        override_path: Option<&Path>,
        cx: &App,
    ) -> Option<DocumentSnapshot> {
        let vault = self.vault.as_ref()?;
        let pane = &self.panes[slot];
        let editor = pane.editor();
        let path = override_path
            .or_else(|| editor.map(|ed| ed.path.as_path()))
            .or_else(|| pane.document())?;
        let entry = vault.entries.get(path)?;
        let (text, selection, selection_range, cursor) = if let Some(ed) =
            editor.filter(|ed| ed.path == path)
        {
            let input = ed.input.read(cx);
            let raw = input.text();
            let sel = input.selection();
            let selected = (!sel.is_empty()).then(|| raw[sel.clone()].to_owned());
            let sel_range = (!sel.is_empty()).then_some((sel.start, sel.end));
            (raw.to_owned(), selected, sel_range, Some(input.cursor()))
        } else {
            (templates::without_binding(&entry.text).to_owned(), None, None, None)
        };
        let words = word_count(path, &entry.title, &text);
        let template_id = templates::binding(&entry.text).map(|(id, _)| id.to_owned());
        let tags = vault.tags(path);
        Some(DocumentSnapshot {
            path: portable_path(path).into_owned(),
            title: entry.title.clone(),
            kind: entry.kind,
            text,
            words,
            selection,
            selection_range,
            cursor,
            template_id,
            tags,
        })
    }

    fn persist_plugin_state(&self, plugin_id: &str, cx: &mut Context<Self>) {
        if let Some(vault) = &self.vault
            && let Some(plugin) = self.plugins.plugin(plugin_id)
        {
            let _ = plugin.save_state(&vault.root);
            self.publish_mobile_metadata(cx);
        }
    }

    pub(super) fn run_plugin_command(
        &mut self,
        slot: usize,
        full_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let doc = self.build_document_snapshot(slot, None, cx);
        let (plugin_id, result) = {
            let Some((plugin, cmd)) = self.plugins.command(full_id) else {
                return;
            };
            let settings = self.plugins.effective_settings(plugin);
            let input = CallInput {
                vault: self.vault.as_ref(),
                document: doc.as_ref(),
                settings: &settings,
                state: &plugin.state,
            };
            (plugin.id.clone(), plugin.exec_command(cmd, &input))
        };
        match result {
            Ok(out) => {
                if out.state_changed {
                    self.persist_plugin_state(&plugin_id, cx);
                }
                if out.state_changed || !out.effects.is_empty() {
                    self.plugins.bump_revision();
                }
                let notified = out
                    .effects
                    .iter()
                    .any(|e| matches!(e, PluginEffect::Notify(_)));
                self.apply_plugin_effects(slot, &plugin_id, out.effects, Some(window), cx);
                if !notified && let Some(msg) = out.value {
                    self.set_notice(msg, cx);
                }
            }
            Err(err) => self.set_status(err, cx),
        }
    }

    pub(super) fn document_plugin_view(&self, path: &Path) -> Option<&crate::plugins::PluginViewDef> {
        let template = self.templates.template_for(self.vault.as_ref()?.entries.get(path)?)?;
        let owner = template.plugin_id.as_deref()?;
        self.plugins.page_views().find(|view| {
            view.plugin_id == owner
                && view.template.as_deref() == Some(template.id.as_ref())
        })
    }

    pub(super) fn open_plugin_view(
        &mut self,
        slot: usize,
        full_id: &str,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, view)) = self.plugins.view(full_id) else {
            return;
        };
        if let Some(template) = &view.template {
            let Some(vault) = &self.vault else { return };
            let recent = self.active_vault_history().map(|h| h.recent_documents()).unwrap_or_default();
            let path = recent.iter().chain(vault.entries.keys()).find(|path| {
                self.document_plugin_view(path).is_some_and(|v| v.full_id == full_id)
            });
            if let Some(path) = path {
                if self.mobile.is_some() {
                    self.follow_mobile(path.clone(), window, cx);
                } else {
                    self.open_link(slot, path.clone(), beside, window, cx);
                }
            } else if let Some((key, _)) = self.templates.find_local(template) {
                self.show_form(slot, Form::New(key), window, cx);
            }
            return;
        }
        let plugin_id = view.plugin_id.clone();
        let view_id = view.id.clone();
        match view.placement {
            ViewPlacement::Page => {
                let page = Page::PluginView { plugin_id, view_id };
                if beside && self.can_split && self.mobile.is_none() {
                    self.split = true;
                    self.navigate(1 - slot, page, window, cx);
                } else {
                    self.navigate(slot, page, window, cx);
                }
            }
            ViewPlacement::Panel => {
                self.active = slot;
                self.sidebar.drawer = false;
                self.panes[slot].manuscript_panel = Default::default();
                let target = SidePanel::Plugin(plugin_id.clone(), view_id.clone());
                if self.panes[slot].panel.as_ref() == Some(&target) {
                    self.panes[slot].set_panel(None);
                } else {
                    self.panes[slot].set_panel(Some(target));
                    self.prepare_plugin_view_inputs(slot, &plugin_id, &view_id, window, cx);
                }
                cx.notify();
            }
        }
    }

    pub(super) fn dispatch_plugin_action(
        &mut self,
        slot: usize,
        plugin_id: &str,
        action: &str,
        payload: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let doc = self.build_document_snapshot(slot, None, cx);
        let result = {
            let Some(plugin) = self.plugins.plugin(plugin_id) else {
                return;
            };
            let settings = self.plugins.effective_settings(plugin);
            let input = CallInput {
                vault: self.vault.as_ref(),
                document: doc.as_ref(),
                settings: &settings,
                state: &plugin.state,
            };
            plugin.handle_view_action(action, payload.as_deref(), &input)
        };
        match result {
            Ok(out) => {
                if out.state_changed {
                    self.persist_plugin_state(plugin_id, cx);
                }
                self.plugins.bump_revision();
                self.plugin_block_cache.borrow_mut().clear();
                self.apply_plugin_effects(slot, plugin_id, out.effects, Some(window), cx);
                self.prepare_all_plugin_view_inputs(window, cx);
                cx.notify();
            }
            Err(err) => self.set_status(err, cx),
        }
    }

    pub(super) fn run_plugin_hooks(
        &mut self,
        event: PluginHookEvent,
        slot: usize,
        path: &Path,
        mut window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let doc = self.build_document_snapshot(slot, Some(path), cx);
        let mut per_plugin_effects: Vec<(String, Vec<PluginEffect>)> = Vec::new();
        let mut dirty_plugins = Vec::new();
        for plugin in self.plugins.plugins.iter().filter(|p| p.enabled) {
            let handler = match event {
                PluginHookEvent::OnOpen => plugin.hooks.on_open.as_deref(),
                PluginHookEvent::OnSave => plugin.hooks.on_save.as_deref(),
                PluginHookEvent::OnCreate => plugin.hooks.on_create.as_deref(),
            };
            let Some(handler) = handler else { continue };
            let settings = self.plugins.effective_settings(plugin);
            let input = CallInput {
                vault: self.vault.as_ref(),
                document: doc.as_ref(),
                settings: &settings,
                state: &plugin.state,
            };
            if let Ok(out) = plugin.run_hook(handler, &input) {
                if out.state_changed {
                    dirty_plugins.push(plugin.id.clone());
                }
                if !out.effects.is_empty() {
                    per_plugin_effects.push((plugin.id.clone(), out.effects));
                }
            }
        }
        let any_changed = !dirty_plugins.is_empty() || !per_plugin_effects.is_empty();
        for plugin_id in dirty_plugins {
            self.persist_plugin_state(&plugin_id, cx);
        }
        if any_changed {
            self.plugins.bump_revision();
        }
        for (plugin_id, effects) in per_plugin_effects {
            self.apply_plugin_effects(slot, &plugin_id, effects, window.as_deref_mut(), cx);
        }
    }

    pub(super) fn doc_plugin_history_available(&self, slot: usize, redo: bool) -> bool {
        if self.mobile.is_some() || self.panes[slot].writing_input().is_some() {
            return false;
        }
        let Some(path) = self.panes[slot].document() else {
            return false;
        };
        if self.document_plugin_view(path).is_none() {
            return false;
        }
        let history = &self.panes[slot].doc_plugin_history;
        if history.path.as_deref() != Some(path) {
            return false;
        }
        if redo {
            !history.redo.is_empty()
        } else {
            !history.undo.is_empty()
        }
    }

    pub(super) fn step_doc_plugin_history(
        &mut self,
        slot: usize,
        redo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.doc_plugin_history_available(slot, redo) {
            return false;
        }
        let Some(path) = self.panes[slot].document().map(Path::to_owned) else {
            return false;
        };
        let Some(target) = ({
            let history = &mut self.panes[slot].doc_plugin_history;
            if redo {
                history.redo.pop()
            } else {
                history.undo.pop()
            }
        }) else {
            return false;
        };
        let Some(vault) = self.vault.as_mut() else {
            return false;
        };
        let current = vault
            .entries
            .get(&path)
            .map(|entry| templates::without_binding(&entry.text).to_owned());
        if let Err(err) = vault.save_editor_text(&path, target) {
            self.set_status(err, cx);
            return true;
        }
        if let Some(current) = current {
            let history = &mut self.panes[slot].doc_plugin_history;
            if redo {
                history.undo.push(current);
                if history.undo.len() > MAX_DOC_PLUGIN_HISTORY {
                    history.undo.remove(0);
                }
            } else {
                history.redo.push(current);
                if history.redo.len() > MAX_DOC_PLUGIN_HISTORY {
                    history.redo.remove(0);
                }
            }
        }
        self.panes[slot].markdown = Default::default();
        self.plugins.bump_revision();
        self.plugin_block_cache.borrow_mut().clear();
        self.prepare_all_plugin_view_inputs(window, cx);
        cx.notify();
        true
    }

    fn record_plugin_diagnostics(
        &self,
        slot: usize,
        plugin_id: &str,
        diags: Vec<crate::plugins::runtime::PluginDiagnostic>,
    ) {
        let key = (
            plugin_id.to_owned(),
            self.panes[slot].document().map(Path::to_owned),
        );
        let mut map = self.plugin_diagnostics.borrow_mut();
        if diags.is_empty() {
            map.remove(&key);
        } else {
            map.insert(key, diags);
        }
    }

    fn apply_plugin_effects(
        &mut self,
        slot: usize,
        plugin_id: &str,
        effects: Vec<PluginEffect>,
        mut window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        enum VaultWrite {
            Append { path: PathBuf, text: String },
            SetEditor { path: PathBuf, text: String },
            Create { path: PathBuf, content: String },
            Write { path: PathBuf, content: String },
        }

        let mut changed = false;
        let mut vault_writes = Vec::new();
        let mut deferred_opens: Vec<(PathBuf, bool)> = Vec::new();
        let mut deferred_views: Vec<String> = Vec::new();

        for effect in effects {
            match effect {
                PluginEffect::Notify(message) => {
                    self.set_notice(message, cx);
                    changed = true;
                }
                PluginEffect::InsertText(text) => {
                    if let Some(input) = self.panes[slot].writing_input().cloned() {
                        input.update(cx, |field, cx| {
                            if let Some(window) = window.as_deref_mut() {
                                field.insert(&text, window, cx);
                            } else {
                                field.insert_deferred(&text, cx);
                            }
                        });
                        if let Some(editor) = self.panes[slot]
                            .editors
                            .values()
                            .find(|e| e.input == input)
                        {
                            editor.pairs.borrow_mut().ignore_edit(input.read(cx));
                        }
                        changed = true;
                    } else if let Some(path) = self.panes[slot].document().map(Path::to_owned) {
                        vault_writes.push(VaultWrite::Append { path, text });
                    }
                }
                PluginEffect::ReplaceSelection(text) => {
                    if let Some(input) = self.panes[slot].writing_input().cloned() {
                        input.update(cx, |field, cx| {
                            let sel = field.selection();
                            field.select(sel, cx);
                            if let Some(window) = window.as_deref_mut() {
                                field.insert(&text, window, cx);
                            } else {
                                field.insert_deferred(&text, cx);
                            }
                        });
                        if let Some(editor) = self.panes[slot]
                            .editors
                            .values()
                            .find(|e| e.input == input)
                        {
                            editor.pairs.borrow_mut().ignore_edit(input.read(cx));
                        }
                        changed = true;
                    }
                }
                PluginEffect::SetDocumentText(text) => {
                    if let Some(input) = self.panes[slot].writing_input().cloned() {
                        input.update(cx, |field, cx| {
                            let len = field.text().len();
                            field.select(0..len, cx);
                            if let Some(window) = window.as_deref_mut() {
                                field.insert(&text, window, cx);
                            } else {
                                field.insert_deferred(&text, cx);
                            }
                        });
                        if let Some(editor) = self.panes[slot]
                            .editors
                            .values()
                            .find(|e| e.input == input)
                        {
                            editor.pairs.borrow_mut().ignore_edit(input.read(cx));
                        }
                        changed = true;
                    } else if let Some(path) = self.panes[slot].document().map(Path::to_owned) {
                        vault_writes.push(VaultWrite::SetEditor { path, text });
                    }
                }
                PluginEffect::CreateDocument {
                    path,
                    content,
                    open,
                } => {
                    let target = PathBuf::from(&path);
                    vault_writes.push(VaultWrite::Create {
                        path: target.clone(),
                        content,
                    });
                    if open {
                        deferred_opens.push((target, false));
                    }
                }
                PluginEffect::WriteDocument { path, content } => {
                    vault_writes.push(VaultWrite::Write {
                        path: PathBuf::from(&path),
                        content,
                    });
                }
                PluginEffect::OpenDocument { path, beside } => {
                    deferred_opens.push((PathBuf::from(&path), beside));
                }
                PluginEffect::OpenView { plugin_id, view_id } => {
                    deferred_views.push(format!("{plugin_id}:{view_id}"));
                }
                PluginEffect::Diagnostics(diags) => {
                    self.record_plugin_diagnostics(slot, plugin_id, diags);
                    changed = true;
                }
            }
        }

        if !vault_writes.is_empty() && self.vault.is_some() {
            let doc_plugin_paths: std::collections::BTreeSet<PathBuf> = vault_writes
                .iter()
                .filter_map(|op| match op {
                    VaultWrite::SetEditor { path, .. }
                        if self.document_plugin_view(path).is_some() =>
                    {
                        Some(path.clone())
                    }
                    _ => None,
                })
                .collect();
            let mut recorded_history: Vec<(PathBuf, String)> = Vec::new();
            let capture_history = !self.linked_mobile() && self.panes[slot].writing_input().is_none();
            if capture_history && let Some(vault) = self.vault.as_ref() {
                for op in &vault_writes {
                    if let VaultWrite::SetEditor { path, text } = op
                        && doc_plugin_paths.contains(path)
                        && let Some(entry) = vault.entries.get(path)
                    {
                        let before = templates::without_binding(&entry.text).to_owned();
                        if before != *text {
                            recorded_history.push((path.clone(), before));
                        }
                    }
                }
            }
            let apply_batch = move |vault: &mut crate::vault::Vault| -> anyhow::Result<Vec<PathBuf>> {
                let mut touched = Vec::new();
                for op in vault_writes {
                    match op {
                        VaultWrite::Append { path, text } => {
                            if let Some(entry) = vault.entries.get(&path) {
                                let mut updated = entry.text.clone();
                                if !updated.is_empty() && !updated.ends_with('\n') {
                                    updated.push('\n');
                                }
                                updated.push_str(&text);
                                vault.save(&path, updated)?;
                                touched.push(path);
                            }
                        }
                        VaultWrite::SetEditor { path, text } => {
                            vault.save_editor_text(&path, text)?;
                            touched.push(path);
                        }
                        VaultWrite::Create { path, content } => {
                            vault.create_file(&path, content)?;
                            touched.push(path);
                        }
                        VaultWrite::Write { path, content } => {
                            vault.save(&path, content)?;
                            touched.push(path);
                        }
                    }
                }
                Ok(touched)
            };

            if self.linked_mobile() {
                let run_deferred = move |view: &mut Self,
                                         touched: Vec<PathBuf>,
                                         win: &mut Window,
                                         cx: &mut Context<Self>| {
                    for pane in &mut view.panes {
                        pane.markdown = Default::default();
                    }
                    for path in &touched {
                        view.sync_renamed_editor(path, cx);
                    }
                    for (target, beside) in deferred_opens {
                        if view
                            .vault
                            .as_ref()
                            .is_some_and(|v| v.entries.contains_key(&target))
                        {
                            if view.mobile.is_some() && !beside {
                                view.follow_mobile(target, win, cx);
                            } else {
                                view.open_link(slot, target, beside, win, cx);
                            }
                        }
                    }
                    for full_id in deferred_views {
                        view.open_plugin_view(slot, &full_id, false, win, cx);
                    }
                    cx.notify();
                };
                if let Some(win) = window {
                    self.mutate_vault(win, cx, apply_batch, run_deferred);
                } else {
                    // OnSave hooks fire with `window: None` right after `sync_mobile`.
                    let edit = Box::new(
                        move |view: &mut Self, win: &mut Window, cx: &mut Context<Self>| {
                            view.mutate_vault(win, cx, apply_batch, run_deferred);
                        },
                    );
                    self.defer_mobile_edit(edit, cx);
                }
                return;
            } else if let Some(vault) = self.vault.as_mut() {
                match apply_batch(vault) {
                    Ok(touched) => {
                        for (path, before) in recorded_history {
                            if self.panes[slot].document() == Some(path.as_path()) {
                                self.panes[slot].doc_plugin_history.record(&path, before);
                            }
                        }
                        for pane in &mut self.panes {
                            pane.markdown = Default::default();
                        }
                        for path in &touched {
                            self.sync_renamed_editor(path, cx);
                        }
                        changed = true;
                    }
                    Err(err) => {
                        self.set_status(err, cx);
                        return;
                    }
                }
            }
        }

        if let Some(win) = window {
            for (target, beside) in deferred_opens {
                if self
                    .vault
                    .as_ref()
                    .is_some_and(|v| v.entries.contains_key(&target))
                {
                    if self.mobile.is_some() && !beside {
                        self.follow_mobile(target, win, cx);
                    } else {
                        self.open_link(slot, target, beside, win, cx);
                    }
                    changed = true;
                }
            }
            for full_id in deferred_views {
                self.open_plugin_view(slot, &full_id, false, win, cx);
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
    }

    fn plugin_view_cache_probe(&self, slot: usize, cx: &App) -> ViewCacheProbe {
        let vault_rev = self.vault.as_ref().map(|v| v.content_revision.clone());
        let editor = self.panes[slot].editor();
        let doc_path = editor
            .map(|ed| ed.path.clone())
            .or_else(|| self.panes[slot].document().map(Path::to_owned));
        let editor_state = editor.map(|ed| {
            let field = ed.input.read(cx);
            (ed.edit_count, field.selection(), field.cursor())
        });
        (vault_rev, doc_path, editor_state)
    }

    fn plugin_view_cache_get(
        &self,
        key: &PluginViewCacheKey,
        vault_rev: &Option<std::rc::Rc<()>>,
        doc_path: &Option<PathBuf>,
        editor_state: &Option<(u64, std::ops::Range<usize>, usize)>,
    ) -> Option<Result<UiNode, String>> {
        let cache = self.plugin_view_cache.borrow();
        let entry = cache.get(key)?;
        if !std::rc::Rc::ptr_eq(&entry.plugins_rev, &self.plugins.revision)
            || !opt_rc_ptr_eq(&entry.vault_rev, vault_rev)
            || entry.doc_path != *doc_path
            || entry.editor_state != *editor_state
        {
            return None;
        }
        if let Some(sec) = entry.countdown_sec
            && sec != chrono::Utc::now().timestamp()
        {
            return None;
        }
        Some(entry.result.clone())
    }

    fn plugin_view_cache_set(
        &self,
        key: PluginViewCacheKey,
        vault_rev: Option<std::rc::Rc<()>>,
        doc_path: Option<PathBuf>,
        editor_state: Option<(u64, std::ops::Range<usize>, usize)>,
        result: Result<UiNode, String>,
    ) {
        let countdown_sec = result
            .as_ref()
            .is_ok_and(UiNode::has_running_countdown)
            .then(|| chrono::Utc::now().timestamp());
        let mut cache = self.plugin_view_cache.borrow_mut();
        if cache.len() > 64 {
            cache.clear();
        }
        cache.insert(
            key,
            CachedPluginView {
                plugins_rev: self.plugins.revision.clone(),
                vault_rev,
                doc_path,
                editor_state,
                countdown_sec,
                result,
            },
        );
    }

    pub(super) fn evaluate_plugin_view(
        &self,
        slot: usize,
        plugin_id: &str,
        view_id: &str,
        cx: &App,
    ) -> Result<UiNode, String> {
        let key = PluginViewCacheKey {
            slot,
            plugin_id: plugin_id.to_owned(),
            view_id: view_id.to_owned(),
        };
        let (vault_rev, doc_path, editor_state) = self.plugin_view_cache_probe(slot, cx);
        if let Some(hit) = self.plugin_view_cache_get(&key, &vault_rev, &doc_path, &editor_state) {
            return hit;
        }
        let result = {
            let Some((plugin, view)) = self.plugins.view_by_parts(plugin_id, view_id) else {
                return Err(format!("Plugin view '{plugin_id}:{view_id}' is unavailable."));
            };
            let doc = self.build_document_snapshot(slot, None, cx);
            let settings = self.plugins.effective_settings(plugin);
            let input = CallInput {
                vault: self.vault.as_ref(),
                document: doc.as_ref(),
                settings: &settings,
                state: &plugin.state,
            };
            match plugin.render_view(view, &input) {
                Ok(out) => {
                    if out.state_changed
                        && let Some(vault) = &self.vault
                    {
                        let _ = plugin.save_state(&vault.root);
                    }
                    for effect in out.effects {
                        if let PluginEffect::Diagnostics(diags) = effect {
                            self.record_plugin_diagnostics(slot, plugin_id, diags);
                        }
                    }
                    Ok(out.value)
                }
                Err(err) => Err(format!("{err:#}")),
            }
        };
        self.plugin_view_cache_set(key, vault_rev, doc_path, editor_state, result.clone());
        result
    }

    pub(super) fn clear_plugin_inputs(&mut self) {
        self.plugin_inputs.clear();
        self.plugin_input_meta.clear();
        self.plugin_input_subs.clear();
    }

    pub(super) fn prepare_all_plugin_view_inputs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut active_keys = std::collections::BTreeSet::new();
        for slot in 0..2 {
            let page_target = match self.panes[slot].page.clone() {
                Page::PluginView { plugin_id, view_id } => Some((plugin_id, view_id)),
                _ => self.panes[slot]
                    .document()
                    .and_then(|path| self.document_plugin_view(path))
                    .map(|view| (view.plugin_id.clone(), view.id.clone())),
            };
            if let Some((pid, vid)) = page_target
                && let Ok(tree) = self.evaluate_plugin_view_with_effects(slot, &pid, &vid, cx)
            {
                self.sync_plugin_inputs_for_tree(slot, &pid, &tree, window, cx, Some(&mut active_keys));
            }
            if let Some(SidePanel::Plugin(pid, vid)) = self.panes[slot].panel.clone()
                && let Ok(tree) = self.evaluate_plugin_view_with_effects(slot, &pid, &vid, cx)
            {
                self.sync_plugin_inputs_for_tree(slot, &pid, &tree, window, cx, Some(&mut active_keys));
            }
        }
        self.plugin_inputs.retain(|k, _| active_keys.contains(k));
        self.plugin_input_meta.retain(|k, _| active_keys.contains(k));
        self.plugin_input_subs.retain(|k, _| active_keys.contains(k));
    }

    fn evaluate_plugin_view_with_effects(
        &mut self,
        slot: usize,
        plugin_id: &str,
        view_id: &str,
        cx: &mut Context<Self>,
    ) -> Result<UiNode, String> {
        let key = PluginViewCacheKey {
            slot,
            plugin_id: plugin_id.to_owned(),
            view_id: view_id.to_owned(),
        };
        let (vault_rev, doc_path, editor_state) = self.plugin_view_cache_probe(slot, cx);
        if let Some(hit) = self.plugin_view_cache_get(&key, &vault_rev, &doc_path, &editor_state) {
            return hit;
        }
        let doc = self.build_document_snapshot(slot, None, cx);
        let outcome = {
            let Some((plugin, view)) = self.plugins.view_by_parts(plugin_id, view_id) else {
                return Err(format!("Plugin view '{plugin_id}:{view_id}' is unavailable."));
            };
            let settings = self.plugins.effective_settings(plugin);
            let input = CallInput {
                vault: self.vault.as_ref(),
                document: doc.as_ref(),
                settings: &settings,
                state: &plugin.state,
            };
            plugin.render_view(view, &input).map_err(|err| format!("{err:#}"))
        };
        let result = match outcome {
            Ok(out) => {
                if out.state_changed {
                    self.persist_plugin_state(plugin_id, cx);
                }
                for effect in out.effects {
                    if let PluginEffect::Diagnostics(diags) = effect {
                        self.record_plugin_diagnostics(slot, plugin_id, diags);
                    }
                }
                Ok(out.value)
            }
            Err(err) => Err(err),
        };
        self.plugin_view_cache_set(key, vault_rev, doc_path, editor_state, result.clone());
        result
    }

    pub(super) fn sync_plugin_inputs_for_tree(
        &mut self,
        slot: usize,
        plugin_id: &str,
        node: &UiNode,
        window: &mut Window,
        cx: &mut Context<Self>,
        mut keep: Option<&mut std::collections::BTreeSet<String>>,
    ) {
        let mut specs = Vec::new();
        node.collect_inputs(&mut specs);
        for (id, value, placeholder, action) in specs {
            let key = format!("{slot}:{plugin_id}:{id}");
            if let Some(set) = keep.as_deref_mut() {
                set.insert(key.clone());
            }
            let ph = placeholder.unwrap_or_default();
            if let Some(existing) = self.plugin_inputs.get(&key).cloned() {
                if let Some(meta) = self.plugin_input_meta.get(&key) {
                    let mut m = meta.borrow_mut();
                    m.0 = slot;
                    m.1 = action;
                    m.2 = ph.clone();
                }
                if !existing.read(cx).focus().is_focused(window)
                    && existing.read(cx).text() != value
                {
                    if let Some(meta) = self.plugin_input_meta.get(&key) {
                        meta.borrow_mut().3 = value.clone();
                    }
                    existing.update(cx, |input, cx| {
                        input.set_text(&value, window, cx);
                    });
                }
            } else {
                let val = value.clone();
                let ph_init = ph.clone();
                let entity = cx.new(|cx| {
                    let mut input = TextInput::new(window, cx).placeholder(ph_init, window, cx);
                    if !val.is_empty() {
                        input.set_text(&val, window, cx);
                    }
                    input
                });
                let meta = std::rc::Rc::new(std::cell::RefCell::new((
                    slot,
                    action,
                    ph,
                    value,
                )));
                let meta_sub = meta.clone();
                let pid = plugin_id.to_owned();
                let ent_clone = entity.clone();
                let sub = cx.subscribe_in(
                    &entity,
                    window,
                    move |view, _, event: &InputEvent, window, cx| {
                        if !matches!(event, InputEvent::Changed | InputEvent::Submit) {
                            return;
                        }
                        let current = ent_clone.read(cx).text().to_owned();
                        let (cur_slot, act, skip_dup) = {
                            let mut m = meta_sub.borrow_mut();
                            let dup = *event == InputEvent::Submit && m.3 == current;
                            m.3 = current.clone();
                            (m.0, m.1.clone(), dup)
                        };
                        if !skip_dup {
                            view.dispatch_plugin_action(
                                cur_slot,
                                &pid,
                                &act,
                                Some(current),
                                window,
                                cx,
                            );
                        }
                    },
                );
                self.plugin_inputs.insert(key.clone(), entity);
                self.plugin_input_meta.insert(key.clone(), meta);
                self.plugin_input_subs.insert(key, sub);
            }
        }
    }

    pub(super) fn prepare_plugin_view_inputs(
        &mut self,
        slot: usize,
        plugin_id: &str,
        view_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Ok(tree) = self.evaluate_plugin_view_with_effects(slot, plugin_id, view_id, cx) {
            self.sync_plugin_inputs_for_tree(slot, plugin_id, &tree, window, cx, None);
        }
    }

    pub(super) fn render_document_plugin_view(
        &self,
        slot: usize,
        vault: &crate::vault::Vault,
        pane_width: f32,
        plugin_id: &str,
        view_id: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let evaluated = self.evaluate_plugin_view(slot, plugin_id, view_id, cx);
        let prefix = self.plugin_view_prefix(slot, plugin_id, view_id);
        if let Ok(tree) = &evaluated
            && let Some((header_row, surface)) = split_board_surface(tree)
        {
            let extra = header_row.map(|node| {
                self.render_header_actions(slot, plugin_id, node, &format!("{prefix}-hdr"), cx)
            });
            let header = self.pane_header_with(slot, vault, pane_width, extra, cx);
            let body = self.render_ui_node(slot, plugin_id, surface, &prefix, cx);
            let is_canvas = matches!(
                surface,
                UiNode::Custom(StwdiuNode::Whiteboard { .. } | StwdiuNode::MindMap { .. })
            );
            if is_canvas {
                // Canvases fill the full rounded paper sheet edge-to-edge with the
                // minimal header floating cleanly over the top.
                return div()
                    .debug_selector({
                        let pid = plugin_id.to_owned();
                        let vid = view_id.to_owned();
                        move || format!("plugin-view/{pid}:{vid}")
                    })
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .rounded(page_radius(cx))
                    .overflow_hidden()
                    .child(div().absolute().inset_0().flex().flex_col().child(body))
                    .child(div().relative().child(header))
                    .into_any_element();
            }
            return column()
                .debug_selector({
                    let pid = plugin_id.to_owned();
                    let vid = view_id.to_owned();
                    move || format!("plugin-view/{pid}:{vid}")
                })
                .flex_1()
                .min_h_0()
                .min_w_0()
                .child(header)
                .child(body)
                .into_any_element();
        }
        column()
            .flex_1()
            .min_h_0()
            .child(self.pane_header(slot, vault, pane_width, cx))
            .child(self.render_plugin_page_with_tree(slot, plugin_id, view_id, evaluated, cx))
            .into_any_element()
    }

    fn render_header_actions(
        &self,
        slot: usize,
        plugin_id: &str,
        node: &UiNode,
        id_prefix: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        if let UiNode::Row { children, gap, .. } = node {
            return row()
                .items_center()
                .gap(px(gap.unwrap_or(4.)))
                .children(children.iter().enumerate().map(|(i, child)| {
                    let el = self.render_ui_node(slot, plugin_id, child, &format!("{id_prefix}-h{i}"), cx);
                    if matches!(child, UiNode::TextInput { .. }) {
                        div().w(px(176.)).child(el).into_any_element()
                    } else {
                        el
                    }
                }))
                .into_any_element();
        }
        self.render_ui_node(slot, plugin_id, node, id_prefix, cx)
    }

    pub(super) fn render_plugin_page(
        &self,
        slot: usize,
        plugin_id: &str,
        view_id: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let evaluated = self.evaluate_plugin_view(slot, plugin_id, view_id, cx);
        self.render_plugin_page_with_tree(slot, plugin_id, view_id, evaluated, cx)
    }

    fn render_plugin_page_with_tree(
        &self,
        slot: usize,
        plugin_id: &str,
        view_id: &str,
        evaluated: Result<UiNode, String>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let meta = self.plugins.view_by_parts(plugin_id, view_id).map(|(p, v)| {
            (
                v.name.clone(),
                v.description.clone(),
                p.name.clone(),
                resolve_icon(v.icon.as_deref(), IconName::Puzzle),
            )
        });
        let (title, description, plugin_name, glyph) = meta.unwrap_or_else(|| {
            (
                view_id.to_owned(),
                String::new(),
                plugin_id.to_owned(),
                IconName::Puzzle,
            )
        });

        let full_bleed = evaluated.as_ref().is_ok_and(UiNode::has_full_bleed);
        let prefix = self.plugin_view_prefix(slot, plugin_id, view_id);
        let body = match evaluated {
            Ok(tree) => self.render_ui_node(slot, plugin_id, &tree, &prefix, cx),
            Err(err) => div()
                .px_4()
                .py_3()
                .rounded(corner_radius(cx))
                .border_l_2()
                .border_color(colors.danger.opacity(0.75))
                .bg(colors.danger.opacity(0.08))
                .text_color(colors.danger)
                .text_size(px(13.))
                .child(err)
                .into_any_element(),
        };

        let pid_refresh = plugin_id.to_owned();
        if full_bleed {
            return column()
                .debug_selector({
                    let pid = plugin_id.to_owned();
                    let vid = view_id.to_owned();
                    move || format!("plugin-view/{pid}:{vid}")
                })
                .flex_1()
                .min_h_0()
                .min_w_0()
                .rounded_b(page_radius(cx))
                .overflow_hidden()
                .child(body)
                .into_any_element();
        }
        column()
            .debug_selector({
                let pid = plugin_id.to_owned();
                let vid = view_id.to_owned();
                move || format!("plugin-view/{pid}:{vid}")
            })
            .flex_1()
            .min_h_0()
            .child(
                ScrollArea::new(SharedString::from(format!(
                    "plugin-view-scroll-{slot}-{plugin_id}-{view_id}"
                )))
                .vertical()
                .flex_1()
                .min_h_0()
                .child(
                    column()
                        .max_w(px(1010.))
                        .w_full()
                        .mx_auto()
                        .px(px(28.))
                        .pt_3()
                        .pb_8()
                        .gap_6()
                        .child(
                            row()
                                .justify_between()
                                .items_start()
                                .gap_3()
                                .child(
                                    column()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_1()
                                        .child(
                                            div()
                                                .font_family(cx.theme().font_family.clone())
                                                .text_size(px(28.))
                                                .line_height(relative(1.2))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .truncate()
                                                .child(title),
                                        )
                                        .child(
                                            row()
                                                .gap_1p5()
                                                .items_center()
                                                .min_w_0()
                                                .child(icon(glyph, colors.fg_muted))
                                                .child(
                                                    div()
                                                        .truncate()
                                                        .text_size(px(13.))
                                                        .text_color(colors.fg_muted)
                                                        .child(if description.is_empty() {
                                                            plugin_name
                                                        } else {
                                                            format!("{plugin_name}   ·   {description}")
                                                        }),
                                                ),
                                        ),
                                )
                                .child(
                                    div().flex_shrink_0().child(icon_button(
                                        SharedString::from(format!(
                                            "plugin-view-refresh-{slot}-{plugin_id}-{view_id}"
                                        )),
                                        "Refresh view",
                                        IconName::RefreshCw,
                                        cx,
                                        move |view, window, cx| {
                                            let _ = &pid_refresh;
                                            view.plugins.bump_revision();
                                            view.prepare_all_plugin_view_inputs(window, cx);
                                            cx.notify();
                                        },
                                    )),
                                ),
                        )
                        .child(body),
                ),
            )
            .into_any_element()
    }

    pub(super) fn render_plugin_side_panel(
        &self,
        slot: usize,
        plugin_id: &str,
        view_id: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let (title, glyph) = self
            .plugins
            .view_by_parts(plugin_id, view_id)
            .map(|(_, v)| (v.name.clone(), resolve_icon(v.icon.as_deref(), IconName::Puzzle)))
            .unwrap_or_else(|| (view_id.to_owned(), IconName::Puzzle));

        let panel_prefix = self
            .plugin_view_prefix(slot, plugin_id, view_id)
            .replacen("pview-", "ppanel-", 1);
        let body = match self.evaluate_plugin_view(slot, plugin_id, view_id, cx) {
            Ok(tree) => self.render_ui_node(slot, plugin_id, &tree, &panel_prefix, cx),
            Err(err) => div()
                .px_3()
                .py_2()
                .rounded(corner_radius(cx))
                .border_l_2()
                .border_color(colors.danger.opacity(0.75))
                .bg(colors.danger.opacity(0.08))
                .text_color(colors.danger)
                .text_size(px(12.))
                .child(err)
                .into_any_element(),
        };

        let panel_diags = {
            let map = self.plugin_diagnostics.borrow();
            let doc_key = self.panes[slot].document().map(Path::to_owned);
            map.get(&(plugin_id.to_owned(), doc_key))
                .or_else(|| map.get(&(plugin_id.to_owned(), None)))
                .cloned()
                .unwrap_or_default()
        };
        let diag_border = if panel_diags.iter().any(|d| d.severity == UiTone::Danger) {
            colors.danger.opacity(0.75)
        } else if panel_diags.iter().any(|d| d.severity == UiTone::Warning) {
            colors.warning.opacity(0.75)
        } else {
            colors.border
        };

        column()
            .id(SharedString::from(format!(
                "plugin-panel-{slot}-{plugin_id}-{view_id}"
            )))
            .debug_selector({
                let pid = plugin_id.to_owned();
                let vid = view_id.to_owned();
                move || format!("plugin-panel/{pid}:{vid}")
            })
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .px_4()
            .py_3()
            .gap_3()
            .child(
                row()
                    .justify_between()
                    .gap_2()
                    .child(
                        row()
                            .gap_1p5()
                            .min_w_0()
                            .child(icon(glyph, colors.fg_muted))
                            .child(small_label(title, colors.fg_muted)),
                    )
                    .child(icon_button(
                        ("close-plugin-panel", slot),
                        "Close panel",
                        IconName::X,
                        cx,
                        move |view, _, cx| {
                            view.panes[slot].panel = None;
                            cx.notify();
                        },
                    )),
            )
            .when(!panel_diags.is_empty(), |col| {
                col.child(
                    column()
                        .gap_1()
                        .px_3()
                        .py_2()
                        .rounded(corner_radius(cx))
                        .border_l_2()
                        .border_color(diag_border)
                        .bg(colors.surface)
                        .child(small_label("Notes", colors.fg_muted))
                        .children(panel_diags.iter().map(|d| {
                            let prefix = d.line.map(|l| format!("L{l}: ")).unwrap_or_default();
                            let color = match d.severity {
                                UiTone::Danger => colors.danger,
                                UiTone::Warning => colors.warning,
                                UiTone::Accent => colors.accent,
                                UiTone::Success => colors.success,
                                UiTone::Neutral | UiTone::Muted => colors.fg_muted,
                            };
                            div()
                                .text_size(px(12.))
                                .text_color(color)
                                .child(format!("{prefix}{}", d.message))
                        })),
                )
            })
            .child(body)
            .into_any_element()
    }

    pub(super) fn render_plugin_block(
        &self,
        slot: usize,
        path: &Path,
        block_index: usize,
        lang: &str,
        source: &str,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let (plugin, block) = self.plugins.block_handler(lang)?;
        let plugin_id = plugin.id.clone();
        let vault_rev = self.vault.as_ref().map(|v| v.content_revision.clone());
        let edit_count = self.panes[slot]
            .editor()
            .filter(|ed| ed.path == path)
            .map(|ed| ed.edit_count);
        let cache_key = (
            path.to_owned(),
            block_index,
            lang.to_ascii_lowercase(),
            source.to_owned(),
        );
        let cached = {
            let cache = self.plugin_block_cache.borrow();
            cache.get(&cache_key).and_then(|(rev, vrev, ecount, res)| {
                (std::rc::Rc::ptr_eq(rev, &self.plugins.revision)
                    && opt_rc_ptr_eq(vrev, &vault_rev)
                    && *ecount == edit_count
                    && !res.as_ref().is_ok_and(UiNode::has_running_countdown))
                .then(|| res.clone())
            })
        };
        let result = match cached {
            Some(res) => res,
            None => {
                let doc = self.build_document_snapshot(slot, Some(path), cx);
                let settings = self.plugins.effective_settings(plugin);
                let input = CallInput {
                    vault: self.vault.as_ref(),
                    document: doc.as_ref(),
                    settings: &settings,
                    state: &plugin.state,
                };
                let evaluated = plugin.render_block(block, source, &input);
                if let Ok(out) = &evaluated
                    && out.state_changed
                    && let Some(vault) = &self.vault
                {
                    let _ = plugin.save_state(&vault.root);
                }
                let evaluated = evaluated
                    .map(|out| out.value)
                    .map_err(|err| format!("{err:#}"));
                let mut cache = self.plugin_block_cache.borrow_mut();
                if cache.len() > 256 {
                    cache.clear();
                }
                cache.insert(
                    cache_key,
                    (
                        self.plugins.revision.clone(),
                        vault_rev,
                        edit_count,
                        evaluated.clone(),
                    ),
                );
                evaluated
            }
        };

        let colors = cx.theme().colors.clone();
        let content = match result {
            Ok(tree) => self.render_ui_node(
                slot,
                &plugin_id,
                &tree,
                &format!("pblock-{slot}-{block_index}-{lang}"),
                cx,
            ),
            Err(err) => div()
                .px_3()
                .py_2p5()
                .rounded(corner_radius(cx))
                .border_l_2()
                .border_color(colors.danger.opacity(0.75))
                .bg(colors.danger.opacity(0.08))
                .text_color(colors.danger)
                .text_size(px(12.))
                .child(format!("Block `{lang}` error: {err}"))
                .into_any_element(),
        };
        Some(
            div()
                .debug_selector({
                    let l = lang.to_owned();
                    move || format!("plugin-block/{l}")
                })
                .w_full()
                .child(content)
                .into_any_element(),
        )
    }

    pub(super) fn render_ui_node(
        &self,
        slot: usize,
        plugin_id: &str,
        node: &UiNode,
        id_prefix: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let host = StwdiuViewHost {
            workspace: self,
            slot,
            plugin_id,
            cx,
        };
        contwr::declarative::render_view(node, id_prefix, &host, cx)
    }
}

struct StwdiuViewHost<'a, 'b> {
    workspace: &'a Workspace,
    slot: usize,
    plugin_id: &'a str,
    cx: &'a Context<'b, Workspace>,
}

impl contwr::declarative::ViewHost<StwdiuNode> for StwdiuViewHost<'_, '_> {
    fn on_action(
        &self,
        action: &str,
        _payload: Option<String>,
    ) -> contwr::declarative::ActionCallback {
        let ws = self.cx.weak_entity();
        let slot = self.slot;
        let pid = self.plugin_id.to_owned();
        let act = action.to_owned();
        std::rc::Rc::new(move |payload, window, cx| {
            let _ = ws.update(cx, |view, cx| {
                view.dispatch_plugin_action(slot, &pid, &act, payload, window, cx);
            });
        })
    }

    fn is_touch(&self) -> bool {
        self.workspace.touch_ui()
    }

    fn is_compact(&self) -> bool {
        self.workspace.mobile.is_some()
    }

    fn is_full_bleed(&self, ext: &StwdiuNode) -> bool {
        ext.is_full_bleed()
    }

    fn resolve_input(&self, id: &str) -> Option<gpui::Entity<TextInput>> {
        let key = format!("{}:{}:{id}", self.slot, self.plugin_id);
        self.workspace.plugin_inputs.get(&key).cloned()
    }

    fn wrap_input(&self, _id: &str, input: &gpui::Entity<TextInput>, el: Div) -> Div {
        el.on_key_down(plugin_typing(input.clone()))
    }

    fn on_open_link(&self) -> Option<contwr::declarative::LinkCallback> {
        let ws = self.cx.weak_entity();
        let slot = self.slot;
        Some(std::rc::Rc::new(move |path, split, window, cx| {
            let target = PathBuf::from(path);
            let _ = ws.update(cx, |view, cx| {
                if view
                    .vault
                    .as_ref()
                    .is_some_and(|v| v.entries.contains_key(&target))
                {
                    if view.mobile.is_some() && !split {
                        view.follow_mobile(target, window, cx);
                    } else {
                        view.open_link(slot, target, split, window, cx);
                    }
                } else {
                    view.set_notice(format!("Document not found: {}", target.display()), cx);
                }
            });
        }))
    }

    fn render_custom(&self, ext: &StwdiuNode, id_prefix: &str, cx: &App) -> AnyElement {
        let colors = &cx.theme().colors;
        let slot = self.slot;
        let plugin_id = self.plugin_id;
        match ext {
            StwdiuNode::Link {
                label,
                path,
                detail,
                beside,
            } => {
                let target = PathBuf::from(path);
                let open_beside = *beside;
                row()
                    .id(SharedString::from(id_prefix.to_owned()))
                    .role(gpui::Role::Button)
                    .tab_index(0)
                    .cursor_pointer()
                    .gap_2()
                    .px_2p5()
                    .py_1p5()
                    .rounded(corner_radius(cx))
                    .hover(|s| s.bg(colors.hover))
                    .child(icon(IconName::FileText, colors.fg_muted))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.5))
                            .child(label.clone()),
                    )
                    .when_some(detail.clone(), |r, d| {
                        r.child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(12.))
                                .text_color(colors.fg_muted)
                                .child(d),
                        )
                    })
                    .on_click(self.cx.listener(
                        move |view, event: &gpui::ClickEvent, window, cx| {
                            let split = open_beside || event.modifiers().secondary(cx);
                            if view
                                .vault
                                .as_ref()
                                .is_some_and(|v| v.entries.contains_key(&target))
                            {
                                if view.mobile.is_some() && !split {
                                    view.follow_mobile(target.clone(), window, cx);
                                } else {
                                    view.open_link(slot, target.clone(), split, window, cx);
                                }
                            } else {
                                view.set_notice(
                                    format!("Document not found: {}", target.display()),
                                    cx,
                                );
                            }
                        },
                    ))
                    .into_any_element()
            }

            StwdiuNode::Markdown { source } => {
                let (clean, _) = super::markdown_syntax::Syntax::read(source).finish();
                let tree = contwr::markdown::markdown_tree(&clean);
                let reader = contwr::markdown::MarkdownReader::joined(&clean, &tree);
                let mut blocks = Vec::new();
                if let Some(children) = tree.children() {
                    for child in children {
                        reader.block(child, &mut blocks);
                    }
                }
                let ws_follow = self.cx.weak_entity();
                let from_doc = self.workspace.panes[slot]
                    .document()
                    .map(Path::to_owned)
                    .unwrap_or_default();
                let renderer = super::references::render_blocks(
                    SharedString::from(format!("{id_prefix}-md")),
                    blocks,
                    super::references::ReferenceHandlers {
                        follow: std::rc::Rc::new(move |target, window, cx| {
                            let _ = ws_follow.update(cx, |view, cx| {
                                view.follow_target(slot, &from_doc, target, false, window, cx);
                            });
                        }),
                        hold: None,
                        hover: std::rc::Rc::new(|_, _, _| {}),
                        point: None,
                        activate_on_down: false,
                        visual: None,
                        toggle_task: None,
                        image: None,
                        spellcheck: None,
                        active_caret: None,
                        find: None,
                    },
                    super::references::MarkdownLayout {
                        size: contwr::theme::TextSize::Sm,
                        body_px: None,
                        base: None,
                        image_radius: corner_radius(cx).into(),
                    },
                    Vec::new(),
                    cx,
                );
                div().min_w_0().w_full().child(renderer).into_any_element()
            }

            StwdiuNode::Kanban { .. } => {
                self.workspace
                    .render_kanban(slot, plugin_id, id_prefix, ext, self.cx)
            }

            StwdiuNode::Whiteboard {
                id,
                board,
                on_change,
                height,
            } => {
                let mut wb = WhiteboardView::new(
                    SharedString::from(format!("{id_prefix}-wb-{id}")),
                    board.clone(),
                    super::plugin_links::PluginLinks::new(slot, self.cx),
                    self.workspace.mobile.is_some()
                        && slot == 0
                        && self.workspace.panes[slot].document().is_some(),
                );
                if let Some(action) = on_change.clone() {
                    let ws = self.cx.weak_entity();
                    let pid = plugin_id.to_owned();
                    wb = wb.on_change(move |next_board, window, cx| {
                        if let Ok(payload) = serde_json::to_string(&next_board) {
                            let _ = ws.update(cx, |view, cx| {
                                view.dispatch_plugin_action(
                                    slot,
                                    &pid,
                                    &action,
                                    Some(payload),
                                    window,
                                    cx,
                                );
                            });
                        }
                    });
                }
                let mut wrapper = div()
                    .debug_selector({
                        let w = id.clone();
                        move || format!("plugin-whiteboard/{w}")
                    })
                    .w_full()
                    .min_w_0()
                    .overflow_hidden();
                if let Some(h) = height {
                    wrapper = wrapper.h(px(*h));
                } else {
                    wrapper = wrapper.flex_1().min_h_0();
                }
                wrapper.child(wb).into_any_element()
            }

            StwdiuNode::MindMap { id, height, .. } => {
                let mm = self
                    .workspace
                    .mindmap_view(slot, plugin_id, id_prefix, ext, self.cx);
                let mut wrapper = div()
                    .debug_selector({
                        let m = id.clone();
                        move || format!("plugin-mindmap/{m}")
                    })
                    .w_full()
                    .min_w_0()
                    .overflow_hidden();
                if let Some(h) = height {
                    wrapper = wrapper.h(px(*h));
                } else {
                    wrapper = wrapper.flex_1().min_h_0();
                }
                wrapper.child(mm).into_any_element()
            }
        }
    }
}

fn split_board_surface(node: &UiNode) -> Option<(Option<&UiNode>, &UiNode)> {
    match node {
        UiNode::Custom(ext) if ext.is_full_bleed() => Some((None, node)),
        UiNode::Column { children, .. } if children.len() == 2 => {
            if matches!(children[0], UiNode::Row { .. })
                && matches!(&children[1], UiNode::Custom(ext) if ext.is_full_bleed())
            {
                Some((Some(&children[0]), &children[1]))
            } else {
                None
            }
        }
        _ => None,
    }
}
