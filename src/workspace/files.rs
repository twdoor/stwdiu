use contwr::layout::column;
use contwr::layout::row;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use contwr::controls::{Button, ButtonVariant};
use contwr::icons::IconName;
use contwr::theme::{ActiveTheme, ControlSize};
use gpui::{
    Context, CursorStyle, Div, DragMoveEvent, ParentElement, ScrollHandle, Stateful, Styled, Task,
    Window, div, prelude::*, px,
};

use contwr::theme::corner_radius;

use super::{
    Form, Page, Workspace,
    context_menu::Action,
    outline_view::DragLabel,
    view::{display_name, icon_button, kind_icon},
};

#[derive(Default)]
pub(super) struct FileBrowser {
    pub(super) folder: PathBuf,
    pub(super) selected: BTreeSet<PathBuf>,
    selection_anchor: Option<PathBuf>,
    newest_first: bool,
    pub(super) return_to_files: bool,
    scroll: ScrollHandle,
    spring_open: Option<(PathBuf, Task<()>)>,
}

struct FileDrag {
    paths: Rc<BTreeSet<PathBuf>>,
    label: String,
}

impl FileDrag {
    fn moves_into(&self, destination: &Path) -> bool {
        self.paths
            .iter()
            .any(|path| path.parent() != Some(destination))
    }
}

impl Workspace {
    pub(super) fn confirm_delete_item(
        &mut self,
        slot: usize,
        path: &Path,
        folder: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let from_files = matches!(self.form, Some((_, Form::Files)));
        let form = Form::DeleteVaultItem { from_files, folder };
        self.show_form(slot, form, window, cx);
        if self.form == Some((slot, form)) {
            self.pending_document = Some(path.to_owned());
        }
    }

    pub(super) fn delete_confirmed_item(
        &mut self,
        slot: usize,
        from_files: bool,
        folder: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.pending_document.clone() else {
            return;
        };
        if !self.flush(cx) {
            return;
        }
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        if let Err(error) = vault.trash_item(&path, folder) {
            self.set_status(error, cx);
            return;
        }

        let removed = |candidate: &Path| {
            if folder {
                candidate.starts_with(&path)
            } else {
                candidate == path
            }
        };
        let removed_page = |page: &Page| match page {
            Page::Document(path)
            | Page::Wiki(path)
            | Page::Moodboard(path)
            | Page::Kanban(path)
            | Page::Export(path) => removed(path),
            Page::Home | Page::PluginView { .. } => false,
        };
        self.file_browser.selected.retain(|file| !removed(file));
        if removed(&self.file_browser.folder) {
            self.browse_folder(path.parent().unwrap_or(Path::new("")), cx);
        }
        self.remove_trashed_history(&path);
        let wiki_parent = path.parent().filter(|folder| {
            self.vault
                .as_ref()
                .is_some_and(|vault| vault.wiki_folders.contains(*folder))
        });
        let active = self.active;
        for pane_slot in 0..self.panes.len() {
            let pane = &mut self.panes[pane_slot];
            pane.history.retain(|page| !removed_page(page));
            pane.forward.retain(|page| !removed_page(page));
            pane.chapter_history = Default::default();
            pane.enter = None;
            pane.link_hover = None;
            pane.hover_close = None;
            if removed_page(&pane.page) {
                pane.close_editor();
                let page = wiki_parent.map_or(Page::Home, |folder| Page::Wiki(folder.to_owned()));
                self.set_page(pane_slot, page, window, cx);
            } else {
                pane.editors.retain(|path, _| !removed(path));
                if pane.selected_editor.as_deref().is_some_and(removed) {
                    pane.selected_editor = None;
                }
            }
        }
        self.active = active;
        self.close_form(window, cx);
        self.status = Some(format!("Moved {} to vault trash", path.display()));
        self.save_session();
        if from_files {
            self.show_form(slot, Form::Files, window, cx);
        }
    }

    pub(super) fn remove_trashed_history(&mut self, path: &Path) {
        let removed = |candidate: &Path| candidate.starts_with(path);
        if let Some(history) = self.active_vault_history_mut() {
            history.local.recent.retain(|recent| !removed(recent));
            history
                .local
                .cursors
                .retain(|document, position| !removed(document) && !removed(&position.editor));
        }
    }

