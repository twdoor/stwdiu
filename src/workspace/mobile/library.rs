use stwdiu_ui::layout::column;
use stwdiu_ui::layout::icon;
use stwdiu_ui::layout::row;
use std::path::Path;

use stwdiu_ui::controls::Button;
use stwdiu_ui::icons::IconName;
use stwdiu_ui::theme::{ActiveTheme, ControlSize};
use gpui::{ClickEvent, Context, Div, Role, div, prelude::*, px};

use super::{
    Form, HomeStart, Workspace,
    view::{MOBILE_INSET, mobile_sheet},
};
use crate::{
    mobile_storage::LinkedFolder,
    workspace::{
        context_menu::Action,
        cover::{BOOK_HEIGHT, BOOK_WIDTH, Book},
        view::icon_button,
    },
};

impl Workspace {
    pub(super) fn library_page(&self, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let phone = self.phone();
        let resume = self.last_mobile_vault();
        let header = row()
            .px(px(MOBILE_INSET + 4.))
            .h(px(54.))
            .flex_shrink_0()
            .gap_3()
            .child(icon(IconName::Library, colors.accent))
            .child(
                div()
                    .flex_1()
                    .text_size(px(20.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Library"),
            )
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
            .mb_3()
            .child(
                Button::new("open-folder", "Open folder")
                    .icon(IconName::FolderOpen)
                    .size(ControlSize::Lg)
                    .on_click(cx.listener(|view, _, window, cx| view.pick_mobile(window, cx))),
            )
            .child(
                Button::new("new-vault", "New vault")
                    .icon(IconName::Plus)
                    .size(ControlSize::Lg)
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.show_form(0, Form::NewVault, window, cx)
                    })),
            )
            .child(
                Button::new("new-shelf", "New shelf")
                    .icon(IconName::Library)
                    .size(ControlSize::Lg)
                    .on_click(cx.listener(|view, _, window, cx| view.create_shelf(window, cx))),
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
                let books: Vec<_> = shelf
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
                    }))
                    .collect();
                column()
                    .id(("bookshelf", index))
                    .debug_selector(move || format!("bookshelf-{index}"))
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
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_end()
                            .gap_x(px(20.))
                            .gap_y(px(20.))
                            .pb_3()
                            .children(books.iter().map(|&(i, folder)| {
                                self.mobile_vault_book(i, folder, resume == Some(folder.id), cx)
                            })),
                    )
                    .child(
                        div()
                            .h(px(2.))
                            .w_full()
                            .rounded_full()
                            .bg(colors.surface),
                    )
            });
        let radius = stwdiu_ui::theme::corner_radius(cx);
        let content = column()
            .id("mobile-library")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&phone.library_scroll)
            .p_4()
            .gap_3()
            .child(actions)
            .when(phone.library.folders.is_empty(), |list| {
                list.child(
                    div()
                        .p_4()
                        .rounded(radius)
                        .bg(colors.surface)
                        .text_color(colors.fg_muted)
                        .child(
                            "Open a folder from Android storage or create an on-device vault.",
                        ),
                )
            })
            .children(shelves);
        column()
            .flex_1()
            .min_h_0()
            .child(header)
            .child(mobile_sheet(content, cx))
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
    ) -> impl IntoElement + use<> {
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
        let scroll = self.phone().library_scroll.clone();
        div()
            .id(("vault", index))
            .debug_selector(move || format!("mobile-vault-{index}"))
            .relative()
            .role(Role::Button)
            .aria_label(folder.name.clone())
            .w(px(BOOK_WIDTH))
            .h(px(BOOK_HEIGHT))
            .flex_shrink_0()
            .rounded(stwdiu_ui::theme::corner_radius(cx))
            .child(cover.face(0., cx))
            .children(self.touch_book_hold(path, scroll))
            .on_click(cx.listener(move |view, _, window, cx| {
                view.load_mobile_home(id, HomeStart::Overview, window, cx)
            }))
    }

    pub(super) fn mobile_home(&self, id: u64, cx: &Context<Self>) -> Div {
        let vault = self.vault.as_ref().unwrap();
        let catalog = self.catalog(vault, true);
        column()
            .flex_1()
            .min_h_0()
            .child(
                row()
                    .h(px(54.))
                    .px(px(MOBILE_INSET))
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
                    .child(
                        div()
                            .pl_1()
                            .flex_1()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Overview"),
                    )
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
            .child(mobile_sheet(
                self.vault_home(
                    0,
                    vault,
                    &catalog,
                    self.phone().viewport.width.into(),
                    cx,
                ),
                cx,
            ))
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
            .child(mobile_sheet(
                column()
                    .id("mobile-folder")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_4()
                    .gap_1p5()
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
                            .rounded(stwdiu_ui::theme::corner_radius(cx))
                            .bg(if selected {
                                colors.accent.opacity(0.16)
                            } else {
                                colors.surface
                            })
                            .active(|row| row.bg(colors.active))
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
                            .child(div().flex_1().truncate().child(item.name.clone()))
                            .child(
                                stwdiu_ui::controls::IconButton::new(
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
                cx,
            ))
    }
}
