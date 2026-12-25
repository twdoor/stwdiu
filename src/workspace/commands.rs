use contwr::surfaces::page_radius;
use contwr::theme::corner_radius;
use contwr::controls::IconButton;
use contwr::overlays::Tooltip;
use crate::workspace::file_query;
use contwr::search::match_rank;
use contwr::controls::Field;
use contwr::layout::column;
use contwr::layout::icon;
use contwr::layout::row;
use contwr::surfaces::toolbar_panel;
use std::path::PathBuf;

use contwr::icons::IconName;
use contwr::primitives::FocusScope;
use contwr::theme::{ActiveTheme, ControlSize};
use gpui::{
    ClickEvent, Context, Div, Keystroke, ParentElement, Role, SharedString, Styled, Window, div,
    prelude::*, px,
};

use crate::{
    actions::Action,
    config::keybinds::shortcut,
    vault::{Kind, VaultModule},
};

use super::{
    Form, Page, Workspace,
    settings::Tab,
    view::{display_name, kind_icon},
};

#[derive(Clone)]
enum Target {
    Document(PathBuf),
    Page(Page),
    Action(Action),
}

struct CommandRow {
    id: SharedString,
    label: SharedString,
    detail: Option<SharedString>,
    icon: IconName,
    target: Target,
}

