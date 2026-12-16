use ely_core::{primitives::IconName, theme::ActiveTheme};
use gpui::{
    AnyElement, App, Div, MouseDownEvent, Pixels, Point, Stateful, Window, div, prelude::*, px,
};

use crate::{actions::Action as Command, config::corner_radius};

use super::{
    edge_surface::Cutout,
    view::{column, icon, row},
};

pub(super) fn item(id: &'static str, label: String, glyph: IconName, cx: &App) -> Stateful<Div> {
    styled_item(id, label, glyph, false, cx)
}

fn styled_item(
    id: &'static str,
    label: String,
    glyph: IconName,
    danger: bool,
    cx: &App,
) -> Stateful<Div> {
    let colors = &cx.theme().colors;
    let selector = format!("context-menu/{id}/{label}");
    row()
        .id(gpui::SharedString::from(format!("{id}/{label}")))
        .debug_selector(move || selector.clone())
        .role(gpui::Role::Button)
        .tab_index(0)
        .px_2()
        .min_h(px(29.))
        .gap_2()
        .rounded(corner_radius(cx))
        .cursor_pointer()
        .hover(|style| style.bg(colors.hover))
        .focus_visible(|style| style.bg(colors.active))
        .when(danger, |row| row.text_color(colors.danger))
        .child(icon(
            glyph,
            if danger {
                colors.danger
            } else {
                colors.fg_muted
            },
        ))
        .child(div().truncate().child(label))
}

use std::{
    path::{Path, PathBuf},
    rc::Rc,
};

use gpui::{ClipboardItem, Context};

use super::{Form, Page, Workspace, library::LibraryMenu};
use crate::vault::Kind;

pub(super) struct OpenMenu {
    pub position: Point<Pixels>,
    pub content: Content,
}

pub(super) enum Content {
    Library(LibraryMenu),
    Actions(Vec<Action>),
    Writing { slot: usize, selected: usize },
}

type RunAction = dyn Fn(&mut Workspace, &mut Window, &mut Context<Workspace>);

pub(super) struct Action {
    label: &'static str,
    glyph: IconName,
    run: Rc<RunAction>,
    danger: bool,
}

impl Action {
    pub fn new(
        label: &'static str,
        glyph: IconName,
        run: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    ) -> Self {
        Self {
            label,
            glyph,
            run: Rc::new(run),
            danger: false,
        }
    }

    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

impl Workspace {
    pub(super) fn show_context_actions(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        actions: Vec<Action>,
        cx: &mut Context<Self>,
    ) {
        self.open_actions_at(event.position, window, actions, cx);
        window.prevent_default();
        cx.stop_propagation();
    }

    pub(super) fn open_actions_at(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        actions: Vec<Action>,
        cx: &mut Context<Self>,
    ) {
        if actions.is_empty() {
            return;
        }
        window.focus(&self.focus, cx);
        self.context_menu = Some(OpenMenu {
            position,
            content: Content::Actions(actions),
        });
        cx.notify();
    }