    pub(super) fn file_context_actions(&self, slot: usize, path: &Path) -> Vec<Action> {
        let mut actions = self.document_context_actions(slot, path);
        if self
            .vault
            .as_ref()
            .is_some_and(|vault| !vault.is_export(path))
        {
            let move_path = path.to_owned();
            actions.insert(
                3,
                Action::new(
                    "Move to folder",
                    IconName::Folder,
                    move |view, window, cx| {
                        if !view.file_browser.selected.contains(&move_path) {
                            view.file_browser.selected = BTreeSet::from([move_path.clone()]);
                        }
                        view.file_browser.return_to_files = true;
                        view.show_form(slot, Form::MoveFiles, window, cx);
                    },
                ),
            );
        }
        actions
    }

    pub(super) fn folder_context_actions(&self, slot: usize, path: &Path) -> Vec<Action> {
        let open = path.to_owned();
        let create = open.clone();
        let file = open.clone();
        let mut actions = vec![
            Action::new(
                "Open folder",
                IconName::FolderOpen,
                move |view, window, cx| {
                    if view.mobile.is_some() {
                        return view.mobile_folder_action(open.clone(), None, window, cx);
                    }
                    view.browse_folder(&open, cx);
                },
            ),
            Action::new(
                "New file here",
                IconName::FilePlus,
                move |view, window, cx| {
                    view.new_file_here(slot, file.clone(), window, cx);
                },
            ),
            Action::new(
                "New folder here",
                IconName::FolderPlus,
                move |view, window, cx| {
                    view.browse_folder(&create, cx);
                    view.show_new_vault_folder(slot, true, window, cx);
                },
            ),
        ];
        actions.extend(self.path_context_actions(path));
        if !path.as_os_str().is_empty() {
            actions.push(Self::delete_folder_action(slot, path));
        }
        actions
    }

    fn click_browser_file(
        &mut self,
        slot: usize,
        path: &Path,
        ordered: &[PathBuf],
        event: &gpui::ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.modifiers();
        let toggle = modifiers.secondary(cx);
        if !toggle && !modifiers.shift && (event.click_count() == 2 || event.is_keyboard()) {
            self.close_form(window, cx);
            self.open_document(slot, path.to_owned(), window, cx);
            return;
        }
        let Some(clicked) = ordered.iter().position(|file| file == path) else {
            return;
        };
        let selection = &mut self.file_browser;
        if modifiers.shift {
            let anchor = selection
                .selection_anchor
                .as_ref()
                .and_then(|anchor| ordered.iter().position(|file| file == anchor))
                .unwrap_or_else(|| {
                    selection.selection_anchor = Some(path.to_owned());
                    clicked
                });
            if !toggle {
                selection.selected.clear();
            }
            selection.selected.extend(
                ordered[anchor.min(clicked)..=anchor.max(clicked)]
                    .iter()
                    .cloned(),
            );
        } else {
            selection.selection_anchor = Some(path.to_owned());
            if !toggle {
                selection.selected.clear();
            }
            if !toggle || !selection.selected.remove(path) {
                selection.selected.insert(path.to_owned());
            }
        }
        cx.notify();
    }

    pub(super) fn show_new_vault_folder(
        &mut self,
        slot: usize,
        from_browser: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.file_browser.return_to_files = from_browser;
        self.show_form(slot, Form::NewFolder, window, cx);
    }

