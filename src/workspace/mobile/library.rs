use std::path::Path;

use ely_core::{
    buttons::Button,
    primitives::IconName,
    theme::{ActiveTheme, ControlSize},
};
use gpui::{ClickEvent, Context, Div, Role, div, prelude::*, px};

use super::{Form, HomeStart, Workspace};
use crate::{
    mobile_storage::LinkedFolder,
    workspace::{
        context_menu::Action,
        cover::{BOOK_HEIGHT, BOOK_WIDTH, Book},
        library::LibraryMenu,
        view::{column, icon, icon_button, row},
    },
};

impl Workspace {
    pub(super) fn library_page(&self, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let phone = self.phone();
        let resume = self.last_mobile_vault();
        let header = row()
            .px_5()
            .h(px(68.))
            .flex_shrink_0()
            .gap_3()
            .child(icon(IconName::Library, colors.accent))
            .child(div().flex_1().text_size(px(22.)).child("Library"))
            .child(
                icon_button(
                    "settings",
                    "Settings",
                    IconName::Settings,
                    cx,
                    |view, window, cx| view.show_form(0, Form::Settings, window, cx),
                )
                .size(ControlSize::Lg),
            )
            .child(Self::mobile_search_button(cx));
        let actions = row()
            .flex_wrap()
            .gap_2()
            .mb_2()
            .child(
                Button::new("open-folder", "Open folder")
                    .icon(IconName::FolderOpen)
                    .size(ControlSize::Lg)
                    .on_click(cx.listener(|view, _, window, cx| view.pick_mobile(window, cx))),
            )
            .children(resume.map(|id| {
                Button::new("continue", "Continue writing")
                    .primary()
                    .icon(IconName::ArrowRight)
                    .size(ControlSize::Lg)
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.load_mobile_home(id, HomeStart::Resume, window, cx)
                    }))
            }));
        let shelves = self
            .session
            .shelves
            .iter()
            .enumerate()
            .map(|(index, shelf)| {
                let folders = phone.library.folders.iter().enumerate();
                let books = shelf
                    .vaults
                    .iter()
                    .filter_map(|path| {
                        folders
                            .clone()
                            .find(|(_, folder)| folder.root(&phone.files) == *path)
                    })
                    .chain(folders.clone().filter(|(_, folder)| {
                        // A failed first open can leave a saved grant without a history.
                        index == 0
                            && !self
                                .session
                                .vaults
                                .iter()
                                .any(|history| history.path == folder.root(&phone.files))
                    }));
                column()
                    .gap_2()
                    .flex_none()
                    .child(
                        row()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(17.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(shelf.name.clone()),
                            )
                            .when(index != 0, |row| row.child(self.shelf_menu(index, cx))),
                    )
                    .child(row().flex_wrap().gap_4().children(books.map(|(i, folder)| {
                        self.mobile_vault_book(i, folder, resume == Some(folder.id), cx)
                    })))
            });
        let drafts = phone.items.iter().enumerate().map(|(index, item)| {
            let path = Path::new("Texts").join(&item.name);
            row()
                .id(("private", index))
                .role(Role::Button)
                .h(px(56.))
                .flex_shrink_0()
                .rounded_lg()
                .bg(colors.surface)
                .px_3()
                .gap_3()
                .child(icon(IconName::FileText, colors.accent))
                .child(div().flex_1().truncate().child(item.name.clone()))
                .child(icon(IconName::ChevronRight, colors.fg_muted))
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.open_mobile(0, path.clone(), None, window, cx)
                }))
        });
        let content =
            column()
                .id("mobile-library")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_4()
                .gap_2()
                .bg(colors.sunken)
                .child(actions)
                .child(
                    Button::new("new-shelf", "New shelf")
                        .icon(IconName::Plus)
                        .on_click(cx.listener(|view, _, window, cx| view.create_shelf(window, cx))),
                )
                .when(phone.library.folders.is_empty(), |list| {
                    list.child(div().p_4().rounded_lg().bg(colors.surface).child(
                        "Open a Markdown folder or create one in the Android folder picker.",
                    ))
                })
                .children(shelves)
                .child(
                    row()
                        .mt_5()
                        .mb_1()
                        .justify_between()
                        .child(div().text_color(colors.fg_muted).child("On this device"))
                        .child(
                            Button::new("open-local-vault", "Open vault")
                                .icon(IconName::FolderOpen)
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.load_mobile_home(0, HomeStart::Overview, window, cx)
                                })),
                        ),
                )
                .children(drafts);
        column().flex_1().min_h_0().child(header).child(content)
    }

    pub(in crate::workspace) fn confirm_mobile_forget(&mut self, root: &Path) {
        let phone = self.phone_mut();
        phone.forgetting = phone
            .library
            .folders
            .iter()
            .find(|f| f.root(&phone.files) == root)
            .map(|f| f.id);
    }

    fn mobile_vault_book(
        &self,
        index: usize,
        folder: &LinkedFolder,
        current: bool,
        cx: &Context<Self>,
    ) -> Div {
        let id = folder.id;
        let path = folder.root(&self.phone().files);
        let history = self.session.vaults.iter().find(|h| h.path == path);
        let cover = Book::new(
            Path::new(&folder.name),
            history.and_then(|h| h.cover_color()),
            history.and_then(|h| h.cover_image()),
            current,
            cx,
        );
        column()
            .w(px(BOOK_WIDTH))
            .gap_1()
            .flex_shrink_0()
            .child(
                div()
                    .id(("vault", index))
                    .role(Role::Button)
                    .aria_label(folder.name.clone())
                    .h(px(BOOK_HEIGHT))
                    .w_full()
                    .child(cover.face(0., cx))
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.load_mobile_home(id, HomeStart::Overview, window, cx)
                    })),
            )
            .child(
                row()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(13.))
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(folder.name.clone()),
                    )
                    .child(
                        crate::workspace::tooltip::IconButton::new(
                            ("vault-options", index),
                            IconName::Ellipsis,
                        )
                        .tooltip("Vault options")
                        .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                            if view.session.vaults.iter().any(|h| h.path == path) {
                                view.show_library_menu(
                                    LibraryMenu::Book(path.clone()),
                                    event.position(),
                                    window,
                                    cx,
                                );
                            } else {
                                view.confirm_mobile_forget(&path);
                                cx.notify();
                            }
                        }))
                        .size(ControlSize::Lg),
                    ),
            )
    }

    pub(super) fn mobile_home(&self, id: u64, cx: &Context<Self>) -> Div {
        let vault = self.vault.as_ref().unwrap();
        let colors = &cx.theme().colors;
        let catalog = self.catalog(vault, true);
        column()
            .flex_1()
            .min_h_0()
            .child(
                row()
                    .h(px(50.))
                    .px_2()
                    .flex_shrink_0()
                    .gap_1()
                    .child(
                        icon_button(
                            "library",
                            "Library",
                            IconName::Library,
                            cx,
                            Self::show_mobile_library,
                        )
                        .size(ControlSize::Lg),
                    )
                    .child(div().pl_1().flex_1().child("Overview"))
                    .child(
                        icon_button(
                            "refresh",
                            "Refresh vault from disk",
                            IconName::RotateCw,
                            cx,
                            move |view, window, cx| {
                                view.load_mobile_home(id, HomeStart::Refresh(None), window, cx)
                            },
                        )
                        .size(ControlSize::Lg),
                    )
                    .child(Self::mobile_search_button(cx)),
            )
            .child(
                column()
                    .flex_1()
                    .min_h_0()
                    .bg(colors.sunken)
                    .child(self.vault_home(
                        0,
                        vault,
                        &catalog,
                        self.phone().viewport.width.into(),
                        cx,
                    )),
            )
    }

    pub(super) fn folder_page(&self, id: u64, directory: &Path, cx: &Context<Self>) -> Div {
        let phone = self.phone();
        let colors = &cx.theme().colors;
        let name = self.mobile_vault_name().unwrap_or_default();
        let path = directory.to_owned();
        let wiki = crate::vault::wiki_root(directory).is_some();
        let subtitle = if directory.as_os_str().is_empty() {
            "Vault root".to_owned()
        } else {
            directory.display().to_string()
        };
        column()
            .flex_1()
            .min_h_0()
            .child(
                self.mobile_header(name, subtitle, cx)
                    .child(Self::mobile_search_button(cx))
                    .when(!directory.as_os_str().is_empty(), |header| {
                        header.child(
                            icon_button(
                                "library",
                                "Library",
                                IconName::Library,
                                cx,
                                Self::show_mobile_library,
                            )
                            .size(ControlSize::Lg),
                        )
                    })
                    .child(
                        icon_button(
                            "refresh",
                            "Refresh",
                            IconName::RefreshCw,
                            cx,
                            move |view, window, cx| {
                                view.browse_mobile(id, path.clone(), window, cx);
                            },
                        )
                        .size(ControlSize::Lg),
                    ),
            )
            .child(
                column()
                    .id("mobile-folder")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_4()
                    .bg(colors.sunken)
                    .gap_1()
                    .when(wiki, |page| {
                        page.child(
                            self.category_fields(0, directory, self.vault.as_ref().unwrap(), cx)
                                .mb_3(),
                        )
                    })
                    .child(
                        row()
                            .gap_2()
                            .flex_wrap()
                            .child(
                                Button::new(
                                    "new-folder",
                                    if wiki { "New category" } else { "New folder" },
                                )
                                .icon(IconName::FolderPlus)
                                .on_click(cx.listener(
                                    move |view, _, window, cx| {
                                        if wiki {
                                            view.show_form(0, Form::NewCategory, window, cx);
                                        } else {
                                            view.show_new_vault_folder(0, true, window, cx);
                                        }
                                    },
                                )),
                            )
                            .when(!self.file_browser.selected.is_empty(), |bar| {
                                bar.child(
                                    Button::new(
                                        "move-selection",
                                        format!("Move {} files", self.file_browser.selected.len()),
                                    )
                                    .on_click(cx.listener(
                                        |view, _, window, cx| {
                                            view.show_form(0, Form::MoveFiles, window, cx)
                                        },
                                    )),
                                )
                                .child(
                                    Button::new("clear-selection", "Clear").on_click(cx.listener(
                                        |view, _, _, cx| {
                                            view.file_browser.selected.clear();
                                            cx.notify();
                                        },
                                    )),
                                )
                            }),
                    )
                    .child(
                        row()
                            .justify_between()
                            .mb_3()
                            .child(div().text_color(colors.fg_muted).child(if wiki {
                                "Wiki entries"
                            } else {
                                "Files"
                            }))
                            .child(
                                Button::new("new", if wiki { "New entry" } else { "New text" })
                                    .icon(IconName::FilePlus)
                                    .primary()
                                    .size(ControlSize::Lg)
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        let kind = if wiki {
                                            crate::vault::Kind::Wiki
                                        } else {
                                            crate::vault::Kind::Text
                                        };
                                        view.show_form(0, Form::new_document(kind), window, cx);
                                    })),
                            ),
                    )
                    .when(phone.items.is_empty(), |list| {
                        list.child(
                            div()
                                .py_4()
                                .text_color(colors.fg_muted)
                                .child("No Markdown files here yet."),
                        )
                    })
                    .children(phone.items.iter().enumerate().map(|(index, item)| {
                        let path = directory.join(&item.name);
                        let folder = item.folder;
                        let target = path.clone();
                        let selected = self.file_browser.selected.contains(&path);
                        row()
                            .id(("item", index))
                            .role(Role::Button)
                            .h(px(54.))
                            .flex_shrink_0()
                            .rounded_lg()
                            .bg(colors.surface)
                            .px_3()
                            .gap_3()
                            .child(icon(
                                if folder {
                                    if crate::vault::wiki_root(&path).as_ref() == Some(&path) {
                                        IconName::Globe
                                    } else {
                                        IconName::Folder
                                    }
                                } else {
                                    if wiki {
                                        IconName::Globe
                                    } else {
                                        IconName::FileText
                                    }
                                },
                                colors.accent,
                            ))
                            .when(selected, |line| line.bg(colors.active))
                            .child(div().flex_1().truncate().child(item.name.clone()))
                            .child(
                                crate::workspace::tooltip::IconButton::new(
                                    ("file-actions", index),
                                    IconName::Ellipsis,
                                )
                                .size(ControlSize::Lg)
                                .tooltip("File actions")
                                .on_click(cx.listener(
                                    move |view, event: &ClickEvent, window, cx| {
                                        cx.stop_propagation();
                                        let actions = if folder && wiki {
                                            Self::wiki_context_actions(0, &target)
                                        } else if folder {
                                            view.folder_context_actions(0, &target)
                                        } else {
                                            let mut actions = view.file_context_actions(0, &target);
                                            let file = target.clone();
                                            actions.insert(
                                                0,
                                                Action::new(
                                                    if selected { "Deselect" } else { "Select" },
                                                    IconName::Check,
                                                    move |view, _, cx| {
                                                        if !view.file_browser.selected.remove(&file)
                                                        {
                                                            view.file_browser
                                                                .selected
                                                                .insert(file.clone());
                                                        }
                                                        cx.notify();
                                                    },
                                                ),
                                            );
                                            actions
                                        };
                                        view.open_actions_at(event.position(), window, actions, cx);
                                    },
                                )),
                            )
                            .on_click(cx.listener(move |view, _, window, cx| {
                                if !folder && !view.file_browser.selected.is_empty() {
                                    if !view.file_browser.selected.remove(&path) {
                                        view.file_browser.selected.insert(path.clone());
                                    }
                                    cx.notify();
                                } else if folder {
                                    view.browse_mobile(id, path.clone(), window, cx);
                                } else {
                                    view.open_mobile(id, path.clone(), None, window, cx);
                                }
                            }))
                    })),
            )
    }
}
