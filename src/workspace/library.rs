use stwdiu_ui::theme::corner_radius;
use stwdiu_ui::controls::IconButton;
use stwdiu_ui::overlays::Tooltip;
use stwdiu_ui::layout::column;
use stwdiu_ui::layout::icon;
use stwdiu_ui::layout::row;
use stwdiu_ui::layout::small_label;
use std::path::{Path, PathBuf};

use anyhow::{Result, ensure};
use stwdiu_ui::controls::{ButtonVariant, ScrollArea};
use stwdiu_ui::icons::IconName;
use stwdiu_ui::theme::{ActiveTheme, ControlSize};
use gpui::{
    AnyElement, ClickEvent, Context, CursorStyle, Div, FontWeight, IntoElement, MouseButton,
    Render, SharedString, Window, div, prelude::*, px, rgb,
};

use super::{
    Form, Workspace, context_menu,
    cover::{BOOK_HEIGHT, BOOK_WIDTH, Book, Cover},
    home::home_title,
    view::{button, display_name},
};
use crate::config::Shelf;

const COVER_COLORS: [(&str, u32); 6] = [
    ("Rose", 0xc36a78),
    ("Amber", 0xca9455),
    ("Moss", 0x829c69),
    ("Teal", 0x589b95),
    ("Blue", 0x668ac3),
    ("Plum", 0x9676b5),
];

#[derive(Clone)]
struct VaultDrag {
    path: PathBuf,
    color: Option<u32>,
    image: Option<PathBuf>,
}

impl Render for VaultDrag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Book::new(&self.path, self.color, self.image.clone(), false, cx).face(1., cx)
    }
}

enum CoverChoice {
    Generated(Option<u32>),
    Image(gpui::Image),
}

pub(super) enum LibraryMenu {
    AddVault,
    Shelf(usize),
    Book(PathBuf),
}