    pub(super) fn submit_new_vault_folder(
        &mut self,
        slot: usize,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.vault.as_mut().unwrap().create_folder(name) {
            Ok(path) => {
                let reopen = self.file_browser.return_to_files;
                self.close_form(window, cx);
                self.status = Some(format!("Created {}", path.display()));
                if reopen {
                    self.browse_folder(&path, cx);
                    self.show_form(slot, Form::Files, window, cx);
                }
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    pub(super) fn move_current_document(
        &mut self,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(path) = self.panes[slot].document().map(Path::to_owned) {
            self.browse_folder(path.parent().unwrap_or(Path::new("")), cx);
            self.file_browser.selected = BTreeSet::from([path]);
            self.file_browser.return_to_files = false;
            self.show_form(slot, Form::MoveFiles, window, cx);
        }
    }

    pub(super) fn submit_move_files(
        &mut self,
        slot: usize,
        folder: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let folder = if matches!(folder.trim(), "" | ".") {
            Path::new("")
        } else {
            match crate::vault::visible_path(folder) {
                Ok(folder) => folder,
                Err(error) => {
                    self.set_status(error, cx);
                    return;
                }
            }
        };
        let selection = self.file_browser.selected.clone();
        if let Some(moves) = self.move_file_selection(&selection, folder, cx) {
            let reopen = self.file_browser.return_to_files;
            self.close_form(window, cx);
            if let Some(path) = moves.values().next() {
                self.browse_folder(path.parent().unwrap_or(Path::new("")), cx);
            }
            if reopen {
                self.show_form(slot, Form::Files, window, cx);
            }
        }
    }

    fn move_file_selection(
        &mut self,
        paths: &BTreeSet<PathBuf>,
        folder: &Path,
        cx: &mut Context<Self>,
    ) -> Option<BTreeMap<PathBuf, PathBuf>> {
        if !self.flush(cx) {
            return None;
        }
        let result = self.vault.as_mut().unwrap().move_files(paths, folder);
        match result {
            Ok(moves) => {
                self.remap_moved_files(&moves, cx);
                self.file_browser
                    .selected
                    .retain(|path| !paths.contains(path));
                self.form_error = None;
                self.status = Some(format!(
                    "Moved {} {}",
                    moves.len(),
                    if moves.len() == 1 { "file" } else { "files" }
                ));
                self.save_session();
                cx.notify();
                Some(moves)
            }
            Err(error) => {
                self.set_status(error, cx);
                None
            }
        }
    }

    fn browse_folder(&mut self, folder: &Path, cx: &mut Context<Self>) {
        if self.file_browser.folder != folder {
            self.file_browser.selection_anchor = None;
        }
        self.file_browser.folder = folder.to_owned();
        self.file_browser.scroll = ScrollHandle::new();
        self.file_browser.spring_open = None;
        cx.notify();
    }

    fn file_drop_target(
        &self,
        target: Stateful<Div>,
        slot: usize,
        destination: &Path,
        current: &Path,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let drop_path = destination.to_owned();
        let hover_path = drop_path.clone();
        let source = current.to_owned();
        let clip = (destination != current && destination.starts_with(current))
            .then(|| self.file_browser.scroll.clone());
        target
            .drag_over::<FileDrag>(|style, _, _, cx| style.bg(cx.theme().colors.active))
            .on_drop(cx.listener(move |view, drag: &FileDrag, _, cx| {
                view.file_browser.spring_open = None;
                if view.form == Some((slot, Form::Files)) && drag.moves_into(&drop_path) {
                    view.move_file_selection(&drag.paths, &drop_path, cx);
                }
            }))
            .when(destination != current, |target| {
                target.on_drag_move(cx.listener(
                    move |view, event: &DragMoveEvent<FileDrag>, window, cx| {
                        let bounds = event.bounds;
                        let clip = clip.clone();
                        let inside = move |position| {
                            bounds.contains(&position)
                                && clip
                                    .as_ref()
                                    .is_none_or(|scroll| scroll.bounds().contains(&position))
                        };
                        let pending = view
                            .file_browser
                            .spring_open
                            .as_ref()
                            .is_some_and(|(path, _)| *path == hover_path);
                        if !inside(event.event.position) {
                            if pending {
                                view.file_browser.spring_open = None;
                            }
                            return;
                        }
                        if pending {
                            return;
                        }
                        let path = hover_path.clone();
                        let source = source.clone();
                        let task = cx.spawn_in(window, async move |view, cx| {
                            cx.background_executor()
                                .timer(Duration::from_millis(650))
                                .await;
                            let _ = cx.update(|window, cx| {
                                let _ = view.update(cx, |view, cx| {
                                    view.file_browser.spring_open = None;
                                    if cx.has_active_drag()
                                        && view.form == Some((slot, Form::Files))
                                        && view.file_browser.folder == source
                                        && inside(window.mouse_position())
                                    {
                                        view.browse_folder(&path, cx);
                                    }
                                });
                            });
                        });
                        view.file_browser.spring_open = Some((hover_path.clone(), task));
                    },
                ))
            })
    }

    pub(super) fn remap_moved_files(
        &mut self,
        moves: &BTreeMap<PathBuf, PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if moves.is_empty() {
            return;
        }
        // The move was flushed before committing. A card moved out of its
        // managed directory no longer has a drawer on the original board.
        for pane in &mut self.native_kanban {
            if pane
                .drawer
                .as_ref()
                .is_some_and(|d| moves.contains_key(&d.card_path))
            {
                pane.drawer = None;
            }
        }
        let remap = |path: &mut PathBuf| {
            if let Some(destination) = moves.get(path) {
                path.clone_from(destination);
            }
        };
        let vault = self.vault.as_ref().unwrap();
        if let Some(history) = self
            .session
            .vaults
            .iter_mut()
            .find(|history| history.path == vault.root)
        {
            for path in &mut history.local.recent {
                remap(path);
            }
            for (mut path, mut cursor) in std::mem::take(&mut history.local.cursors) {
                remap(&mut path);
                remap(&mut cursor.editor);
                history.local.cursors.insert(path, cursor);
            }
        }
        for pane in &mut self.panes {
            for page in std::iter::once(&mut pane.page)
                .chain(&mut pane.history)
                .chain(&mut pane.forward)
            {
                if let Page::Document(path) = page {
                    remap(path);
                }
            }
            if let Some(path) = &mut pane.selected_editor {
                remap(path);
            }
            for (_, mut editor) in std::mem::take(&mut pane.editors) {
                remap(&mut editor.path);
                pane.editors.insert(editor.path.clone(), editor);
            }
            pane.link_hover = None;
            pane.hover_close = None;
            pane.enter = None;
            pane.chapter_history = Default::default();
        }
        let paths: BTreeSet<_> = self
            .panes
            .iter()
            .flat_map(|pane| pane.editors.keys().cloned())
            .collect();
        for path in paths {
            self.sync_renamed_editor(&path, cx);
        }
    }

    pub(super) fn cancel_file_form(
        &mut self,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.file_browser.return_to_files {
            self.show_form(slot, Form::Files, window, cx);
        } else {
            self.file_browser.selected.clear();
            self.close_form(window, cx);
        }
    }

    pub(super) fn submit_duplicate_manuscript(
        &mut self,
        slot: usize,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(book) = self.panes[slot].document().map(Path::to_owned) else {
            return;
        };
        if !self.flush(cx) {
            return;
        }
        let name = name.to_owned();
        self.mutate_vault(
            window,
            cx,
            move |vault| vault.duplicate_manuscript(&book, &name),
            move |view, draft, window, cx| view.open_document(slot, draft, window, cx),
        );
    }

    pub(super) fn update_manuscript_from_outline(
        &mut self,
        slot: usize,
        import: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(book) = self.panes[slot].document().map(Path::to_owned) else {
            return;
        };
        if !self.flush(cx) {
            return;
        }
        self.mutate_vault(
            window,
            cx,
            move |vault| {
                if import {
                    vault.import_outline_chapters(&book)
                } else {
                    vault.apply_outline_order(&book)
                }
            },
            move |view, (), window, cx| {
                if view.mobile.is_some() {
                    return;
                }
                view.sync_index_editor(slot, cx);
                view.sync_manuscript_editors(slot, window, cx);
                view.status = Some(
                    if import {
                        "Imported chapters from the outline"
                    } else {
                        "Applied outline order to this manuscript"
                    }
                    .into(),
                );
                cx.notify();
            },
        );
    }

    pub(super) fn reorder_chapter(
        &mut self,
        slot: usize,
        from: usize,
        to: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(book) = self.panes[slot].document().map(Path::to_owned) else {
            return;
        };
        if !self.can_reorder_chapters(slot) || !self.flush(cx) {
            return;
        }
        self.mutate_vault(
            window,
            cx,
            move |vault| vault.move_chapter(&book, from, to),
            move |view, (), window, cx| {
                if view.mobile.is_some() {
                    return;
                }
                view.sync_index_editor(slot, cx);
                view.sync_manuscript_editors(slot, window, cx);
                cx.notify();
            },
        );
    }

    pub(super) fn folder_choices(&self, cx: &Context<Self>) -> impl IntoElement {
        let vault = self.vault.as_ref().unwrap();
        let query = self.form_input.read(cx).text().trim();
        let root = Path::new("");
        let folders: Vec<_> = vault
            .folders
            .iter()
            .filter(|path| {
                path.as_path() == root
                    || query == "."
                    || path
                        .to_string_lossy()
                        .to_lowercase()
                        .contains(&query.to_lowercase())
            })
            .collect();
        column()
            .id("destination-folders")
            .max_h(px(180.))
            .overflow_y_scroll()
            .children(folders.into_iter().map(|path| {
                let value = if path.as_path() == root {
                    ".".to_owned()
                } else {
                    path.to_string_lossy().into_owned()
                };
                let label = if path.as_path() == root {
                    "Vault root".to_owned()
                } else {
                    value.clone()
                };
                self.pick_row(
                    format!("destination/{value}"),
                    label,
                    IconName::Folder,
                    None,
                    cx,
                )
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.form_input
                        .update(cx, |input, cx| input.set_text(value.clone(), window, cx));
                    view.submit_form(window, cx);
                }))
            }))
    }