    pub(super) fn context_menu_view(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.context_menu.as_ref()?;
        let body = match &menu.content {
            Content::Library(menu) => self.library_menu_body(menu, cx)?,
            Content::Writing { slot, selected } => self.writing_menu(*slot, *selected, cx),
            Content::Actions(actions) => column().children(actions.iter().map(|action| {
                let run = action.run.clone();
                styled_item(
                    "action",
                    action.label.into(),
                    action.glyph,
                    action.danger,
                    cx,
                )
                .when(self.touch_ui(), |item| item.min_h(px(46.)))
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.context_menu = None;
                    run(view, window, cx);
                    cx.notify();
                }))
            })),
        };
        Some(Cutout::popup(
            window,
            "context-menu-cutout",
            menu.position,
            column()
                .id("context-menu")
                .debug_selector(|| "context-menu-panel".into())
                .w(px(224.))
                .p_2()
                .occlude()
                .when_some(self.mobile.as_ref(), |panel, phone| {
                    panel
                        .max_h(phone.viewport.height - px(16.))
                        .overflow_y_scroll()
                })
                .child(body.flex_shrink_0()),
            cx.listener(|view, _, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                view.dismiss_context_menu(window, cx);
            }),
        ))
    }

    pub(super) fn dismiss_context_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(menu) = self.context_menu.take() else {
            return false;
        };
        if let Content::Writing { slot, .. } = menu.content {
            self.focus_pane(slot, window, cx);
        }
        cx.notify();
        true
    }

    pub(super) fn open_writing_menu(
        &mut self,
        slot: usize,
        path: &Path,
        offset: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.form.is_some() {
            return;
        }
        let Some(editor) = self.panes[slot].editors.get(path) else {
            return;
        };
        editor.visual.reset_navigation();
        editor.input.update(cx, |field, cx| {
            let at = field.text().floor_char_boundary(offset);
            let selection = field.selection();
            if selection.is_empty() || !(selection.start..=selection.end).contains(&at) {
                field.select(at..at, cx);
            }
        });
        self.active = slot;
        self.panes[slot].selected_editor = Some(path.to_owned());
        self.clear_hover(slot);
        window.focus(&self.focus, cx);
        // Keep the selected line visible above or below the menu.
        let row_height = px((self.appearance.typography.line_height * 0.75).max(18.));
        let menu_height = px(29. * Command::FORMATTING.len() as f32 + 16.);
        let mut position = event.position;
        if position.y + row_height + menu_height > window.viewport_size().height
            && position.y > menu_height + row_height
        {
            position.y -= row_height + menu_height;
        } else {
            position.y += row_height;
        }
        self.context_menu = Some(OpenMenu {
            position,
            content: Content::Writing { slot, selected: 0 },
        });
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn writing_menu_key(
        &mut self,
        key: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let has_keyboard = self.platform().hardware_keyboard;
        let Some(Content::Writing { slot, selected }) =
            self.context_menu.as_mut().map(|m| &mut m.content)
        else {
            return false;
        };
        let count = Command::FORMATTING.len();
        // Run a bound shortcut against the same selection as a menu click.
        if has_keyboard
            && crate::config::keybinds::shortcut(key)
                .ok()
                .is_some_and(|s| self.keybinds.get(&s).is_some())
        {
            self.dismiss_context_menu(window, cx);
            return false;
        }
        if key.modifiers.modified() {
            return false;
        }
        match key.key.as_str() {
            "down" => *selected = (*selected + 1) % count,
            "up" => *selected = (*selected + count - 1) % count,
            "enter" | "space" => {
                let slot = *slot;
                let action = Command::FORMATTING[*selected].clone();
                self.context_menu = None;
                self.run_action(slot, action, window, cx);
            }
            "escape" => return false,
            _ => return true,
        }
        cx.notify();
        true
    }

    fn writing_menu(&self, slot: usize, selected: usize, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        column().debug_selector(|| "writing-menu".into()).children(
            Command::FORMATTING
                .iter()
                .enumerate()
                .map(|(index, command)| {
                    let label = self.action_label(command);
                    let key = self.action_shortcut(command);
                    styled_item("format", label, command.icon(), false, cx)
                        .when(index == selected, |item| item.bg(colors.active))
                        .when_some(key, |item, key| {
                            item.child(
                                div()
                                    .ml_auto()
                                    .text_color(colors.fg_muted)
                                    .text_size(px(11.))
                                    .child(key.to_owned()),
                            )
                        })
                        .on_mouse_move(cx.listener(move |view, _, _, cx| {
                            if let Some(Content::Writing { selected, .. }) =
                                view.context_menu.as_mut().map(|m| &mut m.content)
                                && *selected != index
                            {
                                *selected = index;
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.context_menu = None;
                            view.run_action(slot, command.clone(), window, cx);
                        }))
                }),
        )
    }

    pub(super) fn document_context_actions(&self, slot: usize, path: &Path) -> Vec<Action> {
        let open = path.to_owned();
        let beside = open.clone();
        let rename = open.clone();
        let mut actions = vec![Action::new(
            "Open",
            IconName::FileText,
            move |view, window, cx| {
                view.open_context_document(slot, &open, false, window, cx);
            },
        )];
        if self.can_split {
            actions.push(Action::new(
                "Open beside",
                IconName::Columns2,
                move |view, window, cx| {
                    view.open_context_document(slot, &beside, true, window, cx);
                },
            ));
        }
        actions.push(Action::new(
            "Rename title",
            IconName::PenLine,
            move |view, window, cx| {
                let Some(title) = view
                    .vault
                    .as_ref()
                    .and_then(|vault| vault.entries.get(&rename))
                    .map(|entry| entry.title.clone())
                else {
                    return;
                };
                if view.mobile.is_some() {
                    return view.show_document_rename(0, rename.clone(), &title, window, cx);
                }
                view.open_context_document(slot, &rename, false, window, cx);
                let slot = view.active;
                if view.panes[slot].document() == Some(rename.as_path()) {
                    view.show_document_rename(slot, rename.clone(), &title, window, cx);
                }
            },
        ));
        actions.extend(self.path_context_actions(path));
        let delete = path.to_owned();
        actions.push(
            Action::new("Delete file", IconName::Trash2, move |view, window, cx| {
                view.confirm_delete_item(slot, &delete, false, window, cx);
            })
            .danger(),
        );
        actions
    }

    fn open_context_document(
        &mut self,
        slot: usize,
        path: &Path,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.form == Some((slot, Form::Files)) {
            self.close_form(window, cx);
        }
        self.open_link(slot, path.to_owned(), beside, window, cx);
    }

    pub(super) fn wiki_context_actions(slot: usize, folder: &Path) -> Vec<Action> {
        [
            ("Open category", IconName::FolderOpen, None),
            (
                "New entry here",
                IconName::FilePlus,
                Some(Form::new_document(Kind::Wiki)),
            ),
            (
                "New category here",
                IconName::FolderPlus,
                Some(Form::NewCategory),
            ),
            (
                "Edit description",
                IconName::PenLine,
                Some(Form::CategoryDescription),
            ),
        ]
        .into_iter()
        .map(|(label, glyph, form)| {
            let folder = folder.to_owned();
            Action::new(label, glyph, move |view, window, cx| {
                if view.mobile.is_some() {
                    return view.mobile_folder_action(folder.clone(), form, window, cx);
                }
                let target = Page::Wiki(folder.clone());
                view.navigate(slot, target.clone(), window, cx);
                if let Some(form) = form
                    && view.panes[slot].page == target
                {
                    view.show_form(slot, form, window, cx);
                }
            })
        })
        .chain(std::iter::once(Self::delete_folder_action(slot, folder)))
        .collect()
    }

    pub(super) fn delete_folder_action(slot: usize, path: &Path) -> Action {
        let path = path.to_owned();
        Action::new(
            "Delete folder",
            IconName::Trash2,
            move |view, window, cx| {
                view.confirm_delete_item(slot, &path, true, window, cx);
            },
        )
        .danger()
    }

    pub(super) fn path_context_actions(&self, path: &Path) -> impl Iterator<Item = Action> + use<> {
        let relative = if path.as_os_str().is_empty() {
            ".".to_owned()
        } else {
            path.to_string_lossy().into_owned()
        };
        let absolute: Option<PathBuf> = self.vault.as_ref().map(|vault| vault.root.join(path));
        let folder = self.mobile.as_ref().map(|_| {
            if self
                .vault
                .as_ref()
                .is_some_and(|vault| vault.folders.contains(path))
            {
                path.to_owned()
            } else {
                path.parent().unwrap_or(Path::new("")).to_owned()
            }
        });
        [
            Action::new("Copy vault path", IconName::Copy, move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(relative.clone()));
            }),
            Action::new(
                if folder.is_some() {
                    "Show in Files"
                } else {
                    "Show in file manager"
                },
                IconName::FolderOpen,
                move |view, window, cx| {
                    if let Some(folder) = &folder {
                        view.mobile_folder_action(folder.clone(), None, window, cx);
                    } else if let Some(path) = &absolute {
                        cx.reveal_path(path);
                    }
                },
            ),
        ]
        .into_iter()
    }
}