impl Workspace {
    pub(super) fn library(&self, cx: &Context<Self>) -> AnyElement {
        #[cfg(target_os = "linux")]
        let update_notice = self.update_notice(cx);
        #[cfg(not(target_os = "linux"))]
        let update_notice = None::<Div>;
        ScrollArea::new("library-scroll")
            .vertical()
            .flex_1()
            .min_h_0()
            .child(
                column()
                    .w_full()
                    .max_w(px(1100.))
                    .mx_auto()
                    .px_6()
                    .pt(px(36.))
                    .pb_8()
                    .gap_6()
                    .child(
                        row()
                            .justify_between()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                home_title("Library").font_family(cx.theme().font_family.clone()),
                            )
                            .when(!self.session.vaults.is_empty(), |header| {
                                header.child(
                                    row().gap_3().child(self.add_vault_control(cx)).child(
                                        div().debug_selector(|| "continue-writing".into()).child(
                                            button(
                                                "continue",
                                                "Continue writing",
                                                IconName::ArrowRight,
                                                cx,
                                                |view, window, cx| {
                                                    view.continue_writing(window, cx)
                                                },
                                            )
                                            .variant(ButtonVariant::Primary)
                                            .size(ControlSize::Lg),
                                        ),
                                    ),
                                )
                            }),
                    )
                    .children(update_notice)
                    .children(
                        self.session
                            .shelves
                            .iter()
                            .enumerate()
                            .map(|(index, shelf)| self.bookshelf(index, shelf, cx)),
                    )
                    .child(
                        row().child(div().debug_selector(|| "new-shelf".into()).child(button(
                            "new-shelf",
                            "New shelf",
                            IconName::Plus,
                            cx,
                            |view, window, cx| view.create_shelf(window, cx),
                        ))),
                    ),
            )
            .into_any_element()
    }

    fn bookshelf(&self, index: usize, shelf: &Shelf, cx: &Context<Self>) -> impl IntoElement {
        let colors = &cx.theme().colors;
        column()
            .id(("bookshelf", index))
            .debug_selector(move || format!("bookshelf-{index}"))
            .gap_3()
            .rounded(corner_radius(cx))
            .drag_over::<VaultDrag>(|style, _, _, cx| style.bg(cx.theme().colors.hover))
            .on_drop(cx.listener(move |view, drag: &VaultDrag, _, cx| {
                view.shelve_vault(&drag.path, index, None, cx);
            }))
            .child(
                row()
                    .gap_2()
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when_else(
                        self.form == Some((0, Form::RenameShelf(index))),
                        |header| header.child(self.shelf_name_input(cx)),
                        |header| {
                            header.child(
                                div()
                                    .id(("shelf-title", index))
                                    .debug_selector(move || format!("shelf-title-{index}"))
                                    .role(gpui::Role::Button)
                                    .tab_index(0)
                                    .truncate()
                                    .cursor_text()
                                    .tooltip(Tooltip::text("Double-click to rename shelf"))
                                    .focus_visible(|style| style.text_color(colors.accent))
                                    .child(shelf.name.clone())
                                    .on_click(cx.listener(
                                        move |view, event: &ClickEvent, window, cx| {
                                            if event.click_count() == 2
                                                || matches!(event, ClickEvent::Keyboard(_))
                                            {
                                                view.show_form(
                                                    0,
                                                    Form::RenameShelf(index),
                                                    window,
                                                    cx,
                                                );
                                            }
                                        },
                                    )),
                            )
                        },
                    )
                    .when(
                        index != 0 && self.form != Some((0, Form::RenameShelf(index))),
                        |header| header.child(self.shelf_menu(index, cx)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .gap_x(px(22.))
                    .gap_y(px(24.))
                    .pb_2()
                    .border_b_2()
                    .border_color(colors.border)
                    .children(
                        shelf
                            .vaults
                            .iter()
                            .map(|path| self.vault_book(index, path, cx)),
                    )
                    .when(index == 0 && self.session.vaults.is_empty(), |shelf| {
                        shelf.child(self.add_vault_control(cx))
                    })
                    .when(
                        shelf.vaults.is_empty() && (index != 0 || !self.session.vaults.is_empty()),
                        |shelf| {
                            shelf.child(
                                row()
                                    .w_full()
                                    .h(px(BOOK_HEIGHT))
                                    .justify_center()
                                    .rounded(corner_radius(cx))
                                    .bg(colors.surface)
                                    .text_color(colors.fg_muted)
                                    .child("Drop vaults here"),
                            )
                        },
                    ),
            )
    }

    fn shelf_name_input(&self, cx: &Context<Self>) -> impl IntoElement {
        column()
            .id("shelf-name-input")
            .debug_selector(|| "shelf-name-input".into())
            .w(px(360.))
            .max_w_full()
            .gap_1()
            .child(self.form_input.clone())
            .children(self.form_error.as_ref().map(|message| {
                div()
                    .text_color(cx.theme().colors.danger)
                    .child(message.clone())
            }))
            .on_mouse_down_out(cx.listener(|view, _, window, cx| {
                if view.form.is_some_and(|(_, form)| form.shelf_inline()) {
                    view.close_form(window, cx);
                }
            }))
    }

    fn vault_book(&self, shelf: usize, path: &Path, cx: &Context<Self>) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let id = format!("vault/{}", path.display());
        let target = path.to_owned();
        let open = target.clone();
        let title = display_name(path);
        let history = self
            .session
            .vaults
            .iter()
            .find(|history| history.path == path);
        let color = history.and_then(|history| history.cover_color());
        let image = history.and_then(|history| history.cover_image());
        let menu_path = path.to_owned();
        let current =
            self.session.vaults.first().is_some_and(|history| {
                history.path == path && !history.recent_documents().is_empty()
            });
        div()
            .w(px(BOOK_WIDTH))
            .h(px(BOOK_HEIGHT))
            .rounded(corner_radius(cx))
            .child(Book::new(path, color, image.clone(), current, cx))
            .id(SharedString::from(id.clone()))
            .debug_selector(move || id.clone())
            .role(gpui::Role::Button)
            .aria_label(title)
            .tab_index(0)
            .tooltip(Tooltip::text(path.to_string_lossy().into_owned()))
            .cursor(CursorStyle::OpenHand)
            .focus_visible(|style| {
                style.shadow(vec![
                    gpui::BoxShadow::new(px(0.), px(0.), colors.focus).spread_radius(px(2.)),
                ])
            })
            .drag_over::<VaultDrag>(|style, _, _, cx| {
                let colors = &cx.theme().colors;
                style.shadow(vec![
                    gpui::BoxShadow::new(px(0.), px(0.), colors.accent).spread_radius(px(3.)),
                ])
            })
            .on_drop(cx.listener(move |view, drag: &VaultDrag, _, cx| {
                cx.stop_propagation();
                view.shelve_vault(&drag.path, shelf, Some(&target), cx);
            }))
            .on_drag(
                VaultDrag {
                    path: path.to_owned(),
                    color,
                    image,
                },
                |drag, _, _, cx| cx.new(|_| drag.clone()),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |view, event: &gpui::MouseDownEvent, window, cx| {
                    view.show_library_menu(
                        LibraryMenu::Book(menu_path.clone()),
                        event.position,
                        window,
                        cx,
                    );
                    cx.stop_propagation();
                }),
            )
            .on_click(cx.listener(move |view, _, window, cx| {
                view.open_folder(&open, window, cx);
            }))
    }

    fn add_vault_control(&self, cx: &Context<Self>) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let empty = self.session.vaults.is_empty();
        row()
            .id("add-vault-tile")
            .debug_selector(|| "add-vault-tile".into())
            .role(gpui::Role::Button)
            .aria_label("Add vault")
            .tab_index(0)
            .cursor_pointer()
            .rounded(corner_radius(cx))
            .gap_2()
            .when_else(
                empty,
                |item| {
                    item.relative()
                        .w_full()
                        .h(px(BOOK_HEIGHT))
                        .px_6()
                        .bg(colors.surface)
                        .child(
                            div()
                                .absolute()
                                .right_0()
                                .bottom_0()
                                .w(gpui::relative(0.42))
                                .h(px(148.))
                                .child(Cover::new(Path::new("Library"), None, cx).banner(
                                    colors.surface,
                                    None,
                                    cx,
                                )),
                        )
                        .child(
                            column()
                                .gap_3()
                                .max_w(gpui::relative(0.55))
                                .child(
                                    row()
                                        .gap_2()
                                        .text_color(colors.accent)
                                        .child(icon(IconName::Plus, colors.accent))
                                        .child("Add vault"),
                                )
                                .child(
                                    div()
                                        .text_color(colors.fg_muted)
                                        .child("Open a Markdown folder or create a vault."),
                                ),
                        )
                },
                |item| {
                    item.h(px(32.))
                        .px_3()
                        .child(icon(IconName::Plus, colors.accent))
                        .child("Add vault")
                },
            )
            .hover(|style| style.bg(colors.surface.blend(colors.hover)))
            .focus_visible(|style| style.bg(colors.surface.blend(colors.focus.opacity(0.18))))
            .on_click(cx.listener(|view, event: &ClickEvent, window, cx| {
                view.show_library_menu(LibraryMenu::AddVault, event.position(), window, cx);
            }))
    }

    pub(super) fn show_library_menu(
        &mut self,
        menu: LibraryMenu,
        position: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_form(window, cx);
        self.context_menu = Some(context_menu::OpenMenu {
            position,
            content: context_menu::Content::Library(menu),
        });
        cx.notify();
    }

    pub(super) fn library_menu_body(&self, menu: &LibraryMenu, cx: &Context<Self>) -> Option<Div> {
        match menu {
            LibraryMenu::AddVault => Some(self.add_vault_menu(cx)),
            LibraryMenu::Shelf(index) => self
                .session
                .shelves
                .get(*index)
                .map(|_| self.shelf_options(*index, cx)),
            LibraryMenu::Book(path) => self.book_options(path, cx),
        }
    }

    fn add_vault_menu(&self, cx: &Context<Self>) -> Div {
        column()
            .child(
                context_menu::item(
                    "open-folder",
                    "Open folder".into(),
                    IconName::FolderOpen,
                    cx,
                )
                .on_click(cx.listener(|view, _, window, cx| {
                    view.context_menu = None;
                    view.browse(window, cx);
                    cx.notify();
                })),
            )
            .child(
                context_menu::item("create-vault", "New vault".into(), IconName::FolderPlus, cx)
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.show_form(0, Form::NewVault, window, cx);
                    })),
            )
    }

    fn book_options(&self, path: &Path, cx: &Context<Self>) -> Option<Div> {
        let shelf = self
            .session
            .shelves
            .iter()
            .position(|shelf| shelf.vaults.iter().any(|vault| vault == path))?;
        let colors = &cx.theme().colors;
        let history = self
            .session
            .vaults
            .iter()
            .find(|history| history.path == path)?;
        let cover = history.cover_color();
        let custom = history.cover_image().is_some();
        let choose = path.to_owned();
        let remove = path.to_owned();
        let automatic = path.to_owned();
        let forget = path.to_owned();
        let body = column()
            .child(
                context_menu::item(
                    "choose-cover",
                    if custom {
                        "Change cover image"
                    } else {
                        "Choose cover image"
                    }
                    .into(),
                    IconName::Image,
                    cx,
                )
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.context_menu = None;
                    let path = choose.clone();
                    view.pick_image(
                        "Choose a vault cover",
                        window,
                        cx,
                        move |view, image, _, cx| {
                            view.save_cover(&path, CoverChoice::Image(image))?;
                            view.publish_mobile_history(Some(&path), cx);
                            Ok(())
                        },
                    );
                    cx.notify();
                })),
            )
            .when(custom, |menu| {
                menu.child(
                    context_menu::item(
                        "remove-cover",
                        "Remove cover image".into(),
                        IconName::X,
                        cx,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.set_generated_cover(&remove, cover, cx);
                    })),
                )
            })
            .child(
                small_label("Generated cover color", colors.fg_muted)
                    .px_2()
                    .pt_2(),
            )
            .child(
                row()
                    .px_2()
                    .py_2()
                    .gap_1()
                    .children(COVER_COLORS.map(|(label, value)| {
                        let path = path.to_owned();
                        let swatch = gpui::Hsla::from(rgb(value));
                        let check = if swatch.l > 0.53 {
                            gpui::black()
                        } else {
                            gpui::white()
                        };
                        row()
                            .id(label)
                            .debug_selector(move || format!("cover-color-{label}"))
                            .role(gpui::Role::Button)
                            .aria_label(label)
                            .tab_index(0)
                            .w(px(26.))
                            .h(px(22.))
                            .justify_center()
                            .rounded(corner_radius(cx))
                            .bg(swatch)
                            .cursor_pointer()
                            .tooltip(Tooltip::text(label))
                            .hover(|style| style.opacity(0.82))
                            .focus_visible(|style| style.opacity(0.65))
                            .when(!custom && cover == Some(value), |tile| {
                                tile.child(icon(IconName::Check, check))
                            })
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.set_generated_cover(&path, Some(value), cx);
                            }))
                    })),
            )
            .when(cover.is_some(), |menu| {
                menu.child(
                    context_menu::item("automatic", "Automatic".into(), IconName::RotateCw, cx)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.set_generated_cover(&automatic, None, cx);
                        })),
                )
            })
            .children(shelf_neighbors(&self.session.shelves[shelf], path).map(
                |(label, direction, before)| {
                    let path = path.to_owned();
                    context_menu::item(label, label.to_owned(), direction, cx).on_click(
                        cx.listener(move |view, _, _, cx| {
                            view.context_menu = None;
                            view.shelve_vault(&path, shelf, before.as_deref(), cx);
                            cx.notify();
                        }),
                    )
                },
            ))
            .when(self.session.shelves.len() > 1, |menu| {
                menu.child(small_label("Move to shelf", colors.fg_muted).px_2().pt_2())
                    .child(
                        column()
                            .id("destination-shelves")
                            .max_h(px(128.))
                            .overflow_y_scroll()
                            .children(
                                self.session
                                    .shelves
                                    .iter()
                                    .enumerate()
                                    .filter(|(index, _)| *index != shelf)
                                    .map(|(index, destination)| {
                                        let path = path.to_owned();
                                        context_menu::item(
                                            "move-to-shelf",
                                            destination.name.clone(),
                                            IconName::Library,
                                            cx,
                                        )
                                        .on_click(
                                            cx.listener(move |view, _, _, cx| {
                                                view.context_menu = None;
                                                view.shelve_vault(&path, index, None, cx);
                                                cx.notify();
                                            }),
                                        )
                                    }),
                            ),
                    )
            })
            .child(
                context_menu::item("remove", "Remove from library".into(), IconName::X, cx)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.context_menu = None;
                        if view.mobile.is_some() {
                            view.confirm_mobile_forget(&forget);
                        } else {
                            view.forget_vault(&forget, cx);
                        }
                        cx.notify();
                    })),
            );
        Some(body)
    }

    pub(super) fn shelf_menu(&self, index: usize, cx: &Context<Self>) -> impl IntoElement {
        div()
            .debug_selector(move || format!("shelf-options-{index}"))
            .child(
                IconButton::new(("shelf-options", index), IconName::Ellipsis)
                    .size(if self.mobile.is_some() {
                        ControlSize::Lg
                    } else {
                        ControlSize::Sm
                    })
                    .tooltip("Shelf options")
                    .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                        view.show_library_menu(
                            LibraryMenu::Shelf(index),
                            event.position(),
                            window,
                            cx,
                        );
                    })),
            )
    }

    fn shelf_options(&self, index: usize, cx: &Context<Self>) -> Div {
        column()
            .child(
                context_menu::item("rename-shelf", "Rename shelf".into(), IconName::Pencil, cx)
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.show_form(0, Form::RenameShelf(index), window, cx);
                    })),
            )
            .child(
                context_menu::item("remove-shelf", "Remove shelf".into(), IconName::X, cx)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.context_menu = None;
                        let previous = view.session.shelves.clone();
                        let shelf = view.session.shelves.remove(index);
                        view.session.shelves[0].vaults.extend(shelf.vaults);
                        if let Err(error) = view.save_shelves(previous) {
                            view.set_status(error, cx);
                        }
                        cx.notify();
                    })),
            )
    }

    pub(super) fn create_shelf(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shelves = &self.session.shelves;
        let name = std::iter::once("New shelf".to_owned())
            .chain((2..).map(|number| format!("New shelf {number}")))
            .find(|name| {
                !shelves
                    .iter()
                    .any(|shelf| shelf.name.eq_ignore_ascii_case(name))
            })
            .expect("a finite shelf list cannot use every default name");
        let index = shelves.len();
        let previous = shelves.clone();
        self.session.shelves.push(Shelf {
            name,
            vaults: Vec::new(),
        });
        match self.save_shelves(previous) {
            Ok(()) => self.show_form(0, Form::RenameShelf(index), window, cx),
            Err(error) => self.set_status(error, cx),
        }
    }

    pub(super) fn name_shelf(&mut self, index: usize, name: String) -> Result<()> {
        ensure!(!name.is_empty(), "Enter a shelf name");
        let folded = name.to_lowercase();
        ensure!(
            !self
                .session
                .shelves
                .iter()
                .enumerate()
                .any(|(other, shelf)| { other != index && shelf.name.to_lowercase() == folded }),
            "A shelf already has that name"
        );
        let previous = self.session.shelves.clone();
        self.session.shelves[index].name = name;
        self.save_shelves(previous)
    }

    fn set_generated_cover(&mut self, path: &Path, color: Option<u32>, cx: &mut Context<Self>) {
        self.context_menu = None;
        if let Err(error) = self.save_cover(path, CoverChoice::Generated(color)) {
            self.set_status(error, cx);
        } else {
            self.publish_mobile_history(Some(path), cx);
        }
        cx.notify();
    }

    fn save_cover(&mut self, path: &Path, choice: CoverChoice) -> Result<()> {
        let Some(index) = self
            .session
            .vaults
            .iter()
            .position(|history| history.path == path)
        else {
            return Ok(());
        };
        let history = &mut self.session.vaults[index];
        history.refresh_portable()?;
        let previous = history.local.clone();
        let imported = match choice {
            CoverChoice::Generated(color) => {
                history.set_cover_color(color);
                None
            }
            CoverChoice::Image(image) => {
                Some(history.import_cover(image.format.extension(), &image.bytes)?)
            }
        };
        let result = if history.is_portable() {
            history.save_portable()
        } else {
            self.session.save(&self.config_dir)
        };
        if let Err(error) = result {
            self.session.vaults[index].local = previous;
            if let Some(path) = imported {
                let _ = std::fs::remove_file(path);
            }
            return Err(error);
        }
        self.status = None;
        Ok(())
    }

    fn save_shelves(&mut self, previous: Vec<Shelf>) -> Result<()> {
        if let Err(error) = self.session.save(&self.config_dir) {
            self.session.shelves = previous;
            return Err(error);
        }
        Ok(())
    }

    pub(super) fn shelve_vault(
        &mut self,
        path: &Path,
        shelf: usize,
        before: Option<&Path>,
        cx: &mut Context<Self>,
    ) {
        let previous = self.session.shelves.clone();
        if self.session.place_vault(path, shelf, before) {
            if let Err(error) = self.save_shelves(previous) {
                self.set_status(error, cx);
            }
            cx.notify();
        }
    }
}

fn shelf_neighbors(
    shelf: &Shelf,
    path: &Path,
) -> impl Iterator<Item = (&'static str, IconName, Option<PathBuf>)> {
    let index = shelf.vaults.iter().position(|vault| vault == path).unwrap();
    [
        index.checked_sub(1).map(|previous| {
            (
                "Move earlier",
                IconName::ArrowLeft,
                Some(shelf.vaults[previous].clone()),
            )
        }),
        (index + 1 < shelf.vaults.len()).then(|| {
            (
                "Move later",
                IconName::ArrowRight,
                shelf.vaults.get(index + 2).cloned(),
            )
        }),
    ]
    .into_iter()
    .flatten()
}