impl Workspace {
    pub(super) fn toggle_command_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.form, Some((_, Form::Commands))) {
            self.close_form(window, cx);
        } else {
            self.show_form(self.active, Form::Commands, window, cx);
        }
    }

    fn command_results(&self, slot: usize, input: &str) -> Vec<CommandRow> {
        let input = input.trim_start();
        let command_query = input.strip_prefix('>');
        let query = file_query(command_query.unwrap_or(input));
        let mut results = Vec::new();
        if let Some(vault) = &self.vault
            && command_query.is_none()
        {
            results.extend(vault.entries.iter().filter_map(|(path, entry)| {
                if vault.exported_copies.contains(path) {
                    return None;
                }
                let display = crate::vault::portable_path(path);
                let rank = match_rank(&entry.title, &query)
                    .map(|rank| (rank, 0))
                    .into_iter()
                    .chain(match_rank(&display, &query).map(|rank| (rank, 1)))
                    .min()?;
                Some((
                    rank,
                    CommandRow {
                        id: format!("command-file/{display}").into(),
                        label: entry.title.clone().into(),
                        detail: Some(display.into_owned().into()),
                        icon: kind_icon(entry.kind),
                        target: Target::Document(path.clone()),
                    },
                ))
            }));
            if self.module_enabled(VaultModule::Moodboards) {
                results.extend(vault.moodboards.iter().filter_map(|(path, (board, _))| {
                    let display = crate::vault::portable_path(path);
                    let title = if board.title.trim().is_empty() {
                        path.parent().map_or_else(|| "Moodboard".into(), display_name)
                    } else {
                        board.title.clone()
                    };
                    let rank = match_rank(&title, &query)
                        .map(|rank| (rank, 0))
                        .into_iter()
                        .chain(match_rank(&display, &query).map(|rank| (rank, 1)))
                        .min()?;
                    Some((
                        rank,
                        CommandRow {
                            id: format!("command-board/{display}").into(),
                            label: title.into(),
                            detail: Some(display.into_owned().into()),
                            icon: IconName::LayoutGrid,
                            target: Target::Page(Page::Moodboard(path.clone())),
                        },
                    ))
                }));
            }
            if self.module_enabled(VaultModule::Kanban) {
                results.extend(vault.kanbans.iter().filter_map(|(path, (board, _))| {
                    let display = crate::vault::portable_path(path);
                    let title = if board.title.trim().is_empty() {
                        path.parent().map_or_else(|| "Kanban".into(), display_name)
                    } else {
                        board.title.clone()
                    };
                    let rank = match_rank(&title, &query)
                        .map(|rank| (rank, 0))
                        .into_iter()
                        .chain(match_rank(&display, &query).map(|rank| (rank, 1)))
                        .min()?;
                    Some((
                        rank,
                        CommandRow {
                            id: format!("command-kanban/{display}").into(),
                            label: title.into(),
                            detail: Some(display.into_owned().into()),
                            icon: IconName::Columns2,
                            target: Target::Page(Page::Kanban(path.clone())),
                        },
                    ))
                }));
            }
        }

        for action in self.actions() {
            if action == Action::Palette || !self.action_available(slot, &action) {
                continue;
            }
            let label = if (self.split || self.mobile_split()) && action == Action::Split {
                "Switch to single pane".to_owned()
            } else {
                self.action_label(&action)
            };
            let mut details: Vec<_> = if self.platform().hardware_keyboard {
                self.keybinds.for_action(&action).collect()
            } else {
                Vec::new()
            };
            let rank = if action.matches_topic(&query)
                || details.iter().any(|key| key.eq_ignore_ascii_case(&query))
            {
                (0, std::cmp::Reverse(0))
            } else if let Some(rank) = match_rank(&label, &query) {
                rank
            } else {
                continue;
            };
            let (id, glyph) = match &action {
                Action::Template(id) => {
                    details.insert(0, id);
                    let glyph = self
                        .templates
                        .find_local(id)
                        .and_then(|(_, t)| t.icon.as_deref())
                        .map(|icon| contwr::icons::resolve_icon(Some(icon), action.icon()))
                        .unwrap_or_else(|| action.icon());
                    (format!("command-template/{id}"), glyph)
                }
                Action::PluginCommand(id) => {
                    if let Some((_, cmd)) = self.plugins.command(id) {
                        details.insert(0, &cmd.plugin_name);
                        let glyph = contwr::icons::resolve_icon(cmd.icon.as_deref(), action.icon());
                        (format!("command-plugin/{id}"), glyph)
                    } else {
                        (format!("command-plugin/{id}"), action.icon())
                    }
                }
                Action::PluginView(id) => {
                    if let Some((_, view)) = self.plugins.view(id) {
                        details.insert(0, &view.plugin_name);
                        let glyph = contwr::icons::resolve_icon(view.icon.as_deref(), action.icon());
                        (format!("command-plugin-view/{id}"), glyph)
                    } else {
                        (format!("command-plugin-view/{id}"), action.icon())
                    }
                }
                _ => (format!("command/{label}"), action.icon()),
            };
            results.push((
                (rank, 0),
                CommandRow {
                    id: id.into(),
                    label: label.into(),
                    detail: (!details.is_empty()).then(|| details.join("  ").into()),
                    icon: glyph,
                    target: Target::Action(action),
                },
            ));
        }
        let formatting_first = query.is_empty() && self.search_panel.has_selection;
        results.sort_by_key(|(rank, row)| {
            let formatting =
                matches!(&row.target,Target::Action(action) if Action::FORMATTING.contains(action));
            (formatting_first && !formatting, *rank)
        });
        results.into_iter().map(|(_, row)| row).collect()
    }

    pub(super) fn search_panel_key(
        &mut self,
        slot: usize,
        form: Form,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.form_input.read(cx).focus().is_focused(window) {
            return false;
        }
        match key.key.as_str() {
            "up" | "down" if !key.modifiers.modified() => {
                let input = self.form_input.read(cx).text();
                let count = if form == Form::Commands {
                    self.command_results(slot, input).len()
                } else {
                    self.link_options(slot, form, input).len()
                };
                self.search_panel.step(count, key.key == "up");
                cx.notify();
                true
            }
            "enter"
                if form == Form::Commands
                    && key.modifiers == gpui::Modifiers::secondary_key(cx) =>
            {
                self.run_selected_command(slot, true, window, cx);
                true
            }
            _ => false,
        }
    }

    pub(super) fn run_selected_command(
        &mut self,
        slot: usize,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let results = self.command_results(slot, self.form_input.read(cx).text());
        let selected = self
            .search_panel
            .selected
            .min(results.len().saturating_sub(1));
        if let Some(row) = results.into_iter().nth(selected) {
            self.run_command(slot, row.target, beside, window, cx);
        }
    }

    fn run_command(
        &mut self,
        slot: usize,
        target: Target,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.form != Some((slot, Form::Commands)) {
            return;
        }
        self.close_form(window, cx);
        match target {
            Target::Document(path) => {
                if !beside
                    && self.show_split()
                    && self.panes[slot].picker.is_none()
                    && self
                        .panes
                        .iter()
                        .all(|pane| pane.document() != Some(path.as_path()))
                {
                    self.show_form(slot, Form::PlaceDocument, window, cx);
                    self.pending_document = Some(path);
                } else {
                    self.open_link(slot, path, beside, window, cx);
                }
            }
            Target::Page(page) => {
                self.open_project_page(slot, page, beside, window, cx);
            }
            Target::Action(Action::PluginView(id)) => {
                self.open_plugin_view(slot, &id, beside, window, cx)
            }
            Target::Action(action) => self.run_action(slot, action, window, cx),
        }
    }

    pub(super) fn actions(&self) -> impl Iterator<Item = Action> + '_ {
        Action::ALL
            .iter()
            .cloned()
            .chain(
                self.templates
                    .local()
                    .map(|(_, template)| Action::Template(template.id.to_string())),
            )
            .chain(
                self.plugins
                    .commands()
                    .map(|cmd| Action::PluginCommand(cmd.full_id.clone())),
            )
            .chain(
                self.plugins
                    .views()
                    .map(|view| Action::PluginView(view.full_id.clone())),
            )
    }

    pub(super) fn action_label(&self, action: &Action) -> String {
        if !self.platform().raw_paths && *action == Action::NewVault {
            return "New on-device vault".into();
        }
        if let Action::Template(id) = action
            && let Some((_, template)) = self
                .templates
                .local()
                .find(|(_, template)| template.id == *id)
        {
            return template.action_label("New");
        }
        if let Action::PluginCommand(id) = action
            && let Some((_, cmd)) = self.plugins.command(id)
        {
            return cmd.name.clone();
        }
        if let Action::PluginView(id) = action
            && let Some((_, view)) = self.plugins.view(id)
        {
            return match view.placement {
                crate::plugins::ViewPlacement::Page => format!("Open {}", view.name),
                crate::plugins::ViewPlacement::Panel => format!("Toggle {} panel", view.name),
            };
        }
        let mut label = action.name();
        label[..1].make_ascii_uppercase();
        label
    }

    pub(super) fn action_available(&self, slot: usize, action: &Action) -> bool {
        use Action::*;
        if let Some(phone) = &self.mobile
            && (phone.loading
                || self.form.is_some_and(|(_, form)| form != Form::Commands)
                || phone.forgetting.is_some()
                || phone.links_open
                || phone.export_open)
        {
            return false;
        }
        let platform = self.platform();
        match action {
            Palette
            | Settings
            | Plugins
            | Appearance
            | Browse
            | NewVault
            | Spellcheck
            | TypewriterMode
            | FocusMode
            | SmartTypography => return true,
            PluginCommand(id) => {
                if let Some((_, cmd)) = self.plugins.command(id)
                    && cmd.context == crate::plugins::CommandContext::Always
                {
                    return true;
                }
            }
            Shortcuts => return platform.hardware_keyboard,
            Open => return platform.raw_paths,
            _ => {}
        }
        let Some(vault) = &self.vault else {
            return false;
        };
        let pane = &self.panes[slot];
        let editing = if self.mobile.is_some() {
            self.mobile_editing()
        } else {
            pane.writing_input().is_some()
        };
        match action {
            Palette
            | Settings
            | Plugins
            | Shortcuts
            | Appearance
            | Browse
            | Open
            | NewVault
            | Spellcheck
            | TypewriterMode
            | FocusMode
            | SmartTypography => {
                unreachable!()
            }
            Library => self.mobile.as_ref().is_none_or(|phone| {
                phone.library.current != crate::mobile_storage::Location::Library
            }),
            Back => self
                .mobile
                .as_ref()
                .map_or(!pane.history.is_empty(), |phone| {
                    phone.library.current != crate::mobile_storage::Location::Library
                }),
            Forward => self
                .mobile
                .as_ref()
                .map_or(!pane.forward.is_empty(), |phone| !phone.forward.is_empty()),
            Sidebar => self.mobile.as_ref().is_none_or(|phone| phone.indexed),
            Split => self
                .mobile
                .as_ref()
                .map_or(self.can_split, |phone| phone.indexed && pane.document().is_some()),
            Swap => self.show_split() || self.mobile_split(),
            Home => self.mobile.as_ref().is_none_or(|phone| {
                !matches!(
                    phone.library.current,
                    crate::mobile_storage::Location::Home { .. }
                )
            }),
            Files => self.mobile.as_ref().is_none_or(|phone| {
                !matches!(
                    phone.library.current,
                    crate::mobile_storage::Location::Folder { .. }
                )
            }),
            Refresh | NewText | NewManuscript | NewOutline | NewWiki | NewFolder | SearchVault => {
                true
            }
            NewMoodboard => self.module_enabled(VaultModule::Moodboards),
            NewKanban => self.module_enabled(VaultModule::Kanban),
            Find | Replace | Export => pane.document().is_some(),
            Save => {
                if self.mobile.is_some() {
                    editing
                } else {
                    true
                }
            }
            Bold | Italic | Strike | Highlight | Code | Quote | Bullets => editing,
            Link => editing,
            Undo | Redo => {
                editing
                    || self.is_manuscript(slot)
                    || (self.mobile.is_none()
                        && self.doc_plugin_history_available(slot, *action == Redo))
            }
            NewEntry => self.mobile.is_none() || self.mobile_entry_folder().is_some(),
            NewCategory => {
                if self.mobile.is_some() {
                    self.mobile_entry_folder().is_some()
                } else {
                    self.wiki_context(slot).is_some()
                }
            }
            Rename => self
                .mobile
                .as_ref()
                .map_or(pane.document().is_some(), |phone| {
                    !phone.in_chapter()
                        && pane.document().is_some_and(|path| !vault.is_export(path))
                }),
            Move => {
                self.mobile
                    .as_ref()
                    .is_none_or(|phone| !phone.in_chapter())
                    && pane.document().is_some_and(|path| !vault.is_export(path))
            }
            Template(id) => self.templates.local().any(|(_, t)| t.id == *id),
            PluginCommand(id) => {
                let Some((_, cmd)) = self.plugins.command(id) else {
                    return false;
                };
                match cmd.context {
                    crate::plugins::CommandContext::Always
                    | crate::plugins::CommandContext::Vault => true,
                    crate::plugins::CommandContext::Document => pane.document().is_some(),
                    crate::plugins::CommandContext::Editor => editing,
                    crate::plugins::CommandContext::Selection => {
                        editing
                            && (!matches!(self.form, Some((_, Form::Commands)))
                                || self.search_panel.has_selection)
                    }
                }
            }
            PluginView(id) => {
                let Some((_, view)) = self.plugins.view(id) else {
                    return false;
                };
                match view.placement {
                    crate::plugins::ViewPlacement::Page => true,
                    crate::plugins::ViewPlacement::Panel => {
                        pane.document().is_some_and(|p| self.document_plugin_view(p).is_none())
                    }
                }
            }
            NewSection => pane.document().is_some_and(|path| {
                vault.entries[path].kind == Kind::Outline && !pane.editors.contains_key(path)
            }),
            Chapters => self.is_manuscript(slot),
            Attach | LinkOutline if self.mobile.is_some() => self.can_attach_chapter(slot),
            NewChapter | Attach | SplitChapter | Duplicate | ApplyOrder | Import | LinkOutline => {
                self.is_manuscript(slot)
                    && pane.document().is_some_and(|path| {
                        !vault.is_export(path)
                            && match action {
                                SplitChapter => self.manuscript_editor(slot).is_some(),
                                ApplyOrder | Import => vault.outline(path).is_some(),
                                _ => true,
                            }
                    })
            }
        }
    }

    pub(super) fn intercept_shortcut(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.platform().hardware_keyboard {
            return false;
        }
        let m = key.modifiers;
        if !(m.control || m.alt || m.platform || (key.key.len() > 1 && key.key.starts_with('f'))) {
            return false;
        }
        let Ok(stroke) = shortcut(key) else {
            return false;
        };
        let slot = self.active;
        let editor_focused = self.form.is_none()
            && (self.focus.is_focused(window)
                || self.panes[slot]
                    .writing_input()
                    .is_some_and(|input| input.read(cx).focus().is_focused(window)));
        let Some(action) = self.keybinds.get(&stroke) else {
            // In writing panes the user's unbind also overrides the input's built-in history keys.
            return editor_focused
                && m.secondary(cx)
                && !m.alt
                && (key.key == "z" || (!cfg!(target_os = "macos") && key.key == "y" && !m.shift));
        };
        if self.mobile.is_some() && self.form.is_some() && *action != Action::Palette {
            return false;
        }
        let allowed = match action {
            Action::Palette
            | Action::SearchVault
            | Action::Settings
            | Action::Plugins
            | Action::Appearance
            | Action::Shortcuts
            | Action::Spellcheck
            | Action::TypewriterMode
            | Action::FocusMode
            | Action::SmartTypography
            | Action::Save
            | Action::Open => true,
            Action::Find | Action::Replace => self.form.is_none() && self.context_menu.is_none(),
            Action::NewText => !self.form.is_some_and(|(_, form)| form.file_creation()),
            Action::Bold
            | Action::Italic
            | Action::Strike
            | Action::Highlight
            | Action::Code
            | Action::Quote
            | Action::Bullets
            | Action::Link
            | Action::Undo
            | Action::Redo => editor_focused && self.context_menu.is_none(),
            _ => self.form.is_none() && self.context_menu.is_none(),
        };
        if let Action::PluginCommand(id) = action
            && let Some((_, cmd)) = self.plugins.command(id)
            && cmd.context == crate::plugins::CommandContext::Selection
            && !self.panes[slot]
                .writing_input()
                .is_some_and(|i| !i.read(cx).selection().is_empty())
        {
            return false;
        }
        if !allowed || !self.action_available(slot, action) {
            return false;
        }
        // Intercept before the input handles native shortcuts. GPUI supplies the
        // repeat flag on the following raw key-down event only.
        self.pending_shortcut = Some(action.clone());
        true
    }

    pub(super) fn dispatch_shortcut(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(action) = self.pending_shortcut.take() {
            if !event.is_held || matches!(action, Action::Undo | Action::Redo) {
                self.run_action(self.active, action, window, cx);
            }
            cx.stop_propagation();
        }
    }

    pub(super) fn run_action(
        &mut self,
        slot: usize,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mobile.is_some() && self.run_mobile_action(&action, window, cx) {
            return;
        }
        use Action::*;
        match action {
            Palette => self.toggle_command_panel(window, cx),
            Settings => self.show_form(slot, Form::Settings, window, cx),
            Plugins => self.open_settings_tab(Tab::Plugins, window, cx),
            Shortcuts => self.open_settings_tab(Tab::Shortcuts, window, cx),
            Appearance => self.open_settings_tab(Tab::Appearance, window, cx),
            Sidebar => self.toggle_sidebar(window, cx),
            Split => self.toggle_split(window, cx),
            Swap => self.swap_panes(window, cx),
            Back | Forward => self.travel(slot, action == Forward, window, cx),
            Bold | Italic | Strike | Highlight | Code | Quote | Bullets => {
                self.format_text(slot, &action, window, cx)
            }
            Link => self.show_form(slot, Form::InsertLink, window, cx),
            Find => self.open_find_bar(slot, false, window, cx),
            Replace => self.open_find_bar(slot, true, window, cx),
            SearchVault => {
                if matches!(self.form, Some((_, Form::VaultSearch))) {
                    self.close_form(window, cx);
                } else {
                    self.show_form(slot, Form::VaultSearch, window, cx);
                }
            }
            Spellcheck => self.toggle_spellcheck(cx),
            TypewriterMode => self.toggle_typewriter_mode(cx),
            FocusMode => self.toggle_focus_mode(cx),
            SmartTypography => self.toggle_smart_typography(cx),
            Undo | Redo => {
                let redo = action == Redo;
                if self.panes[slot].writing_input().is_none()
                    && self.step_doc_plugin_history(slot, redo, window, cx)
                {
                    return;
                }
                if !self.step_chapter_history(slot, redo, window, cx)
                    && self.panes[slot].writing_input().is_some()
                {
                    self.focus_pane(slot, window, cx);
                    if redo {
                        window.dispatch_action(Box::new(contwr::controls::Redo), cx);
                    } else {
                        window.dispatch_action(Box::new(contwr::controls::Undo), cx);
                    }
                }
            }
            Browse => self.browse(window, cx),
            Open => self.show_form(slot, Form::Folder, window, cx),
            NewVault => self.show_form(slot, Form::NewVault, window, cx),
            Save => {
                if let Some((form_slot, Form::TemplateField(line_start))) = self.form {
                    let input = self.form_input.read(cx).text().to_owned();
                    self.submit_template_field(form_slot, line_start, &input, window, cx);
                }
                self.flush(cx);
            }
            Files => self.show_form(slot, Form::Files, window, cx),
            Refresh => self.refresh(window, cx),
            Home => self.vault_home_only(window, cx),
            Library => self.close_vault(window, cx),
            NewText if self.form == Some((slot, Form::Files)) => {
                self.new_file_here(slot, self.file_browser.folder.clone(), window, cx)
            }
            NewText => self.show_form(slot, Form::new_document(Kind::Text), window, cx),
            NewManuscript => self.show_form(slot, Form::new_document(Kind::Manuscript), window, cx),
            NewOutline => self.show_form(slot, Form::new_document(Kind::Outline), window, cx),
            NewEntry => self.show_form(slot, Form::new_document(Kind::Wiki), window, cx),
            NewWiki => self.show_form(slot, Form::NewWiki, window, cx),
            NewMoodboard => self.show_form(slot, Form::NewMoodboard, window, cx),
            NewKanban => self.show_form(slot, Form::NewKanban, window, cx),
            NewFolder => self.show_new_vault_folder(slot, false, window, cx),
            NewCategory => self.show_form(slot, Form::NewCategory, window, cx),
            Rename => {
                if let Some(path) = self.panes[slot].document().map(ToOwned::to_owned) {
                    let title = self.vault.as_ref().unwrap().entries[&path].title.clone();
                    self.show_document_rename(slot, path, &title, window, cx);
                }
            }
            Move => self.move_current_document(slot, window, cx),
            Export => self.open_export_page(slot, window, cx),
            Chapters => self.show_form(slot, Form::Contents, window, cx),
            NewChapter => self.show_form(slot, Form::NewChapter, window, cx),
            Attach => self.show_form(slot, Form::Attach(None), window, cx),
            SplitChapter => self.split_current_chapter(slot, window, cx),
            Duplicate => self.show_form(slot, Form::DuplicateManuscript, window, cx),
            ApplyOrder | Import => {
                self.update_manuscript_from_outline(slot, action == Import, window, cx)
            }
            LinkOutline => self.show_form(slot, Form::LinkOutline, window, cx),
            NewSection => self.show_form(slot, Form::OutlineAdd(None), window, cx),
            Template(id) => {
                let key = self
                    .templates
                    .local()
                    .find(|(_, template)| template.id == id)
                    .map(|(key, _)| key);
                if let Some(key) = key {
                    self.show_form(slot, Form::New(key), window, cx);
                }
            }
            PluginCommand(id) => self.run_plugin_command(slot, &id, window, cx),
            PluginView(id) => self.open_plugin_view(slot, &id, false, window, cx),
        }
    }

    fn toggle_command_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.form_input.update(cx, |input, cx| {
            let query = input.text().trim_start();
            let text = match query.strip_prefix('>') {
                Some(query) => query.trim_start().to_owned(),
                None => format!("> {query}"),
            };
            input.set_text(text, window, cx);
        });
        window.focus(&self.form_input.read(cx).focus().clone(), cx);
    }

    pub(super) fn command_panel_view(&self, slot: usize, cx: &Context<Self>) -> Div {
        let query = self.form_input.read(cx).text();
        let commands_only = query.trim_start().starts_with('>');
        let results = self.command_results(slot, query);
        let selected = self
            .search_panel
            .selected
            .min(results.len().saturating_sub(1));
        let has_files = self.vault.is_some() && !commands_only;
        let sheet = self.platform().sheet_forms;
        let has_keyboard = self.platform().hardware_keyboard;

        let can_open_beside = results.get(selected).is_some_and(|result| match &result.target {
            Target::Document(_) | Target::Page(_) => true,
            Target::Action(Action::PluginView(id)) => self
                .plugins
                .view(id)
                .is_some_and(|(_, v)| v.placement == crate::plugins::ViewPlacement::Page),
            _ => false,
        });
        let colors = &cx.theme().colors;
        let hint = if results.is_empty() {
            if has_keyboard {
                "Try a title, an action or a shortcut"
            } else {
                "Try a title or an action"
            }
        } else if can_open_beside && self.can_split {
            if cfg!(target_os = "macos") {
                "Enter to open    ⌘ Enter to open beside"
            } else {
                "Enter to open    Ctrl+Enter to open beside"
            }
        } else if query.is_empty() && self.search_panel.has_selection {
            "Format the selection or search for a command"
        } else if has_files {
            "Type > to show commands only"
        } else {
            "↑ ↓ to choose    Enter to run"
        };
        let footer = row()
            .flex_shrink_0()
            .justify_between()
            .px_3()
            .py_1()
            .gap_2()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(colors.fg_muted)
                    .child(hint),
            )
            .when(has_keyboard, |bar| {
                bar.child(div().debug_selector(|| "command-shortcuts".into()).child(
                    super::view::button(
                        "command-shortcuts",
                        "Shortcuts",
                        IconName::Keyboard,
                        cx,
                        |view, window, cx| {
                            view.open_settings_tab(Tab::Shortcuts, window, cx);
                        },
                    ),
                ))
            });

        let control = if sheet {
            ControlSize::Lg
        } else {
            ControlSize::Md
        };
        let panel_width = self.appearance.layout.writing_width.clamp(620., 760.);
        let header_controls = row()
            .w_full()
            .gap_2()
            .child(
                div().flex_1().min_w_0().child(
                    Field::new(&self.form_input)
                        .icon(IconName::Search)
                        .clearable(),
                ),
            )
            .when(self.vault.is_some(), |bar| {
                bar.child(
                    div()
                        .id("command-filter")
                        .debug_selector(|| "command-filter".into())
                        .child(
                            IconButton::new("commands-only", IconName::Terminal)
                                .size(control)
                                .selected(commands_only)
                                .tooltip(if commands_only {
                                    "Show files and commands"
                                } else {
                                    "Show commands only"
                                })
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.toggle_command_filter(window, cx)
                                })),
                        ),
                )
            })
            .child(
                IconButton::new("close-command-panel", IconName::X)
                    .size(control)
                    .tooltip("Close command panel")
                    .on_click(cx.listener(|view, _, window, cx| view.close_form(window, cx))),
            );

        let list =
            column()
                .id("command-results")
                .role(Role::ListBox)
                .min_h_0()
                .when(sheet, |list| list.flex_1().p_2())
                .when(!sheet, |list| list.px_2().pt_1().pb_2())
                .overflow_y_scroll()
                .track_scroll(&self.search_panel.scroll)
                .when(results.is_empty(), |list| {
                    list.child(div().px_3().py_4().text_color(colors.fg_muted).child(
                        if has_files {
                            "No matching files or commands."
                        } else {
                            "No matching commands."
                        },
                    ))
                })
                .children(results.into_iter().enumerate().map(|(index, result)| {
                    self.command_row(slot, index, selected == index, result, cx)
                }));

        if sheet {
            return column()
                .flex_1()
                .min_h_0()
                .bg(colors.surface)
                .child(header_controls.flex_shrink_0().px_3().py_2())
                .child(list)
                .when(!self.mobile_compact(), |panel| {
                    panel.child(
                        div()
                            .px_4()
                            .py_2()
                            .text_size(px(12.))
                            .text_color(colors.fg_muted)
                            .child(if commands_only {
                                "Showing commands only"
                            } else {
                                "Type > to show commands only"
                            }),
                    )
                });
        }

        let header = row()
            .w_full()
            .max_w(px(panel_width))
            .px(page_radius(cx))
            .child(header_controls.px_2());
        let panel = toolbar_panel(cx)
            .w_full()
            .max_w(px(panel_width))
            .id("command-panel")
            .debug_selector(|| "command-panel".into())
            .role(Role::Dialog)
            .aria_label("Command panel")
            .occlude()
            .child(list)
            .child(footer);
        self.toolbar_search_dialog(
            header,
            panel,
            Some(FocusScope::new(&self.search_panel.focus).trap()),
            cx,
        )
    }

    fn command_row(
        &self,
        slot: usize,
        index: usize,
        selected: bool,
        result: CommandRow,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let CommandRow {
            id,
            label,
            detail,
            icon: glyph,
            target,
        } = result;
        let file = matches!(target, Target::Document(_) | Target::Page(_));
        let beside = target.clone();
        let selector = id.clone();
        let split_selector = format!("{id}/open-beside");
        row()
            .id(id.clone())
            .role(Role::ListBoxOption)
            .aria_label(label.clone())
            .aria_selected(selected)
            .h(px(if self.touch_ui() { 52. } else { 38. }))
            .flex_shrink_0()
            .pr_2()
            .rounded(corner_radius(cx))
            .when(selected, |line| line.bg(colors.selection))
            .on_mouse_move(cx.listener(move |view, _, _, cx| {
                if view.search_panel.selected != index {
                    view.search_panel.selected = index;
                    cx.notify();
                }
            }))
            .child(
                row()
                    .id("run")
                    .debug_selector(move || selector.to_string())
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .px_2()
                    .gap_2()
                    .cursor_pointer()
                    .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                        view.run_command(
                            slot,
                            target.clone(),
                            event.modifiers().secondary(cx),
                            window,
                            cx,
                        );
                    }))
                    .child(icon(
                        glyph,
                        if selected {
                            colors.accent
                        } else {
                            colors.fg_muted
                        },
                    ))
                    .child(div().min_w_0().truncate().child(label))
                    .children(detail.map(|detail| {
                        div()
                            .ml_auto()
                            .min_w_0()
                            .max_w(gpui::relative(0.55))
                            .truncate()
                            .text_color(colors.fg_muted)
                            .text_size(px(11.))
                            .child(detail)
                    })),
            )
            .when(file && self.can_split, |line| {
                line.child(
                    row()
                        .id("open-beside")
                        .debug_selector(move || split_selector.clone())
                        .role(Role::Button)
                        .aria_label("Open beside")
                        .size(px(26.))
                        .justify_center()
                        .rounded(corner_radius(cx))
                        .cursor_pointer()
                        .hover(|style| style.bg(colors.hover))
                        .child(icon(IconName::Columns2, colors.fg_muted))
                        .tooltip(Tooltip::text("Open beside"))
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.run_command(slot, beside.clone(), true, window, cx);
                        })),
                )
            })
    }
}