    pub(super) fn file_browser(&self, slot: usize, cx: &Context<Self>) -> Div {
        let vault = self.vault.as_ref().unwrap();
        let colors = &cx.theme().colors;
        let folder = self
            .file_browser
            .folder
            .ancestors()
            .find(|path| vault.folders.contains(*path))
            .unwrap_or(Path::new(""));
        let parent = folder.parent().map(Path::to_owned);
        let destination = folder.to_owned();
        let mut directories: Vec<_> = vault
            .folders
            .iter()
            .filter(|path| path.parent() == Some(folder))
            .collect();
        directories.sort_by_cached_key(|path| display_name(path).to_lowercase());
        let mut files: Vec<_> = vault
            .entries
            .iter()
            .filter(|(path, _)| {
                path.parent() == Some(folder) && !vault.exported_copies.contains(*path)
            })
            .collect();
        files.sort_by_cached_key(|(path, entry)| {
            let modified = self
                .file_browser
                .newest_first
                .then(|| {
                    std::fs::metadata(vault.root.join(path))
                        .and_then(|info| info.modified())
                        .ok()
                })
                .flatten();
            (
                std::cmp::Reverse(modified),
                entry.title.to_lowercase(),
                *path,
            )
        });
        let is_empty = directories.is_empty() && files.is_empty();
        let ordered = Rc::new(
            files
                .iter()
                .filter(|(path, _)| !vault.is_export(path))
                .map(|(path, _)| (*path).clone())
                .collect::<Vec<_>>(),
        );
        let selection = Rc::new(self.file_browser.selected.clone());
        let current = folder.to_owned();
        column()
            .min_h_0()
            .gap_3()
            .child(
                row()
                    .flex_shrink_0()
                    .gap_2()
                    .when(
                        parent
                            .as_ref()
                            .is_some_and(|parent| !parent.as_os_str().is_empty()),
                        |bar| {
                            let root = Path::new("");
                            bar.child(self.file_drop_target(
                                div().id("files-root").rounded(corner_radius(cx)).child(
                                    icon_button(
                                        "files-home",
                                        "Vault root",
                                        IconName::FolderOpen,
                                        cx,
                                        move |view, _, cx| view.browse_folder(root, cx),
                                    ),
                                ),
                                slot,
                                root,
                                folder,
                                cx,
                            ))
                        },
                    )
                    .child(
                        self.file_drop_target(
                            div()
                                .id("files-current-folder")
                                .flex_1()
                                .min_w_0()
                                .rounded(corner_radius(cx))
                                .p_1()
                                .truncate()
                                .child(if folder.as_os_str().is_empty() {
                                    "Vault root".to_owned()
                                } else {
                                    folder.to_string_lossy().into_owned()
                                }),
                            slot,
                            folder,
                            folder,
                            cx,
                        ),
                    )
                    .child(
                        Button::new(
                            "file-sort",
                            if self.file_browser.newest_first {
                                "Sort by name"
                            } else {
                                "Sort by date modified"
                            },
                        )
                        .size(ControlSize::Sm)
                        .variant(ButtonVariant::Subtle)
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.file_browser.newest_first = !view.file_browser.newest_first;
                            cx.notify();
                        })),
                    ),
            )
            .child(
                column()
                    .min_h_0()
                    .when_some(parent, |list, parent| {
                        let destination = parent.clone();
                        let target = self
                            .pick_row(
                                "files-parent".to_owned(),
                                "..".to_owned(),
                                IconName::Folder,
                                Some("Parent folder".to_owned()),
                                cx,
                            )
                            .debug_selector(|| "files-parent".into())
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.browse_folder(&destination, cx);
                            }));
                        list.child(self.file_drop_target(target, slot, &parent, folder, cx))
                    })
                    .child(
                        self.file_drop_target(
                            column()
                                .id("vault-files-list")
                                .debug_selector(|| "vault-files-list".into())
                                .min_h(px(34.))
                                .when(is_empty, |list| list.min_h(px(72.)))
                                .overflow_y_scroll()
                                .track_scroll(&self.file_browser.scroll)
                                .on_mouse_down(
                                    gpui::MouseButton::Right,
                                    cx.listener(move |view, event, window, cx| {
                                        let actions = view.folder_context_actions(slot, &current);
                                        view.show_context_actions(event, window, actions, cx);
                                    }),
                                )
                                .on_scroll(
                                    cx.listener(|view, _, _, _| {
                                        view.file_browser.spring_open = None
                                    }),
                                )
                                .when(is_empty, |list| {
                                    list.child(
                                        div()
                                            .py_2()
                                            .text_color(colors.fg_muted)
                                            .child("This folder is empty."),
                                    )
                                })
                                .children(directories.into_iter().map(|path| {
                                    let path = path.clone();
                                    let selector =
                                        format!("folder/{}", crate::vault::portable_path(&path));
                                    let destination = path.clone();
                                    let context_path = path.clone();
                                    let target = self
                                        .pick_row(
                                            selector.clone(),
                                            display_name(&path),
                                            IconName::Folder,
                                            None,
                                            cx,
                                        )
                                        .debug_selector(move || selector.clone())
                                        .on_mouse_down(
                                            gpui::MouseButton::Right,
                                            cx.listener(move |view, event, window, cx| {
                                                let actions = view
                                                    .folder_context_actions(slot, &context_path);
                                                view.show_context_actions(
                                                    event, window, actions, cx,
                                                );
                                            }),
                                        )
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            view.browse_folder(&destination, cx);
                                        }));
                                    self.file_drop_target(target, slot, &path, folder, cx)
                                }))
                                .children(files.into_iter().map(|(path, entry)| {
                                    let open = path.clone();
                                    let context_path = path.clone();
                                    let selected = self.file_browser.selected.contains(path);
                                    let can_move = !vault.is_export(path);
                                    let browse_selector =
                                        format!("browse/{}", crate::vault::portable_path(path));
                                    let workspace = cx.weak_entity();
                                    let order = ordered.clone();
                                    self.pick_row(
                                        browse_selector.clone(),
                                        entry.title.clone(),
                                        kind_icon(entry.kind),
                                        Some(
                                            path.file_name()
                                                .unwrap_or_default()
                                                .to_string_lossy()
                                                .into_owned(),
                                        ),
                                        cx,
                                    )
                                    .debug_selector(move || browse_selector.clone())
                                    .role(gpui::Role::Button)
                                    .aria_selected(selected)
                                    .tab_index(0)
                                    .rounded(corner_radius(cx))
                                    .when(selected, |item| item.bg(colors.active))
                                    .focus_visible(|style| style.bg(colors.hover))
                                    .on_mouse_down(
                                        gpui::MouseButton::Right,
                                        cx.listener(move |view, event, window, cx| {
                                            let actions =
                                                view.file_context_actions(slot, &context_path);
                                            view.show_context_actions(event, window, actions, cx);
                                        }),
                                    )
                                    .when(can_move, |item| {
                                        let paths = if selected {
                                            selection.clone()
                                        } else {
                                            Rc::new(BTreeSet::from([path.clone()]))
                                        };
                                        let label = if paths.len() > 1 {
                                            format!("{} files", paths.len())
                                        } else {
                                            entry.title.clone()
                                        };
                                        item.cursor(CursorStyle::OpenHand).on_drag(
                                            FileDrag { paths, label },
                                            move |drag, _, _, cx| {
                                                let _ = workspace.update(cx, |view, _| {
                                                    view.file_browser.spring_open = None;
                                                });
                                                cx.new(|_| DragLabel(drag.label.clone()))
                                            },
                                        )
                                    })
                                    .on_click(cx.listener(
                                        move |view, event: &gpui::ClickEvent, window, cx| {
                                            view.click_browser_file(
                                                slot, &open, &order, event, window, cx,
                                            );
                                        },
                                    ))
                                })),
                            slot,
                            folder,
                            folder,
                            cx,
                        ),
                    ),
            )
            .child(
                row()
                    .flex_shrink_0()
                    .gap_2()
                    .justify_end()
                    .child(
                        Button::new("new-vault-folder", "New folder")
                            .size(ControlSize::Sm)
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.show_new_vault_folder(slot, true, window, cx)
                            })),
                    )
                    .child(
                        div().debug_selector(|| "new-file-here".into()).child(
                            Button::new("new-file", "New file")
                                .icon(IconName::FilePlus)
                                .variant(ButtonVariant::Primary)
                                .size(ControlSize::Sm)
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.new_file_here(slot, destination.clone(), window, cx)
                                })),
                        ),
                    ),
            )
    }
}
