use std::path::{Path, PathBuf};

use ely_canvas::{MindMap as ElyMindMap, Whiteboard as ElyWhiteboard};
use ely_core::{
    buttons::{Button, ButtonVariant},
    forms::{InputEvent, Switch, TextInput},
    layout::ScrollArea,
    primitives::IconName,
    theme::{ActiveTheme, ControlSize},
};
use ely_project::{
    KanbanBoard as ElyKanbanBoard, KanbanCard as ElyKanbanCard, KanbanColumn as ElyKanbanColumn,
    PomodoroTimer as ElyPomodoroTimer,
};
use gpui::{
    AnyElement, App, Context, FontWeight, Hsla, IntoElement, ParentElement,
    SharedString, Styled, Window, div, prelude::*, px, relative,
};

use crate::{
    config::{self, corner_radius},
    plugins::{
        PluginRegistry, PluginSource, ViewPlacement,
        catalog::{self, CatalogPlugin},
        runtime::{CallInput, DocumentSnapshot, PluginEffect},
        ui::{UiNode, UiTone, WhiteboardBoardSpec, resolve_icon},
    },
    templates,
    vault::{portable_path, word_count},
};

use super::{
    Form, Page, Workspace,
    documents::SidePanel,
    responsive,
    view::{Field, button, column, icon, icon_button, row, small_label},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PluginHookEvent {
    OnOpen,
    OnSave,
    OnCreate,
}

impl Workspace {
    pub(super) fn reload_plugins(&mut self, cx: &mut Context<Self>) {
        let vault_root = self.vault.as_ref().map(|v| v.root.as_path());
        self.plugins = PluginRegistry::load(&self.config_dir, vault_root);
        self.templates = self.plugins.template_registry();
        self.template_error = self.plugins.error_summary();
        self.plugin_block_cache.borrow_mut().clear();
        self.plugin_diagnostics.clear();
        for pane in &mut self.panes {
            pane.markdown = Default::default();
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
        }
        if self.closing_form.is_some_and(|exit| {
            matches!(exit.form, Form::New(crate::templates::TemplateKey::Local(_)))
        }) {
            self.closing_form = None;
            self.creation_fields = Default::default();
        }
        self.refresh_export_templates();
        cx.notify();
    }

    pub(super) fn set_official_plugins_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.official_plugins_enabled == enabled {
            return;
        }
        match config::write_official_plugin_registry(&self.config_dir, enabled) {
            Ok(()) => {
                self.official_plugins_enabled = enabled;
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
        let replace_folder = self
            .plugins
            .plugin(&entry.id)
            .filter(|plugin| plugin.source == PluginSource::Global)
            .map(|plugin| plugin.folder.clone());
        let plugin_name = entry.name.clone();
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
                        view.set_notice(format!("Installed {plugin_name}"), cx);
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
                self.plugin_settings_expanded.remove(plugin_id);
                self.plugin_setting_inputs
                    .retain(|(pid, _), _| pid != plugin_id);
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
            (entry.text.clone(), None, None, None)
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

    fn persist_plugin_state(&self, plugin_id: &str) {
        if let Some(vault) = &self.vault
            && let Some(plugin) = self.plugins.plugin(plugin_id)
        {
            let _ = plugin.save_state(&vault.root);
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
                    self.persist_plugin_state(&plugin_id);
                }
                let notified = out
                    .effects
                    .iter()
                    .any(|e| matches!(e, PluginEffect::Notify(_)));
                self.apply_plugin_effects(slot, out.effects, Some(window), cx);
                if !notified && let Some(msg) = out.value {
                    self.set_notice(msg, cx);
                }
            }
            Err(err) => self.set_status(err, cx),
        }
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
        let plugin_id = view.plugin_id.clone();
        let view_id = view.id.clone();
        match view.placement {
            ViewPlacement::Page => {
                let page = Page::PluginView { plugin_id, view_id };
                if beside && self.can_split {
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
                    self.panes[slot].panel = None;
                } else {
                    self.panes[slot].panel = Some(target);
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
                    self.persist_plugin_state(plugin_id);
                }
                self.plugins.bump_revision();
                self.plugin_block_cache.borrow_mut().clear();
                self.apply_plugin_effects(slot, out.effects, Some(window), cx);
                if let Page::PluginView {
                    plugin_id: pid,
                    view_id: vid,
                } = self.panes[slot].page.clone()
                {
                    self.prepare_plugin_view_inputs(slot, &pid, &vid, window, cx);
                }
                if let Some(SidePanel::Plugin(pid, vid)) = self.panes[slot].panel.clone() {
                    self.prepare_plugin_view_inputs(slot, &pid, &vid, window, cx);
                }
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
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let doc = self.build_document_snapshot(slot, Some(path), cx);
        let mut all_effects = Vec::new();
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
                if out.state_changed
                    && let Some(vault) = &self.vault
                {
                    let _ = plugin.save_state(&vault.root);
                }
                all_effects.extend(out.effects);
            }
        }
        if !all_effects.is_empty() {
            self.apply_plugin_effects(slot, all_effects, window, cx);
        }
    }

    fn apply_plugin_effects(
        &mut self,
        slot: usize,
        effects: Vec<PluginEffect>,
        mut window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let mut changed = false;
        for effect in effects {
            match effect {
                PluginEffect::Notify(message) => {
                    self.set_notice(message, cx);
                    changed = true;
                }
                PluginEffect::InsertText(text) => {
                    if let Some(input) = self.panes[slot].writing_input().cloned() {
                        input.update(cx, |field, cx| {
                            field.insert(&text, cx);
                        });
                        changed = true;
                    } else if let Some(path) = self.panes[slot].document().map(Path::to_owned)
                        && let Some(vault) = &mut self.vault
                        && let Some(entry) = vault.entries.get(&path)
                    {
                        let mut updated = entry.text.clone();
                        if !updated.is_empty() && !updated.ends_with('\n') {
                            updated.push('\n');
                        }
                        updated.push_str(&text);
                        if let Err(err) = vault.save(&path, updated) {
                            self.set_status(err, cx);
                        } else {
                            self.panes[slot].markdown = Default::default();
                            changed = true;
                        }
                    }
                }
                PluginEffect::ReplaceSelection(text) => {
                    if let Some(input) = self.panes[slot].writing_input().cloned() {
                        input.update(cx, |field, cx| {
                            let sel = field.selection();
                            field.select(sel, cx);
                            field.insert(&text, cx);
                        });
                        changed = true;
                    }
                }
                PluginEffect::SetDocumentText(text) => {
                    if let Some(input) = self.panes[slot].writing_input().cloned() {
                        input.update(cx, |field, cx| {
                            let len = field.text().len();
                            field.select(0..len, cx);
                            field.insert(&text, cx);
                        });
                        changed = true;
                    } else if let Some(path) = self.panes[slot].document().map(Path::to_owned)
                        && let Some(vault) = &mut self.vault
                    {
                        if let Err(err) = vault.save_editor_text(&path, text) {
                            self.set_status(err, cx);
                        } else {
                            self.panes[slot].markdown = Default::default();
                            changed = true;
                        }
                    }
                }
                PluginEffect::CreateDocument {
                    path,
                    content,
                    open,
                } => {
                    let target = PathBuf::from(&path);
                    let created = self.vault.as_mut().map(|v| v.create_file(&target, content));
                    match created {
                        Some(Ok(())) => {
                            changed = true;
                            if open && let Some(win) = window.as_deref_mut() {
                                self.open_document(slot, target, win, cx);
                            }
                        }
                        Some(Err(err)) => self.set_status(err, cx),
                        None => {}
                    }
                }
                PluginEffect::WriteDocument { path, content } => {
                    let target = PathBuf::from(&path);
                    let saved = self.vault.as_mut().map(|v| v.save(&target, content));
                    match saved {
                        Some(Ok(())) => {
                            for pane in &mut self.panes {
                                pane.markdown = Default::default();
                            }
                            self.sync_renamed_editor(&target, cx);
                            changed = true;
                        }
                        Some(Err(err)) => self.set_status(err, cx),
                        None => {}
                    }
                }
                PluginEffect::OpenDocument { path, beside } => {
                    let target = PathBuf::from(&path);
                    if let Some(win) = window.as_deref_mut()
                        && self
                            .vault
                            .as_ref()
                            .is_some_and(|v| v.entries.contains_key(&target))
                    {
                        self.open_link(slot, target, beside, win, cx);
                        changed = true;
                    }
                }
                PluginEffect::OpenView { plugin_id, view_id } => {
                    let full_id = format!("{plugin_id}:{view_id}");
                    if let Some(win) = window.as_deref_mut() {
                        self.open_plugin_view(slot, &full_id, false, win, cx);
                        changed = true;
                    }
                }
                PluginEffect::Diagnostics(diags) => {
                    self.plugin_diagnostics = diags;
                    changed = true;
                }
            }
        }
        if changed {
            cx.notify();
        }
    }

    pub(super) fn evaluate_plugin_view(
        &self,
        slot: usize,
        plugin_id: &str,
        view_id: &str,
        cx: &App,
    ) -> Result<UiNode, String> {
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
        plugin
            .render_view(view, &input)
            .map(|out| out.value)
            .map_err(|err| format!("{err:#}"))
    }

    pub(super) fn sync_plugin_inputs_for_tree(
        &mut self,
        slot: usize,
        plugin_id: &str,
        node: &UiNode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut specs = Vec::new();
        collect_text_inputs(node, &mut specs);
        for (id, placeholder, value, action) in specs {
            let key = format!("{plugin_id}:{id}");
            if let Some(existing) = self.plugin_inputs.get(&key).cloned() {
                if !existing.read(cx).focus().is_focused(window)
                    && existing.read(cx).text() != value
                {
                    existing.update(cx, |input, cx| {
                        input.set_text(&value, cx);
                    });
                }
            } else {
                let ph = placeholder.unwrap_or_default();
                let val = value.clone();
                let entity = cx.new(|cx| {
                    let mut input = TextInput::new(window, cx).placeholder(ph);
                    if !val.is_empty() {
                        input.set_text(&val, cx);
                    }
                    input
                });
                let pid = plugin_id.to_owned();
                let act = action.clone();
                let ent_clone = entity.clone();
                let sub = cx.subscribe_in(&entity, window, move |view, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Changed | InputEvent::Submit) {
                        let current = ent_clone.read(cx).text().to_owned();
                        view.dispatch_plugin_action(slot, &pid, &act, Some(current), window, cx);
                    }
                });
                self.plugin_inputs.insert(key.clone(), entity);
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
        if let Ok(tree) = self.evaluate_plugin_view(slot, plugin_id, view_id, cx) {
            self.sync_plugin_inputs_for_tree(slot, plugin_id, &tree, window, cx);
        }
    }

    pub(super) fn render_plugin_page(
        &self,
        slot: usize,
        plugin_id: &str,
        view_id: &str,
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

        let evaluated = self.evaluate_plugin_view(slot, plugin_id, view_id, cx);
        let full_bleed = evaluated.as_ref().is_ok_and(UiNode::has_full_bleed);
        let body = match evaluated {
            Ok(tree) => self.render_ui_node(
                slot,
                plugin_id,
                &tree,
                &format!("pview-{slot}-{plugin_id}-{view_id}"),
                cx,
            ),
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
                .child(
                    row()
                        .justify_between()
                        .items_center()
                        .gap_3()
                        .px_5()
                        .py_2p5()
                        .border_b_1()
                        .border_color(colors.border)
                        .child(
                            row()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap_2()
                                .child(icon(glyph, colors.accent))
                                .child(
                                    div()
                                        .font_family(cx.theme().font_family.clone())
                                        .text_size(px(16.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate()
                                        .child(title),
                                )
                                .when(!description.is_empty(), |r| {
                                    r.child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(12.5))
                                            .text_color(colors.fg_muted)
                                            .child(format!("·   {description}")),
                                    )
                                }),
                        )
                        .child(
                            div().flex_shrink_0().child(icon_button(
                                SharedString::from(format!(
                                    "plugin-view-refresh-{slot}-{plugin_id}-{view_id}"
                                )),
                                "Refresh view",
                                IconName::RefreshCw,
                                cx,
                                move |view, _, cx| {
                                    let _ = &pid_refresh;
                                    view.plugins.bump_revision();
                                    cx.notify();
                                },
                            )),
                        ),
                )
                .child(
                    column()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .p_4()
                        .gap_3()
                        .child(body),
                )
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
                                        move |view, _, cx| {
                                            let _ = &pid_refresh;
                                            view.plugins.bump_revision();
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

        let body = match self.evaluate_plugin_view(slot, plugin_id, view_id, cx) {
            Ok(tree) => self.render_ui_node(
                slot,
                plugin_id,
                &tree,
                &format!("ppanel-{slot}-{plugin_id}-{view_id}"),
                cx,
            ),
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
            .when(!self.plugin_diagnostics.is_empty(), |col| {
                col.child(
                    column()
                        .gap_1()
                        .px_3()
                        .py_2()
                        .rounded(corner_radius(cx))
                        .border_l_2()
                        .border_color(colors.warning.opacity(0.75))
                        .bg(colors.surface)
                        .child(small_label("Notes", colors.fg_muted))
                        .children(self.plugin_diagnostics.iter().map(|d| {
                            let prefix = d.line.map(|l| format!("L{l}: ")).unwrap_or_default();
                            div()
                                .text_size(px(12.))
                                .text_color(colors.fg_muted)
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
        lang: &str,
        source: &str,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let (plugin, block) = self.plugins.block_handler(lang)?;
        let plugin_id = plugin.id.clone();
        let cache_key = (lang.to_ascii_lowercase(), source.to_owned());
        let cached = {
            let cache = self.plugin_block_cache.borrow();
            cache.get(&cache_key).and_then(|(rev, res)| {
                std::rc::Rc::ptr_eq(rev, &self.plugins.revision).then(|| res.clone())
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
                let evaluated = plugin
                    .render_block(block, source, &input)
                    .map(|out| out.value)
                    .map_err(|err| format!("{err:#}"));
                let mut cache = self.plugin_block_cache.borrow_mut();
                if cache.len() > 256 {
                    cache.clear();
                }
                cache.insert(cache_key, (self.plugins.revision.clone(), evaluated.clone()));
                evaluated
            }
        };

        let colors = cx.theme().colors.clone();
        let content = match result {
            Ok(tree) => self.render_ui_node(
                slot,
                &plugin_id,
                &tree,
                &format!("pblock-{slot}-{lang}"),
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
        let colors = cx.theme().colors.clone();
        let tone_color = |tone: UiTone| -> Hsla {
            match tone {
                UiTone::Neutral => colors.border,
                UiTone::Accent => colors.accent,
                UiTone::Success => colors.success,
                UiTone::Warning => colors.warning,
                UiTone::Danger => colors.danger,
                UiTone::Muted => colors.fg_muted,
            }
        };
        let text_tone = |tone: UiTone| -> Hsla {
            match tone {
                UiTone::Neutral => colors.fg,
                UiTone::Accent => colors.accent,
                UiTone::Success => colors.success,
                UiTone::Warning => colors.warning,
                UiTone::Danger => colors.danger,
                UiTone::Muted => colors.fg_muted,
            }
        };

        match node {
            UiNode::Column { gap, children } => {
                let fills = children.iter().any(UiNode::has_full_bleed);
                column()
                    .min_w_0()
                    .when(fills, |c| c.flex_1().min_h_0().w_full())
                    .gap(px(gap.unwrap_or(10.)))
                    .children(children.iter().enumerate().map(|(i, child)| {
                        self.render_ui_node(slot, plugin_id, child, &format!("{id_prefix}-c{i}"), cx)
                    }))
                    .into_any_element()
            }

            UiNode::Row {
                gap,
                wrap,
                children,
            } => row()
                .min_w_0()
                .gap(px(gap.unwrap_or(8.)))
                .when(*wrap, |r| r.flex_wrap())
                .children(children.iter().enumerate().map(|(i, child)| {
                    self.render_ui_node(slot, plugin_id, child, &format!("{id_prefix}-r{i}"), cx)
                }))
                .into_any_element(),

            UiNode::Grid {
                columns,
                gap,
                children,
            } => {
                let gap = px(gap.unwrap_or(10.));
                let cells =
                    div()
                        .gap_y(gap)
                        .children(children.iter().enumerate().map(|(i, child)| {
                            div().min_w_0().child(self.render_ui_node(
                                slot,
                                plugin_id,
                                child,
                                &format!("{id_prefix}-g{i}"),
                                cx,
                            ))
                        }));
                responsive::grid(
                    SharedString::from(format!("{id_prefix}-grid")),
                    u16::from((*columns).clamp(1, 4)),
                    px(154.),
                    gap,
                    cells,
                )
                .into_any_element()
            }

            UiNode::Card {
                title,
                subtitle,
                badge,
                icon: icon_name,
                tone,
                children,
            } => {
                let tint = tone_color(*tone);
                let icon_tint = if *tone == UiTone::Neutral {
                    colors.fg_muted
                } else {
                    tint
                };
                let bg = match tone {
                    UiTone::Neutral | UiTone::Muted => colors.surface,
                    _ => colors.surface.blend(tint.opacity(0.04)),
                };
                let has_header = title.is_some() || badge.is_some() || icon_name.is_some();
                column()
                    .min_w_0()
                    .gap_3()
                    .p_4()
                    .rounded(corner_radius(cx))
                    .bg(bg)
                    .when(has_header, |card| {
                        card.child(
                            column()
                                .min_w_0()
                                .gap_0p5()
                                .child(
                                    row()
                                        .justify_between()
                                        .gap_2()
                                        .child(
                                            row()
                                                .gap_1p5()
                                                .min_w_0()
                                                .when_some(icon_name.as_deref(), |r, name| {
                                                    r.child(icon(
                                                        resolve_icon(Some(name), IconName::Puzzle),
                                                        icon_tint,
                                                    ))
                                                })
                                                .when_some(title.clone(), |r, t| {
                                                    r.child(
                                                        div()
                                                            .text_size(px(15.))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .truncate()
                                                            .child(t),
                                                    )
                                                }),
                                        )
                                        .when_some(badge.clone(), |r, b| {
                                            r.child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_size(px(12.))
                                                    .text_color(colors.fg_muted)
                                                    .child(b),
                                            )
                                        }),
                                )
                                .when_some(subtitle.clone(), |hdr, sub| {
                                    hdr.child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(colors.fg_muted)
                                            .child(sub),
                                    )
                                }),
                        )
                    })
                    .when(!has_header && subtitle.is_some(), |card| {
                        card.child(
                            div()
                                .text_size(px(12.))
                                .text_color(colors.fg_muted)
                                .child(subtitle.clone().unwrap_or_default()),
                        )
                    })
                    .children(children.iter().enumerate().map(|(i, child)| {
                        self.render_ui_node(slot, plugin_id, child, &format!("{id_prefix}-k{i}"), cx)
                    }))
                    .into_any_element()
            }

            UiNode::Heading { level, text } => {
                let size = match level {
                    1 => 22.,
                    2 => 17.,
                    3 => 13.5,
                    _ => 12.5,
                };
                div()
                    .text_size(px(size))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if *level >= 3 {
                        colors.fg_muted
                    } else {
                        colors.fg
                    })
                    .child(text.clone())
                    .into_any_element()
            }

            UiNode::Text {
                text,
                tone,
                bold,
                italic,
                mono,
            } => div()
                .text_size(px(13.5))
                .text_color(text_tone(*tone))
                .when(*bold, |d| d.font_weight(FontWeight::SEMIBOLD))
                .when(*italic, |d| d.italic())
                .when(*mono, |d| d.font_family("monospace"))
                .child(text.clone())
                .into_any_element(),

            UiNode::Badge { text, tone } => {
                let tint = tone_color(*tone);
                div()
                    .px_2()
                    .py_0p5()
                    .rounded(corner_radius(cx))
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .bg(if *tone == UiTone::Neutral || *tone == UiTone::Muted {
                        colors.sunken
                    } else {
                        tint.opacity(0.12)
                    })
                    .text_color(if *tone == UiTone::Neutral {
                        colors.fg_muted
                    } else {
                        text_tone(*tone)
                    })
                    .child(text.clone())
                    .into_any_element()
            }

            UiNode::Stat {
                label,
                value,
                detail,
                tone,
            } => {
                let value_color = match tone {
                    UiTone::Warning => colors.warning,
                    UiTone::Danger => colors.danger,
                    _ => colors.fg,
                };
                column()
                    .min_w_0()
                    .gap_0p5()
                    .px_4()
                    .py_3()
                    .rounded(corner_radius(cx))
                    .bg(colors.surface)
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(value_color)
                            .child(value.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.fg_muted)
                            .child(label.clone()),
                    )
                    .when_some(detail.clone(), |c, d| {
                        c.child(div().text_size(px(11.5)).text_color(colors.fg_muted).child(d))
                    })
                    .into_any_element()
            }

            UiNode::Progress {
                value,
                max,
                label,
                tone,
            } => {
                let pct = (*value / *max).clamp(0., 1.);
                let tint = match tone {
                    UiTone::Warning => colors.warning,
                    UiTone::Danger => colors.danger,
                    _ => colors.accent,
                };
                let pct_label = format!("{}%", (pct * 100.0).round() as u32);
                column()
                    .min_w_0()
                    .gap_1p5()
                    .child(
                        row()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.5))
                                    .text_color(colors.fg)
                                    .child(label.clone().unwrap_or_default()),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(12.))
                                    .text_color(colors.fg_muted)
                                    .child(pct_label),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(4.))
                            .rounded_full()
                            .bg(colors.border)
                            .overflow_hidden()
                            .child(div().h_full().w(relative(pct)).bg(tint)),
                    )
                    .into_any_element()
            }

            UiNode::KeyValue { items } => {
                let last = items.len().saturating_sub(1);
                column()
                    .min_w_0()
                    .children(items.iter().enumerate().map(|(index, item)| {
                        row()
                            .justify_between()
                            .gap_3()
                            .py_1p5()
                            .when(index < last, |r| {
                                r.border_b_1().border_color(colors.border.opacity(0.5))
                            })
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(colors.fg_muted)
                                    .child(item.label.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(match item.tone {
                                        UiTone::Warning => colors.warning,
                                        UiTone::Danger => colors.danger,
                                        UiTone::Muted => colors.fg_muted,
                                        _ => colors.fg,
                                    })
                                    .child(item.value.clone()),
                            )
                    }))
                    .into_any_element()
            }

            UiNode::Table { headers, rows } => {
                let mut table = column()
                    .min_w_0()
                    .rounded(corner_radius(cx))
                    .bg(colors.surface)
                    .overflow_hidden();
                if !headers.is_empty() {
                    table = table.child(
                        row()
                            .bg(colors.sunken.opacity(0.6))
                            .px_3()
                            .py_2()
                            .gap_2()
                            .children(headers.iter().map(|h| {
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(colors.fg_muted)
                                    .child(h.clone())
                            })),
                    );
                }
                for (r_idx, r) in rows.iter().enumerate() {
                    table = table.child(
                        row()
                            .px_3()
                            .py_2()
                            .gap_2()
                            .when(r_idx > 0 || !headers.is_empty(), |el| {
                                el.border_t_1().border_color(colors.border.opacity(0.45))
                            })
                            .children(r.iter().map(|cell| {
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(13.))
                                    .child(cell.clone())
                            })),
                    );
                }
                table.into_any_element()
            }

            UiNode::BarChart { items } => {
                let global_max = items
                    .iter()
                    .map(|item| item.max.unwrap_or(item.value))
                    .fold(0.0_f32, f32::max)
                    .max(1.0);
                column()
                    .min_w_0()
                    .gap_2p5()
                    .children(items.iter().map(|item| {
                        let max_val = item.max.unwrap_or(global_max).max(1.0);
                        let frac = (item.value / max_val).clamp(0., 1.);
                        let tint = match item.tone {
                            UiTone::Warning => colors.warning,
                            UiTone::Danger => colors.danger,
                            _ => colors.accent,
                        };
                        let right = item.detail.clone().unwrap_or_else(|| {
                            if item.value.fract().abs() < 1e-5 {
                                format!("{}", item.value.round() as i64)
                            } else {
                                format!("{:.1}", item.value)
                            }
                        });
                        column()
                            .min_w_0()
                            .gap_1()
                            .child(
                                row()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(13.))
                                            .child(item.label.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .text_size(px(12.))
                                            .text_color(colors.fg_muted)
                                            .child(right),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .h(px(4.))
                                    .rounded_full()
                                    .bg(colors.border)
                                    .overflow_hidden()
                                    .child(div().h_full().w(relative(frac)).bg(tint)),
                            )
                    }))
                    .into_any_element()
            }

            UiNode::Callout {
                title,
                text,
                icon: icon_name,
                tone,
            } => {
                let tint = if *tone == UiTone::Neutral {
                    colors.accent
                } else {
                    tone_color(*tone)
                };
                column()
                    .min_w_0()
                    .gap_1()
                    .px_4()
                    .py_3()
                    .rounded(corner_radius(cx))
                    .border_l_2()
                    .border_color(tint.opacity(0.75))
                    .bg(colors.surface)
                    .when(title.is_some() || icon_name.is_some(), |c| {
                        c.child(
                            row()
                                .gap_1p5()
                                .child(icon(resolve_icon(icon_name.as_deref(), IconName::Info), tint))
                                .when_some(title.clone(), |r, t| {
                                    r.child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if *tone == UiTone::Muted {
                                                colors.fg_muted
                                            } else {
                                                colors.fg
                                            })
                                            .child(t),
                                    )
                                }),
                        )
                    })
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(colors.fg_muted)
                            .child(text.clone()),
                    )
                    .into_any_element()
            }

            UiNode::Markdown { source } => column()
                .min_w_0()
                .gap_1()
                .children(source.lines().map(|line| {
                    let trimmed = line.trim_start();
                    if let Some(h) = trimmed.strip_prefix("### ") {
                        div()
                            .text_size(px(14.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(h.to_owned())
                    } else if let Some(h) = trimmed.strip_prefix("## ") {
                        div()
                            .text_size(px(16.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(h.to_owned())
                    } else if let Some(h) = trimmed.strip_prefix("# ") {
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(h.to_owned())
                    } else {
                        div().text_size(px(13.5)).child(line.to_owned())
                    }
                }))
                .into_any_element(),

            UiNode::Code { language, text } => column()
                .min_w_0()
                .gap_1()
                .p_3()
                .rounded(corner_radius(cx))
                .bg(colors.sunken)
                .when_some(language.clone(), |c, lang| {
                    c.child(
                        div()
                            .text_size(px(11.))
                            .text_color(colors.fg_muted)
                            .child(lang),
                    )
                })
                .child(
                    div()
                        .font_family("monospace")
                        .text_size(px(12.5))
                        .child(text.clone()),
                )
                .into_any_element(),

            UiNode::Divider => div()
                .w_full()
                .h(px(1.))
                .bg(colors.border.opacity(0.5))
                .my_1()
                .into_any_element(),

            UiNode::Button {
                label,
                action,
                payload,
                icon: icon_name,
                tone,
                subtle,
            } => {
                let variant = if *tone == UiTone::Danger {
                    ButtonVariant::Danger
                } else if *tone == UiTone::Accent && !*subtle {
                    ButtonVariant::Subtle
                } else if *subtle {
                    ButtonVariant::Ghost
                } else {
                    ButtonVariant::Subtle
                };
                let pid = plugin_id.to_owned();
                let act = action.clone();
                let pay = payload.clone();
                let mut btn = Button::new(SharedString::from(id_prefix.to_owned()), label.clone())
                    .size(ControlSize::Sm)
                    .variant(variant)
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.dispatch_plugin_action(slot, &pid, &act, pay.clone(), window, cx);
                    }));
                if let Some(name) = icon_name.as_deref() {
                    btn = btn.icon(resolve_icon(Some(name), IconName::Sparkles));
                }
                btn.into_any_element()
            }

            UiNode::Link {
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
                    .on_click(cx.listener(move |view, event: &gpui::ClickEvent, window, cx| {
                        let split = open_beside || event.modifiers().secondary(cx);
                        view.open_link(slot, target.clone(), split, window, cx);
                    }))
                    .into_any_element()
            }

            UiNode::TextInput {
                id,
                label,
                placeholder,
                value,
                ..
            } => {
                let key = format!("{plugin_id}:{id}");
                if let Some(entity) = self.plugin_inputs.get(&key) {
                    column()
                        .min_w_0()
                        .gap_1()
                        .when_some(label.clone(), |c, l| c.child(small_label(l, colors.fg_muted)))
                        .child(Field::new(entity).compact().clearable())
                        .into_any_element()
                } else {
                    column()
                        .min_w_0()
                        .gap_1()
                        .when_some(label.clone(), |c, l| c.child(small_label(l, colors.fg_muted)))
                        .child(
                            div()
                                .px_2()
                                .py_1p5()
                                .rounded(corner_radius(cx))
                                .bg(colors.surface)
                                .text_size(px(12.5))
                                .text_color(colors.fg_muted)
                                .child(if value.is_empty() {
                                    placeholder.clone().unwrap_or_default()
                                } else {
                                    value.clone()
                                }),
                        )
                        .into_any_element()
                }
            }

            UiNode::Toggle {
                label,
                checked,
                action,
            } => {
                let pid = plugin_id.to_owned();
                let act = action.clone();
                let workspace = cx.weak_entity();
                row()
                    .justify_between()
                    .gap_2()
                    .child(div().flex_1().min_w_0().text_size(px(13.)).child(label.clone()))
                    .child(
                        div().flex_shrink_0().child(
                            Switch::new(SharedString::from(id_prefix.to_owned()), *checked)
                                .on_change(move |next, window, cx| {
                                    let val = if next { "true" } else { "false" }.to_owned();
                                    let _ = workspace.update(cx, |view, cx| {
                                        view.dispatch_plugin_action(
                                            slot,
                                            &pid,
                                            &act,
                                            Some(val),
                                            window,
                                            cx,
                                        );
                                    });
                                }),
                        ),
                    )
                    .into_any_element()
            }

            UiNode::Tabs {
                active,
                items,
                action,
            } => row()
                .flex_wrap()
                .gap_1()
                .children(items.iter().enumerate().map(|(i, item)| {
                    let selected = item.id == *active;
                    let pid = plugin_id.to_owned();
                    let act = action.clone();
                    let tab_id = item.id.clone();
                    Button::new(
                        SharedString::from(format!("{id_prefix}-tab-{i}")),
                        item.label.clone(),
                    )
                    .size(ControlSize::Md)
                    .variant(if selected {
                        ButtonVariant::Subtle
                    } else {
                        ButtonVariant::Ghost
                    })
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.dispatch_plugin_action(
                            slot,
                            &pid,
                            &act,
                            Some(tab_id.clone()),
                            window,
                            cx,
                        );
                    }))
                }))
                .into_any_element(),

            UiNode::Timeline { items } => column()
                .min_w_0()
                .gap_2()
                .children(items.iter().enumerate().map(|(i, item)| {
                    let tint = if item.tone == UiTone::Neutral {
                        colors.accent
                    } else {
                        tone_color(item.tone)
                    };
                    let mut card = column()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .px_3()
                        .py_2p5()
                        .rounded(corner_radius(cx))
                        .bg(colors.surface)
                        .child(
                            row()
                                .justify_between()
                                .gap_2()
                                .child(
                                    row()
                                        .gap_2()
                                        .items_baseline()
                                        .min_w_0()
                                        .when_some(item.date.clone(), |r, date| {
                                            r.child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_size(px(11.5))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(colors.accent)
                                                    .child(date),
                                            )
                                        })
                                        .child(
                                            div()
                                                .min_w_0()
                                                .truncate()
                                                .text_size(px(13.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(item.title.clone()),
                                        ),
                                )
                                .when_some(item.badge.clone(), |r, badge| {
                                    r.child(
                                        div()
                                            .flex_shrink_0()
                                            .text_size(px(11.5))
                                            .text_color(colors.fg_muted)
                                            .child(badge),
                                    )
                                }),
                        )
                        .when_some(item.detail.clone(), |c, detail| {
                            c.child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(colors.fg_muted)
                                    .child(detail),
                            )
                        });
                    if let Some(path) = &item.path {
                        let target = PathBuf::from(path);
                        card = card.child(
                            div()
                                .pt_1()
                                .child(button(
                                    SharedString::from(format!("{id_prefix}-tl-{i}")),
                                    "Open document",
                                    IconName::ArrowUpRight,
                                    cx,
                                    move |view, window, cx| {
                                        view.open_link(slot, target.clone(), false, window, cx);
                                    },
                                )),
                        );
                    }
                    row()
                        .items_stretch()
                        .gap_3()
                        .child(
                            column()
                                .items_center()
                                .w(px(12.))
                                .pt_3()
                                .child(div().size(px(7.)).rounded_full().bg(tint.opacity(0.85)))
                                .when(i + 1 < items.len(), |c| {
                                    c.child(div().w(px(1.)).flex_1().mt_1().bg(colors.border))
                                }),
                        )
                        .child(card)
                }))
                .into_any_element(),

            UiNode::Kanban {
                id,
                columns,
                on_move,
                on_open,
                height,
            } => {
                let mut card_paths = std::collections::HashMap::<String, String>::new();
                let mut board = ElyKanbanBoard::new(SharedString::from(format!(
                    "{id_prefix}-kanban-{id}"
                )));
                for col in columns {
                    let mut kanban_col = ElyKanbanColumn::new(col.id.clone(), col.title.clone());
                    for card in &col.cards {
                        if let Some(path) = &card.path {
                            card_paths.insert(card.id.clone(), path.clone());
                        }
                        let tint = tone_color(card.tone);
                        let card_body = column()
                            .gap_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(colors.fg)
                                    .child(card.title.clone()),
                            )
                            .when_some(card.detail.clone(), |c, detail| {
                                c.child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(colors.fg_muted)
                                        .child(detail),
                                )
                            })
                            .when(card.badge.is_some() || card.path.is_some(), |c| {
                                c.child(
                                    row()
                                        .pt_1()
                                        .gap_2()
                                        .items_center()
                                        .flex_wrap()
                                        .when_some(card.badge.clone(), |r, badge| {
                                            r.child(
                                                div()
                                                    .px_1p5()
                                                    .py_0p5()
                                                    .rounded_sm()
                                                    .bg(tint.opacity(0.14))
                                                    .text_size(px(11.))
                                                    .text_color(text_tone(card.tone))
                                                    .child(badge),
                                            )
                                        })
                                        .when_some(card.path.clone(), |r, path| {
                                            let short = Path::new(&path)
                                                .file_stem()
                                                .and_then(|s| s.to_str())
                                                .unwrap_or(&path)
                                                .to_owned();
                                            r.child(
                                                row()
                                                    .gap_1()
                                                    .items_center()
                                                    .text_size(px(11.))
                                                    .text_color(colors.fg_muted)
                                                    .child(icon(IconName::FileText, colors.fg_muted))
                                                    .child(short),
                                            )
                                        }),
                                )
                            });
                        kanban_col = kanban_col.card(
                            ElyKanbanCard::new(card.id.clone(), card_body)
                                .label(card.title.clone()),
                        );
                    }
                    board = board.column(kanban_col);
                }

                if let Some(action) = on_move.clone() {
                    let ws = cx.weak_entity();
                    let pid = plugin_id.to_owned();
                    board = board.on_move(move |card, column, index, window, cx| {
                        let payload = serde_json::json!({
                            "card": card.as_ref(),
                            "column": column.as_ref(),
                            "index": index,
                        })
                        .to_string();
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
                    });
                }

                if on_open.is_some() || !card_paths.is_empty() {
                    let ws = cx.weak_entity();
                    let pid = plugin_id.to_owned();
                    let action = on_open.clone();
                    board = board.on_open(move |card, window, cx| {
                        let key = card.to_string();
                        if let Some(act) = &action {
                            let _ = ws.update(cx, |view, cx| {
                                view.dispatch_plugin_action(
                                    slot,
                                    &pid,
                                    act,
                                    Some(key.clone()),
                                    window,
                                    cx,
                                );
                            });
                        } else if let Some(path) = card_paths.get(&key) {
                            let target = PathBuf::from(path);
                            let _ = ws.update(cx, |view, cx| {
                                view.open_link(slot, target, false, window, cx);
                            });
                        }
                    });
                }

                let mut wrapper = div()
                    .id(SharedString::from(format!("{id_prefix}-kanban-wrap-{id}")))
                    .debug_selector({
                        let k = id.clone();
                        move || format!("plugin-kanban/{k}")
                    })
                    .w_full()
                    .min_w_0()
                    .min_h_0()
                    .overflow_x_scroll();
                if let Some(h) = height {
                    wrapper = wrapper.h(px(*h));
                } else {
                    wrapper = wrapper.flex_1().min_h(px(360.));
                }
                wrapper.child(board).into_any_element()
            }

            UiNode::Whiteboard {
                id,
                board,
                on_change,
                height,
            } => {
                let mut wb = ElyWhiteboard::new(
                    SharedString::from(format!("{id_prefix}-wb-{id}")),
                    board.to_ely_board(),
                );
                if let Some(action) = on_change.clone() {
                    let ws = cx.weak_entity();
                    let pid = plugin_id.to_owned();
                    wb = wb.on_change(move |next_board, window, cx| {
                        let spec = WhiteboardBoardSpec::from_ely_board(&next_board);
                        if let Ok(payload) = serde_json::to_string(&spec) {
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
                    .rounded(corner_radius(cx))
                    .border_1()
                    .border_color(colors.border)
                    .overflow_hidden();
                if let Some(h) = height {
                    wrapper = wrapper.h(px(*h));
                } else {
                    wrapper = wrapper.flex_1().min_h(px(420.));
                }
                wrapper.child(wb).into_any_element()
            }

            UiNode::MindMap {
                id,
                root,
                selected,
                viewport,
                on_select,
                on_add,
                on_remove,
                on_rename,
                on_viewport,
                height,
            } => {
                let mut mm = ElyMindMap::new(
                    SharedString::from(format!("{id_prefix}-mm-{id}")),
                    root.to_ely_topic(),
                    viewport.to_ely_viewport(),
                )
                .selected(selected.clone());

                if let Some(action) = on_select.clone() {
                    let ws = cx.weak_entity();
                    let pid = plugin_id.to_owned();
                    mm = mm.on_select(move |key, window, cx| {
                        let payload = key.map(|k| k.to_string()).unwrap_or_default();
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
                    });
                }
                if let Some(action) = on_add.clone() {
                    let ws = cx.weak_entity();
                    let pid = plugin_id.to_owned();
                    mm = mm.on_add(move |parent, window, cx| {
                        let payload = parent.to_string();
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
                    });
                }
                if let Some(action) = on_remove.clone() {
                    let ws = cx.weak_entity();
                    let pid = plugin_id.to_owned();
                    mm = mm.on_remove(move |key, window, cx| {
                        let payload = key.to_string();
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
                    });
                }
                if let Some(action) = on_rename.clone() {
                    let ws = cx.weak_entity();
                    let pid = plugin_id.to_owned();
                    mm = mm.on_rename(move |key, text, window, cx| {
                        let payload = serde_json::json!({
                            "key": key.as_ref(),
                            "text": text.as_ref(),
                        })
                        .to_string();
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
                    });
                }
                if let Some(action) = on_viewport.clone() {
                    let ws = cx.weak_entity();
                    let pid = plugin_id.to_owned();
                    mm = mm.on_viewport(move |vp, window, cx| {
                        let payload = serde_json::json!({
                            "x": vp.x,
                            "y": vp.y,
                            "zoom": vp.zoom,
                        })
                        .to_string();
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
                    });
                }

                let mut wrapper = div()
                    .debug_selector({
                        let m = id.clone();
                        move || format!("plugin-mindmap/{m}")
                    })
                    .w_full()
                    .min_w_0()
                    .rounded(corner_radius(cx))
                    .border_1()
                    .border_color(colors.border)
                    .overflow_hidden();
                if let Some(h) = height {
                    wrapper = wrapper.h(px(*h));
                } else {
                    wrapper = wrapper.flex_1().min_h(px(420.));
                }
                wrapper.child(mm).into_any_element()
            }

            UiNode::Pomodoro {
                id,
                focus_minutes,
                short_break_minutes,
                long_break_minutes,
                rounds,
                on_phase,
            } => {
                let mut timer = ElyPomodoroTimer::new(SharedString::from(format!(
                    "{id_prefix}-pomodoro-{id}"
                )))
                .minutes(
                    u64::from((*focus_minutes).max(1)),
                    u64::from((*short_break_minutes).max(1)),
                    u64::from((*long_break_minutes).max(1)),
                )
                .rounds((*rounds).max(1));

                if let Some(action) = on_phase.clone() {
                    let ws = cx.weak_entity();
                    let pid = plugin_id.to_owned();
                    timer = timer.on_phase(move |phase, window, cx| {
                        let payload = phase.key().to_owned();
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
                    });
                }

                div()
                    .debug_selector({
                        let p = id.clone();
                        move || format!("plugin-pomodoro/{p}")
                    })
                    .child(timer)
                    .into_any_element()
            }
        }
    }
}

fn collect_text_inputs(
    node: &UiNode,
    out: &mut Vec<(String, Option<String>, String, String)>,
) {
    match node {
        UiNode::TextInput {
            id,
            placeholder,
            value,
            action,
            ..
        } => {
            out.push((id.clone(), placeholder.clone(), value.clone(), action.clone()));
        }
        UiNode::Column { children, .. }
        | UiNode::Row { children, .. }
        | UiNode::Grid { children, .. }
        | UiNode::Card { children, .. } => {
            for child in children {
                collect_text_inputs(child, out);
            }
        }
        _ => {}
    }
}
