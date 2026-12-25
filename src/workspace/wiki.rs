use contwr::search::match_rank;
use contwr::theme::corner_radius;
use contwr::controls::IconButton;
use contwr::controls::Field;
use contwr::layout::column;
use contwr::layout::icon;
use contwr::layout::row;
use contwr::layout::small_label;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, ensure};

use contwr::controls::{Button, ButtonVariant, Checkbox, ScrollArea, TextInput};
use contwr::icons::IconName;
use contwr::theme::{ActiveTheme, ControlSize};
use gpui::{
    AnyElement, Context, IntoElement, MouseButton, ObjectFit, ParentElement, SharedString, Styled,
    Window, div, img, linear_color_stop, linear_gradient, prelude::*, px, relative,
};

use crate::{
    templates::{self, DEFAULT_STYLE},
};

use super::{
    Form, Page, Workspace,
    context_menu::Action,
    kanban_view::board_title,
    markdown_view::ReadingMode,
    moodboard_view::parse_board_color,
    sidebar::{VaultDragKind, VaultItemDrag, vault_drag_preview},
    view::{button, display_name, icon_button},
};
use crate::{
    gdd::{
        WikiPropertyKind, format_bool_value, parse_bool_value, parse_range_value,
        parse_tags_value,
    },
    vault::{Kind, Vault, VaultModule, wiki_fact_name, wiki_facts, wiki_root},
};

impl Workspace {
    pub(super) fn wiki_rail_width(&self, slot: usize, pane_width: f32) -> f32 {
        let compact = pane_width < 520.;
        if self.panes[slot].wiki_hidden.unwrap_or(compact) {
            return 0.;
        }
        let default = if compact {
            self.appearance.layout.sidebar_width.min(132.)
        } else if self.show_split() {
            self.appearance.layout.sidebar_width.min(164.)
        } else {
            self.appearance.layout.sidebar_width
        };
        let limit = (pane_width - 170.).clamp(124., 460.);
        self.panes[slot].wiki_width.unwrap_or(default).min(limit)
    }

    pub(super) fn wiki(
        &self,
        slot: usize,
        folder: &Path,
        entry: Option<&Path>,
        vault: &Vault,
        pane_width: f32,
        cx: &Context<Self>,
    ) -> AnyElement {
        let root = wiki_root(folder).expect("folder is within a wiki");
        let colors = &cx.theme().colors;
        let sidebar_right = self.show_split() && slot == 1;
        let limit = (pane_width - 170.).clamp(124., 460.);
        let width = self.wiki_rail_width(slot, pane_width);
        let hidden = width == 0.;
        let content_width = pane_width - width;
        let parent = folder.to_owned();
        let trail = folder.strip_prefix(&root).unwrap_or(Path::new(""));
        let top = root.clone();
        let mut breadcrumb = row()
            .h(px(40.))
            .px_3()
            .gap_2()
            .flex_shrink_0()
            .child(
                IconButton::new(
                    ("wiki-tree", slot),
                    if sidebar_right {
                        IconName::PanelRight
                    } else {
                        IconName::PanelLeft
                    },
                )
                .size(ControlSize::Sm)
                .tooltip(if hidden {
                    "Show wiki categories"
                } else {
                    "Hide wiki categories"
                })
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.panes[slot].wiki_hidden = Some(!hidden);
                    cx.notify();
                })),
            )
            .child(button(
                ("wiki-root", slot),
                display_name(&root),
                IconName::Globe,
                cx,
                move |view, window, cx| view.navigate(slot, Page::Wiki(top.clone()), window, cx),
            ));
        let mut path = root.clone();
        for (index, part) in trail.iter().enumerate() {
            path.push(part);
            let category = path.clone();
            breadcrumb = breadcrumb
                .child(icon(IconName::ChevronRight, colors.fg_muted))
                .child(button(
                    ("wiki-ancestor", index),
                    display_name(&category),
                    IconName::Folder,
                    cx,
                    move |view, window, cx| {
                        view.navigate(slot, Page::Wiki(category.clone()), window, cx)
                    },
                ));
        }

        row()
            .id(("wiki-body", slot))
            .when(sidebar_right, |body| body.flex_row_reverse())
            .on_mouse_move(
                cx.listener(move |view, event: &gpui::MouseMoveEvent, _, cx| {
                    let pane = &mut view.panes[slot];
                    if event.pressed_button == Some(MouseButton::Left) {
                        if let Some((origin, start)) = pane.wiki_resize {
                            let delta = f32::from(event.position.x - origin);
                            let width = (start + if sidebar_right { -delta } else { delta })
                                .clamp(124., limit);
                            if pane.wiki_width != Some(width) {
                                pane.wiki_width = Some(width);
                                cx.notify();
                            }
                        }
                    } else {
                        pane.wiki_resize = None;
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |view, _, _, _| view.panes[slot].wiki_resize = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |view, _, _, _| view.panes[slot].wiki_resize = None),
            )
            .items_stretch()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .when(!hidden, |body| {
                let query = self.wiki_search[slot].read(cx).text().trim().to_lowercase();
                body.child(
                    column()
                        .debug_selector(|| "wiki-sidebar".into())
                        .when(
                            self.sidebar.drawer && slot == self.visible_slots().start,
                            |rail| rail.opacity(0.),
                        )
                        .w(px(width))
                        .flex_shrink_0()
                        .min_h_0()
                        .relative()
                        .py_2()
                        .when_else(
                            sidebar_right,
                            |sidebar| sidebar.pl(px(18.)),
                            |sidebar| sidebar.pr(px(18.)),
                        )
                        .child(
                            div()
                                .p_3()
                                .child(Field::new(&self.wiki_search[slot]).compact().clearable()),
                        )
                        .child(
                            ScrollArea::new(("wiki-navigation", slot))
                                .flex_1()
                                .min_h_0()
                                .vertical()
                                .child(
                                    column()
                                        .px_3()
                                        .pb_3()
                                        .gap_1()
                                        .child(
                                            div()
                                                .id(("wiki-overview-context", slot))
                                                .on_mouse_down(
                                                    MouseButton::Right,
                                                    cx.listener({
                                                        let root = root.clone();
                                                        move |view, event, window, cx| {
                                                            let actions =
                                                                Self::wiki_context_actions(
                                                                    slot, &root,
                                                                );
                                                            view.show_context_actions(
                                                                event, window, actions, cx,
                                                            );
                                                        }
                                                    }),
                                                )
                                                .child(button(
                                                    ("wiki-overview", slot),
                                                    "Overview",
                                                    IconName::Globe,
                                                    cx,
                                                    {
                                                        let root = root.clone();
                                                        move |view, window, cx| {
                                                            view.navigate(
                                                                slot,
                                                                Page::Wiki(root.clone()),
                                                                window,
                                                                cx,
                                                            )
                                                        }
                                                    },
                                                )),
                                        )
                                        .children(
                                            self.wiki_tree(slot, &root, 0, &query, vault, cx),
                                        ),
                                ),
                        )
                        .child(
                            row()
                                .gap_1()
                                .px_3()
                                .py_2()
                                .child(icon_button(
                                    ("sidebar-entry", slot),
                                    "New entry",
                                    IconName::Plus,
                                    cx,
                                    move |view, window, cx| {
                                        view.show_form(
                                            slot,
                                            Form::new_document(Kind::Wiki),
                                            window,
                                            cx,
                                        )
                                    },
                                ))
                                .child(icon_button(
                                    ("sidebar-category", slot),
                                    "New category",
                                    IconName::FolderPlus,
                                    cx,
                                    move |view, window, cx| {
                                        view.show_form(slot, Form::NewCategory, window, cx)
                                    },
                                )),
                        )
                        .child(
                            div()
                                .id(("wiki-resize", slot))
                                .debug_selector(|| "wiki-sidebar-divider".to_owned())
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .w(gpui::rems(0.75))
                                .when_else(
                                    sidebar_right,
                                    |handle| handle.left(corner_radius(cx) - gpui::rems(0.375)),
                                    |handle| handle.right(corner_radius(cx) - gpui::rems(0.375)),
                                )
                                .cursor(gpui::CursorStyle::ResizeLeftRight)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(
                                        move |view, event: &gpui::MouseDownEvent, _, cx| {
                                            view.panes[slot].wiki_resize =
                                                Some((event.position.x, width));
                                            cx.stop_propagation();
                                        },
                                    ),
                                ),
                        ),
                )
            })
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(self.pane_header(slot, vault, content_width, cx))
                    .child(breadcrumb)
                    .child(if let Some(path) = entry {
                        self.document(slot, path, vault, content_width, cx)
                    } else {
                        self.wiki_overview(slot, &parent, vault, cx)
                    }),
            )
            .into_any_element()
    }

    fn wiki_tree(
        &self,
        slot: usize,
        folder: &Path,
        depth: usize,
        query: &str,
        vault: &Vault,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let colors = &cx.theme().colors;
        let mut rows = Vec::new();
        let pane = &self.panes[slot];
        let inset = px(8. + depth.min(4) as f32 * 12.);
        for path in vault
            .wiki_folders
            .iter()
            .filter(|path| path.parent() == Some(folder))
        {
            let children = self.wiki_tree(slot, path, depth + 1, query, vault, cx);
            let title = display_name(path);
            if children.is_empty() && match_rank(&title, query).is_none() {
                continue;
            }
            let expanded = !pane.wiki_closed.contains(path) || !query.is_empty();
            let category = path.clone();
            let context_path = path.clone();
            let selected = pane.page == Page::Wiki(path.clone());
            let toggle = path.clone();
            let id = format!("category/{}", crate::vault::portable_path(path));
            let drag_payload = VaultItemDrag {
                path: path.clone(),
                title: title.clone(),
                kind: VaultDragKind::WikiFolder,
                glyph: IconName::Folder,
            };
            rows.push(
                row()
                    .id(SharedString::from(id.clone()))
                    .debug_selector(move || id.clone())
                    .pl(inset)
                    .pr_1()
                    .gap_1()
                    .min_h(px(27.))
                    .rounded(corner_radius(cx))
                    .bg(if selected {
                        colors.active
                    } else {
                        gpui::transparent_black()
                    })
                    .hover(|style| style.bg(colors.hover))
                    .on_drag(drag_payload, |drag, _, _, cx| vault_drag_preview(drag, cx))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |view, event, window, cx| {
                            let actions = Self::wiki_context_actions(slot, &context_path);
                            view.show_context_actions(event, window, actions, cx);
                        }),
                    )
                    .child(
                        IconButton::new(
                            "toggle-category",
                            if expanded {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            },
                        )
                        .size(ControlSize::Sm)
                        .tooltip(if expanded {
                            "Collapse category"
                        } else {
                            "Expand category"
                        })
                        .on_click(cx.listener(move |view, _, _, cx| {
                            let closed = &mut view.panes[slot].wiki_closed;
                            if !closed.remove(&toggle) {
                                closed.insert(toggle.clone());
                            }
                            cx.stop_propagation();
                            cx.notify();
                        })),
                    )
                    .child(
                        div()
                            .id("open-category")
                            .cursor_pointer()
                            .flex_1()
                            .min_w_0()
                            .child(title)
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.navigate(slot, Page::Wiki(category.clone()), window, cx)
                            })),
                    )
                    .into_any_element(),
            );
            if expanded {
                rows.extend(children);
            }
        }
        for (path, entry) in vault
            .entries
            .iter()
            .filter(|(path, _)| path.parent() == Some(folder))
        {
            if !query.is_empty()
                && match_rank(&entry.title, query).is_none()
                && !vault
                    .aliases(path)
                    .any(|alias| match_rank(&alias, query).is_some())
                && !vault
                    .tags(path)
                    .iter()
                    .any(|tag| match_rank(tag, query.trim_start_matches('#')).is_some())
            {
                continue;
            }
            let to_open = path.clone();
            let context_path = path.clone();
            let selected = pane.document() == Some(path);
            let id = format!("entry/{}", crate::vault::portable_path(path));
            let entry_drag = VaultItemDrag {
                path: path.clone(),
                title: entry.title.clone(),
                kind: VaultDragKind::Document,
                glyph: IconName::FileText,
            };
            rows.push(
                row()
                    .id(SharedString::from(id.clone()))
                    .debug_selector(move || id.clone())
                    .pl(inset + px(9.))
                    .pr_2()
                    .min_h(px(28.))
                    .gap_2()
                    .cursor_pointer()
                    .rounded(corner_radius(cx))
                    .bg(if selected {
                        colors.active
                    } else {
                        gpui::transparent_black()
                    })
                    .hover(|style| style.bg(colors.hover))
                    .on_drag(entry_drag, |drag, _, _, cx| vault_drag_preview(drag, cx))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |view, event, window, cx| {
                            let actions = view.document_context_actions(slot, &context_path);
                            view.show_context_actions(event, window, actions, cx);
                        }),
                    )
                    .child(icon(
                        IconName::FileText,
                        if selected {
                            colors.accent
                        } else {
                            colors.fg_muted
                        },
                    ))
                    .child(div().min_w_0().flex_1().child(entry.title.clone()))
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.open_document(slot, to_open.clone(), window, cx)
                    }))
                    .into_any_element(),
            );
        }
        rows
    }

    pub(super) fn category_fields(
        &self,
        slot: usize,
        folder: &Path,
        vault: &Vault,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let colors = &cx.theme().colors;
        let category = vault.wiki_category(folder).cloned().unwrap_or_default();
        let writing = &self.appearance.typography;
        let here = folder.to_owned();
        column()
            .gap_3()
            .child(
                self.wiki_editable_text(
                    slot,
                    Form::CategoryDescription,
                    if category.description.trim().is_empty() {
                        div().child("Add a description").into_any_element()
                    } else {
                        self.reading_view(
                            slot,
                            &folder.join(".category.md"),
                            &category.description,
                            ReadingMode::ReadOnly,
                            templates::builtin(Kind::Wiki)
                                .style
                                .markdown(&DEFAULT_STYLE),
                            cx,
                        )
                    },
                    cx,
                )
                .text_size(px(writing.writing_size))
                .line_height(px(writing.line_height))
                .text_color(colors.fg_muted),
            )
            .child(
                column()
                    .gap_2()
                    .child(
                        row()
                            .gap_2()
                            .flex_wrap()
                            .child(small_label("Facts for entries here", colors.fg_muted))
                            .children(
                                category
                                    .all_properties()
                                    .into_iter()
                                    .enumerate()
                                    .map(|(index, prop)| {
                                        let folder_kind = here.clone();
                                        let folder_remove = here.clone();
                                        let name_kind = prop.name.clone();
                                        let name_remove = prop.name.clone();
                                        let kind_label = prop.kind.label();
                                        row()
                                            .gap_1()
                                            .px_2()
                                            .py_0p5()
                                            .rounded(corner_radius(cx))
                                            .bg(colors.surface)
                                            .child(prop.name)
                                            .child(
                                                Button::new(
                                                    SharedString::from(format!(
                                                        "category-prop-kind-{index}"
                                                    )),
                                                    kind_label,
                                                )
                                                .size(ControlSize::Sm)
                                                .variant(ButtonVariant::Ghost)
                                                .on_click(cx.listener(
                                                    move |view, _, window, cx| {
                                                        view.cycle_category_property_kind(
                                                            &folder_kind,
                                                            &name_kind,
                                                            window,
                                                            cx,
                                                        );
                                                    },
                                                )),
                                            )
                                            .child(icon_button(
                                                ("remove-category-fact", index),
                                                "Remove default fact",
                                                IconName::X,
                                                cx,
                                                move |view, window, cx| {
                                                    view.remove_category_property(
                                                        &folder_remove,
                                                        &name_remove,
                                                        window,
                                                        cx,
                                                    )
                                                },
                                            ))
                                    }),
                            )
                            .child(self.wiki_add_field(slot, Form::CategoryFact, "Add fact", cx)),
                    )
                    .when(self.form == Some((slot, Form::CategoryFact)), |col| {
                        let selected = self.pending_category_property_kind;
                        col.child(
                            row().flex_wrap().gap_1().children(WikiPropertyKind::ALL.into_iter().map(
                                |kind| {
                                    Button::new(
                                        SharedString::from(format!(
                                            "category-new-kind-{}",
                                            kind.label()
                                        )),
                                        kind.label(),
                                    )
                                    .size(ControlSize::Sm)
                                    .variant(if selected == kind {
                                        ButtonVariant::Subtle
                                    } else {
                                        ButtonVariant::Ghost
                                    })
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.pending_category_property_kind = kind;
                                        cx.notify();
                                    }))
                                },
                            )),
                        )
                    }),
            )
    }

    fn wiki_overview(
        &self,
        slot: usize,
        folder: &Path,
        vault: &Vault,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = &cx.theme().colors;
        let categories: Vec<_> = vault
            .wiki_folders
            .iter()
            .filter(|path| path.parent() == Some(folder))
            .collect();
        let entries: Vec<_> = vault
            .entries
            .keys()
            .filter(|path| path.parent() == Some(folder))
            .collect();
        let total = vault
            .entries
            .keys()
            .filter(|path| path.starts_with(folder))
            .count();

        let writing = &self.appearance.typography;
        ScrollArea::new(("wiki-overview-scroll", slot))
            .vertical()
            .track_scroll(&self.panes[slot].scroll)
            .flex_1()
            .min_h_0()
            .child(
                column()
                    .w_full()
                    .max_w(px(672.))
                    .mx_auto()
                    .px_5()
                    .pt(px(40.))
                    .pb_6()
                    .gap_5()
                    .child(
                        column()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(writing.writing_size * 1.8))
                                    .line_height(gpui::relative(1.25))
                                    .child(display_name(folder)),
                            )
                            .child(div().text_color(colors.fg_muted).child(format!(
                                "{total} {}",
                                if total == 1 { "entry" } else { "entries" }
                            ))),
                    )
                    .child(self.category_fields(slot, folder, vault, cx))
                    .when(!categories.is_empty(), |body| {
                        body.child(
                            column()
                                .gap_2()
                                .child(small_label("Categories", colors.fg_muted))
                                .child(column().children(categories.iter().map(|path| {
                                    let count = vault
                                        .entries
                                        .keys()
                                        .filter(|entry| entry.starts_with(path))
                                        .count();
                                    let category = (*path).clone();
                                    let context_path = category.clone();
                                    let description = vault
                                        .wiki_category(path)
                                        .map(|metadata| metadata.description.trim())
                                        .filter(|description| !description.is_empty());
                                    row()
                                        .id(SharedString::from(format!(
                                            "category-card/{}",
                                            path.display()
                                        )))
                                        .gap_3()
                                        .px_3()
                                        .py_3()
                                        .rounded(corner_radius(cx))
                                        .cursor_pointer()
                                        .hover(|style| style.bg(colors.hover))
                                        .on_mouse_down(
                                            MouseButton::Right,
                                            cx.listener(move |view, event, window, cx| {
                                                let actions =
                                                    Self::wiki_context_actions(slot, &context_path);
                                                view.show_context_actions(
                                                    event, window, actions, cx,
                                                );
                                            }),
                                        )
                                        .child(icon(IconName::Folder, colors.accent))
                                        .child(
                                            column()
                                                .flex_1()
                                                .min_w_0()
                                                .gap_1()
                                                .child(div().truncate().child(display_name(path)))
                                                .children(description.and_then(|description| {
                                                    let markdown = vault.reading_markdown(
                                                        &path.join(".category.md"),
                                                        description,
                                                    );
                                                    super::view::wiki_preview_paragraph(&markdown)
                                                        .map(|excerpt| {
                                                            div()
                                                                .debug_selector(|| {
                                                                    "wiki-category-description"
                                                                        .into()
                                                                })
                                                                .text_color(colors.fg_muted)
                                                                .child(
                                                                    super::view::preview_excerpt(
                                                                        "category-excerpt",
                                                                        excerpt,
                                                                        cx,
                                                                    ),
                                                                )
                                                        })
                                                })),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(colors.fg_muted)
                                                .child(format!(
                                                    "{count} {}",
                                                    if count == 1 { "entry" } else { "entries" }
                                                )),
                                        )
                                        .child(icon(IconName::ChevronRight, colors.fg_muted))
                                        .on_click(cx.listener(move |view, _, window, cx| {
                                            view.navigate(
                                                slot,
                                                Page::Wiki(category.clone()),
                                                window,
                                                cx,
                                            )
                                        }))
                                }))),
                        )
                    })
                    .when(!entries.is_empty(), |body| {
                        body.child(
                            column()
                                .gap_2()
                                .child(small_label("Entries", colors.fg_muted))
                                .children(entries.iter().map(|path| {
                                    self.document_row(slot, path, "wiki-overview-entry", cx)
                                })),
                        )
                    })
                    .child(
                        row()
                            .gap_2()
                            .flex_wrap()
                            .child(
                                Button::new(("new-wiki-entry", slot), "New entry")
                                    .size(ControlSize::Sm)
                                    .icon(IconName::Plus)
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        view.show_form(
                                            slot,
                                            Form::new_document(Kind::Wiki),
                                            window,
                                            cx,
                                        )
                                    })),
                            )
                            .child(icon_button(
                                ("new-wiki-category", slot),
                                "New category",
                                IconName::FolderPlus,
                                cx,
                                move |view, window, cx| {
                                    view.show_form(slot, Form::NewCategory, window, cx)
                                },
                            )),
                    ),
            )
            .into_any_element()
    }
}

impl Workspace {
    pub(super) fn save_category_description(
        &mut self,
        slot: usize,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = self.form_input.read(cx).text().to_owned();
        let result = (|| -> Result<()> {
            let folder = self
                .wiki_context(slot)
                .context("Open a wiki category")?
                .0
                .to_owned();
            let vault = self.vault.as_mut().unwrap();
            let mut category = vault.wiki_category(&folder).cloned().unwrap_or_default();
            let word_delta = Self::edit_category(&mut category, Form::CategoryDescription, &text)?;
            vault.save_wiki_category(&folder, category)?;
            self.record_vault_work(word_delta, cx);
            Ok(())
        })();
        match result {
            Ok(()) => {
                self.form_error = None;
                true
            }
            Err(error) => {
                self.set_status(error, cx);
                false
            }
        }
    }

    pub(super) fn edit_category(
        category: &mut crate::vault::WikiCategory,
        form: Form,
        input: &str,
    ) -> Result<i64> {
        Self::edit_category_with_kind(category, form, input, WikiPropertyKind::Text)
    }

    pub(super) fn edit_category_with_kind(
        category: &mut crate::vault::WikiCategory,
        form: Form,
        input: &str,
        kind: WikiPropertyKind,
    ) -> Result<i64> {
        let mut word_delta = 0;
        if form == Form::CategoryDescription {
            if category.description == input {
                return Ok(0);
            }
            word_delta = super::activity::writing_words(input)
                - super::activity::writing_words(&category.description);
            category.description = input.to_owned();
        } else {
            let name = wiki_fact_name(input)?;
            ensure!(
                !category
                    .all_properties()
                    .iter()
                    .any(|prop| prop.name.eq_ignore_ascii_case(name)),
                "That fact already exists"
            );
            if kind == WikiPropertyKind::Text {
                category.facts.push(name.to_owned());
            } else {
                category.properties.push(crate::gdd::WikiPropertyDef {
                    name: name.to_owned(),
                    kind,
                    ..Default::default()
                });
            }
        }
        Ok(word_delta)
    }

    pub(super) fn submit_wiki_field(
        &mut self,
        slot: usize,
        form: Form,
        input: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(form, Form::CategoryDescription | Form::CategoryFact) {
            let folder = match self.wiki_context(slot).context("Open a wiki category") {
                Ok((folder, _)) => folder.to_owned(),
                Err(error) => return self.set_status(error, cx),
            };
            let input = input.to_owned();
            let kind = self.pending_category_property_kind;
            self.mutate_vault(
                window,
                cx,
                move |vault| {
                    let mut category = vault.wiki_category(&folder).cloned().unwrap_or_default();
                    let word_delta =
                        Self::edit_category_with_kind(&mut category, form, &input, kind)?;
                    vault.save_wiki_category(&folder, category)?;
                    Ok(word_delta)
                },
                |view, word_delta, window, cx| {
                    view.record_vault_work(word_delta, cx);
                    view.close_form(window, cx);
                },
            );
            return;
        }
        let result = (|| -> Result<()> {
            let path = self.panes[slot]
                .document()
                .context("Open a wiki entry")?
                .to_owned();
            ensure!(self.save_pane(slot, cx), "Save pending edits first");
            let vault = self.vault.as_mut().unwrap();
            match form {
                Form::WikiTags => vault.set_metadata(&path, false, input)?,
                Form::WikiAlias(index) => {
                    ensure!(
                        !input.is_empty() && !input.contains(','),
                        "Enter one alias at a time"
                    );
                    let mut aliases: Vec<_> = vault.aliases(&path).collect();
                    ensure!(
                        !aliases
                            .iter()
                            .enumerate()
                            .any(|(position, alias)| Some(position) != index
                                && alias.eq_ignore_ascii_case(input)),
                        "That alias already exists"
                    );
                    if let Some(index) = index {
                        *aliases.get_mut(index).context("The alias has changed")? =
                            input.to_owned();
                    } else {
                        aliases.push(input.to_owned());
                    }
                    vault.set_metadata(&path, true, &aliases.join(", "))?;
                }
                Form::WikiFact(index) => vault.set_wiki_fact(&path, index, Some(input))?,
                _ => unreachable!(),
            }
            self.sync_renamed_editor(&path, cx);
            self.sync_mobile(cx);
            Ok(())
        })();
        match result {
            Ok(()) => self.close_form(window, cx),
            Err(error) => self.set_status(error, cx),
        }
    }

    pub(super) fn cycle_category_property_kind(
        &mut self,
        folder: &Path,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut category) = self
            .vault
            .as_ref()
            .and_then(|vault| vault.wiki_category(folder))
            .cloned()
        else {
            return;
        };
        let next = category
            .property_def(name)
            .map(|def| def.kind.next())
            .unwrap_or(WikiPropertyKind::Number);
        category.set_property_kind(name, next);
        let folder = folder.to_owned();
        self.mutate_vault(
            window,
            cx,
            move |vault| vault.save_wiki_category(&folder, category),
            |_, (), _, cx| cx.notify(),
        );
    }

    pub(super) fn remove_category_property(
        &mut self,
        folder: &Path,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut category) = self
            .vault
            .as_ref()
            .and_then(|vault| vault.wiki_category(folder))
            .cloned()
        else {
            return;
        };
        if category.remove_property_by_name(name) {
            let folder = folder.to_owned();
            self.mutate_vault(
                window,
                cx,
                move |vault| vault.save_wiki_category(&folder, category),
                |_, (), _, cx| cx.notify(),
            );
        }
    }

    fn set_wiki_fact_value(
        &mut self,
        slot: usize,
        path: &Path,
        index: usize,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        if !self.save_pane(slot, cx) {
            return;
        }
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        match vault.set_wiki_fact(path, Some(index), Some(value)) {
            Ok(()) => {
                self.sync_renamed_editor(path, cx);
                self.sync_mobile(cx);
            }
            Err(error) => self.set_status(error, cx),
        }
        cx.notify();
    }

    fn quick_create_task_for_wiki(
        &mut self,
        board_path: PathBuf,
        doc_path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let board_name = self
            .vault
            .as_ref()
            .and_then(|v| v.kanbans.get(&board_path))
            .map(|(b, _)| board_title(&board_path, b))
            .unwrap_or_else(|| display_name(board_path.parent().unwrap_or(&board_path)));
        self.mutate_vault(
            window,
            cx,
            move |vault| vault.create_kanban_card_for_doc(&board_path, None, &doc_path, None),
            move |view, _, _, cx| {
                view.set_notice(format!("Added task to {board_name}"), cx);
            },
        );
    }

    fn quick_pin_wiki_to_moodboard(
        &mut self,
        board_path: PathBuf,
        doc_path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let board_name = self
            .vault
            .as_ref()
            .and_then(|v| v.moodboards.get(&board_path))
            .map(|(b, _)| b.title.clone())
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| display_name(board_path.parent().unwrap_or(&board_path)));
        self.mutate_vault(
            window,
            cx,
            move |vault| vault.pin_doc_to_moodboard(&board_path, &doc_path),
            move |view, _, _, cx| {
                view.set_notice(format!("Pinned to {board_name}"), cx);
            },
        );
    }

    fn remove_wiki_field(
        &mut self,
        slot: usize,
        index: usize,
        alias: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.panes[slot].document().map(Path::to_owned) else {
            return;
        };
        if !self.save_pane(slot, cx) {
            return;
        }
        let vault = self.vault.as_mut().unwrap();
        let result = if alias {
            let mut aliases: Vec<_> = vault.aliases(&path).collect();
            if index >= aliases.len() {
                return;
            }
            aliases.remove(index);
            vault.set_metadata(&path, true, &aliases.join(", "))
        } else {
            vault.set_wiki_fact(&path, Some(index), None)
        };
        match result {
            Ok(()) => {
                self.sync_renamed_editor(&path, cx);
                self.sync_mobile(cx);
            }
            Err(error) => self.set_status(error, cx),
        }
        cx.notify();
    }

    pub(super) fn wiki_metadata(
        &self,
        slot: usize,
        path: &Path,
        vault: &Vault,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let colors = &cx.theme().colors;
        let touch = self.touch_ui();
        let size = if touch {
            ControlSize::Lg
        } else {
            ControlSize::Sm
        };
        let facts = wiki_facts(&vault.entries[path].text);
        let writing = &self.appearance.typography;
        row()
            .items_start()
            .flex_wrap()
            .gap_4()
            .child(
                column()
                    .flex_1()
                    .min_w(px(174.))
                    .max_w_full()
                    .gap_2()
                    .child(
                        div()
                            .debug_selector(|| "wiki-entry-heading".into())
                            .text_size(px(writing.writing_size * 1.6))
                            .line_height(gpui::relative(1.25))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(vault.entries[path].title.clone()),
                    )
                    .child(
                        row()
                            .flex_wrap()
                            .gap_1()
                            .child(small_label("Also known as", colors.fg_muted))
                            .children(vault.aliases(path).enumerate().map(|(index, alias)| {
                                row()
                                    .gap_1()
                                    .px_2()
                                    .rounded(corner_radius(cx))
                                    .bg(colors.surface)
                                    .child(self.wiki_editable_text(
                                        slot,
                                        Form::WikiAlias(Some(index)),
                                        alias,
                                        cx,
                                    ))
                                    .child(
                                        icon_button(
                                            ("remove-alias", index),
                                            "Remove alias",
                                            IconName::X,
                                            cx,
                                            move |view, _, cx| {
                                                view.remove_wiki_field(slot, index, true, cx)
                                            },
                                        )
                                        .size(size),
                                    )
                            }))
                            .child(self.wiki_add_field(
                                slot,
                                Form::WikiAlias(None),
                                "Add alias",
                                cx,
                            )),
                    )
                    .children(if self.form == Some((slot, Form::WikiTags)) {
                        Some(
                            self.wiki_inline_input(slot, Form::WikiTags, cx)
                                .into_any_element(),
                        )
                    } else {
                        let tags = vault.tags(path);
                        (touch || !tags.is_empty()).then(|| {
                            row()
                                .id("edit-wiki-tags-inline")
                                .flex_wrap()
                                .gap_2()
                                .cursor_text()
                                .when(touch, |row| {
                                    row.min_h(px(44.))
                                        .child(small_label("Tags", colors.fg_muted))
                                        .child(icon(IconName::Pencil, colors.fg_muted))
                                })
                                .children(
                                    tags.into_iter()
                                        .map(|tag| small_label(format!("#{tag}"), colors.fg_muted)),
                                )
                                .on_click(cx.listener(
                                    move |view, event: &gpui::ClickEvent, window, cx| {
                                        if touch || event.click_count() == 2 {
                                            view.show_form(slot, Form::WikiTags, window, cx);
                                        }
                                    },
                                ))
                                .into_any_element()
                        })
                    })
                    .child({
                        let label = if vault.wiki_cover_path(path).is_some() {
                            "Change cover"
                        } else {
                            "Add cover"
                        };
                        let cover_path = path.to_owned();
                        let show_task =
                            self.module_enabled(VaultModule::Kanban) && !vault.kanbans.is_empty();
                        let show_pin = self.module_enabled(VaultModule::Moodboards)
                            && !vault.moodboards.is_empty();
                        let kanbans: Vec<(PathBuf, String)> = if show_task {
                            vault
                                .kanbans
                                .iter()
                                .map(|(p, (b, _))| (p.clone(), board_title(p, b)))
                                .collect()
                        } else {
                            Vec::new()
                        };
                        let moodboards: Vec<(PathBuf, String)> = if show_pin {
                            vault
                                .moodboards
                                .iter()
                                .map(|(p, (b, _))| {
                                    let name = if b.title.trim().is_empty() {
                                        display_name(p.parent().unwrap_or(p))
                                    } else {
                                        b.title.clone()
                                    };
                                    (p.clone(), name)
                                })
                                .collect()
                        } else {
                            Vec::new()
                        };
                        let task_doc = path.to_owned();
                        let pin_doc = path.to_owned();
                        row()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                div()
                                    .self_start()
                                    .debug_selector(|| "wiki-add-cover".into())
                                    .child(button(
                                        "wiki-cover-picker",
                                        label,
                                        IconName::Image,
                                        cx,
                                        move |view, window, cx| {
                                            view.pick_wiki_cover(
                                                slot,
                                                cover_path.clone(),
                                                window,
                                                cx,
                                            )
                                        },
                                    )),
                            )
                            .when(show_task, |r| {
                                r.child(
                                    div()
                                        .debug_selector(|| "wiki-create-task".into())
                                        .child(
                                            Button::new("wiki-create-task-btn", "New task")
                                                .size(ControlSize::Sm)
                                                .icon(IconName::Columns2)
                                                .on_click(cx.listener(
                                                    move |view, event: &gpui::ClickEvent, window, cx| {
                                                        if kanbans.len() == 1 {
                                                            view.quick_create_task_for_wiki(
                                                                kanbans[0].0.clone(),
                                                                task_doc.clone(),
                                                                window,
                                                                cx,
                                                            );
                                                        } else {
                                                            let actions = kanbans
                                                                .iter()
                                                                .map(|(bp, name)| {
                                                                    let bp = bp.clone();
                                                                    let dp = task_doc.clone();
                                                                    Action::new(
                                                                        name.clone(),
                                                                        IconName::Columns2,
                                                                        move |view, window, cx| {
                                                                            view.quick_create_task_for_wiki(
                                                                                bp.clone(),
                                                                                dp.clone(),
                                                                                window,
                                                                                cx,
                                                                            );
                                                                        },
                                                                    )
                                                                })
                                                                .collect();
                                                            view.open_actions_at(
                                                                event.position(),
                                                                window,
                                                                actions,
                                                                cx,
                                                            );
                                                        }
                                                    },
                                                )),
                                        ),
                                )
                            })
                            .when(show_pin, |r| {
                                r.child(
                                    div()
                                        .debug_selector(|| "wiki-pin-board".into())
                                        .child(
                                            Button::new("wiki-pin-board-btn", "Pin to board")
                                                .size(ControlSize::Sm)
                                                .icon(IconName::LayoutGrid)
                                                .on_click(cx.listener(
                                                    move |view, event: &gpui::ClickEvent, window, cx| {
                                                        if moodboards.len() == 1 {
                                                            view.quick_pin_wiki_to_moodboard(
                                                                moodboards[0].0.clone(),
                                                                pin_doc.clone(),
                                                                window,
                                                                cx,
                                                            );
                                                        } else {
                                                            let actions = moodboards
                                                                .iter()
                                                                .map(|(bp, name)| {
                                                                    let bp = bp.clone();
                                                                    let dp = pin_doc.clone();
                                                                    Action::new(
                                                                        name.clone(),
                                                                        IconName::LayoutGrid,
                                                                        move |view, window, cx| {
                                                                            view.quick_pin_wiki_to_moodboard(
                                                                                bp.clone(),
                                                                                dp.clone(),
                                                                                window,
                                                                                cx,
                                                                            );
                                                                        },
                                                                    )
                                                                })
                                                                .collect();
                                                            view.open_actions_at(
                                                                event.position(),
                                                                window,
                                                                actions,
                                                                cx,
                                                            );
                                                        }
                                                    },
                                                )),
                                        ),
                                )
                            })
                    }),
            )
            .child(
                column()
                    .when_else(touch, |facts| facts.w_full(), |facts| facts.w(px(265.)))
                    .max_w_full()
                    .flex_shrink_0()
                    .p_2()
                    .bg(colors.surface)
                    .rounded(corner_radius(cx))
                    .children(facts.into_iter().enumerate().map(|(index, fact)| {
                        let prop = vault.wiki_property_def(path, fact.name);
                        let kind = prop.as_ref().map(|p| p.kind).unwrap_or(WikiPropertyKind::Text);
                        let unit = prop.as_ref().and_then(|p| p.unit.as_deref());
                        let range_min = prop.as_ref().and_then(|p| p.min);
                        let range_max = prop.as_ref().and_then(|p| p.max);
                        let target = vault.wiki_fact_target(path, fact.value);
                        let is_editing = self.form == Some((slot, Form::WikiFact(Some(index))));
                        let value_el = match kind {
                            WikiPropertyKind::Toggle => {
                                let checked = parse_bool_value(fact.value);
                                let doc_path = path.to_owned();
                                let ws = cx.weak_entity();
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .debug_selector(move || format!("wiki-fact-toggle-{index}"))
                                    .child(
                                        Checkbox::new(
                                            SharedString::from(format!("wiki-fact-toggle-{index}")),
                                            checked,
                                        )
                                        .label(if checked { "Yes" } else { "No" })
                                        .on_change(move |next, _, cx| {
                                            let doc_path = doc_path.clone();
                                            let _ = ws.update(cx, |view, cx| {
                                                view.set_wiki_fact_value(
                                                    slot,
                                                    &doc_path,
                                                    index,
                                                    format_bool_value(next),
                                                    cx,
                                                );
                                            });
                                        }),
                                    )
                            }
                            WikiPropertyKind::Color => {
                                let swatch = if fact.value.trim().is_empty() {
                                    colors.sunken
                                } else {
                                    parse_board_color(fact.value, colors)
                                };
                                row()
                                    .flex_1()
                                    .min_w_0()
                                    .items_center()
                                    .gap_1p5()
                                    .when(!is_editing, |r| {
                                        r.child(
                                            div()
                                                .size(px(14.))
                                                .flex_shrink_0()
                                                .rounded(px(4.))
                                                .border_1()
                                                .border_color(colors.border)
                                                .bg(swatch),
                                        )
                                    })
                                    .child(
                                        self.wiki_editable_text(
                                            slot,
                                            Form::WikiFact(Some(index)),
                                            if fact.value.is_empty() {
                                                "Set color".to_owned()
                                            } else {
                                                fact.value.to_owned()
                                            },
                                            cx,
                                        )
                                        .flex_1()
                                        .min_w_0(),
                                    )
                            }
                            WikiPropertyKind::Tags => {
                                let tags = parse_tags_value(fact.value);
                                let label_el = if tags.is_empty() {
                                    div()
                                        .text_color(colors.fg_muted)
                                        .child("Set tags")
                                        .into_any_element()
                                } else {
                                    row()
                                        .flex_wrap()
                                        .gap_1()
                                        .children(tags.into_iter().map(|tag| {
                                            div()
                                                .px_1p5()
                                                .py_0p5()
                                                .rounded(corner_radius(cx))
                                                .bg(colors.sunken)
                                                .text_size(px(11.))
                                                .child(format!("#{tag}"))
                                        }))
                                        .into_any_element()
                                };
                                self.wiki_editable_text(
                                    slot,
                                    Form::WikiFact(Some(index)),
                                    label_el,
                                    cx,
                                )
                                .flex_1()
                                .min_w_0()
                            }
                            WikiPropertyKind::Range => {
                                let parsed = parse_range_value(fact.value, range_min, range_max);
                                let display_text = if fact.value.is_empty() {
                                    "Set value".to_owned()
                                } else if let Some(u) = unit {
                                    format!("{} {u}", fact.value)
                                } else {
                                    fact.value.to_owned()
                                };
                                let label_el = if let Some((_, _, _, ratio)) = parsed {
                                    column()
                                        .w_full()
                                        .gap_1()
                                        .child(div().text_size(px(12.)).child(display_text))
                                        .child(
                                            div()
                                                .w_full()
                                                .h(px(5.))
                                                .rounded_full()
                                                .bg(colors.sunken)
                                                .overflow_hidden()
                                                .child(
                                                    div()
                                                        .h_full()
                                                        .w(relative(ratio))
                                                        .bg(colors.accent),
                                                ),
                                        )
                                        .into_any_element()
                                } else {
                                    div().child(display_text).into_any_element()
                                };
                                self.wiki_editable_text(
                                    slot,
                                    Form::WikiFact(Some(index)),
                                    label_el,
                                    cx,
                                )
                                .flex_1()
                                .min_w_0()
                            }
                            WikiPropertyKind::Number => {
                                let display_text = if fact.value.is_empty() {
                                    "Set value".to_owned()
                                } else if let Some(u) = unit {
                                    format!("{} {u}", fact.value)
                                } else {
                                    fact.value.to_owned()
                                };
                                self.wiki_editable_text(
                                    slot,
                                    Form::WikiFact(Some(index)),
                                    display_text,
                                    cx,
                                )
                                .flex_1()
                                .min_w_0()
                            }
                            WikiPropertyKind::Text | WikiPropertyKind::Link => {
                                self.wiki_editable_text(
                                    slot,
                                    Form::WikiFact(Some(index)),
                                    if fact.value.is_empty() {
                                        "Set value".to_owned()
                                    } else {
                                        fact.value.to_owned()
                                    },
                                    cx,
                                )
                                .flex_1()
                                .min_w_0()
                            }
                        };
                        row()
                            .id(("wiki-fact", index))
                            .group("wiki-fact")
                            .items_start()
                            .gap_1()
                            .border_b_1()
                            .border_color(colors.border)
                            .py_1()
                            .child(
                                div()
                                    .w(px(82.))
                                    .flex_shrink_0()
                                    .text_color(colors.fg_muted)
                                    .child(fact.name.to_owned()),
                            )
                            .child(value_el.when_some(
                                target
                                    .as_ref()
                                    .filter(|_| self.mobile.is_some() && slot == 0),
                                |field, path| {
                                    field
                                        .relative()
                                        .child(self.wiki_hold_layer(path.clone(), cx))
                                },
                            ))
                            .children(target.map(|target| {
                                icon_button(
                                    ("fact-link", index),
                                    "Open linked item",
                                    IconName::ArrowUpRight,
                                    cx,
                                    move |view, window, cx| {
                                        let beside = window.modifiers().secondary(cx);
                                        let is_asset = view
                                            .vault
                                            .as_ref()
                                            .is_some_and(|v| v.assets.contains_key(&target));
                                        if is_asset {
                                            if let Some(file) = view
                                                .vault
                                                .as_ref()
                                                .and_then(|v| v.asset_file(&target))
                                            {
                                                let alt = display_name(&target);
                                                view.open_vault_image_preview(
                                                    slot, alt, file, window, cx,
                                                );
                                            }
                                            return;
                                        }
                                        let page = view
                                            .vault
                                            .as_ref()
                                            .and_then(|v| Self::page_for_path(v, &target));
                                        match page {
                                            Some(Page::Document(doc)) => {
                                                view.open_link(slot, doc, beside, window, cx)
                                            }
                                            Some(other) => {
                                                view.open_project_page(slot, other, beside, window, cx)
                                            }
                                            None => {}
                                        }
                                    },
                                )
                                .size(size)
                            }))
                            .child(
                                div()
                                    .opacity(if touch { 1. } else { 0. })
                                    .group_hover("wiki-fact", |style| style.opacity(1.))
                                    .child(
                                        icon_button(
                                            ("remove-fact", index),
                                            "Remove fact",
                                            IconName::X,
                                            cx,
                                            move |view, _, cx| {
                                                view.remove_wiki_field(slot, index, false, cx)
                                            },
                                        )
                                        .size(size),
                                    ),
                            )
                    }))
                    .child(self.wiki_add_field(slot, Form::WikiFact(None), "Add fact", cx)),
            )
    }

    pub(super) fn wiki_entry_header(
        &self,
        slot: usize,
        path: &Path,
        vault: &Vault,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let metadata = self.wiki_metadata(slot, path, vault, cx);
        let Some(image) = vault.wiki_cover(path) else {
            return metadata;
        };
        let cover_height = 320.;
        let heading_offset = 220.;
        let background = cx.theme().colors.sunken;
        let heading_background = background.alpha(0.9);
        let banner =
            div()
                .debug_selector(|| "wiki-entry-cover".into())
                .relative()
                .size_full()
                .overflow_hidden()
                .rounded(corner_radius(cx))
                .child(
                    img(image.clone())
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .rounded(corner_radius(cx)),
                )
                .child(
                    column()
                        .absolute()
                        .inset_0()
                        .child(div().h(relative(heading_offset / cover_height)).bg(
                            linear_gradient(
                                180.,
                                linear_color_stop(background.alpha(0.), 0.36),
                                linear_color_stop(heading_background, 1.),
                            ),
                        ))
                        .child(div().flex_1().bg(linear_gradient(
                            180.,
                            linear_color_stop(heading_background, 0.),
                            linear_color_stop(background, 1.),
                        ))),
                );
        div()
            .relative()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .max_h(px(cover_height))
                    .child(self.wiki_cover_controls(slot, path, image, banner, cx)),
            )
            .child(
                div()
                    .pt(px(heading_offset))
                    .child(metadata.relative().occlude()),
            )
    }

    pub(super) fn pick_wiki_cover(
        &mut self,
        slot: usize,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let expected = self
            .vault
            .as_ref()
            .and_then(|vault| vault.wiki_cover_path(&path));
        self.pick_image(
            "Choose a wiki cover image",
            window,
            cx,
            move |view, image, window, cx| {
                if let Some(slot) = view
                    .panes
                    .iter()
                    .position(|pane| pane.editors.contains_key(&path))
                {
                    ensure!(
                        view.save_pane(slot, cx),
                        "Save pending edits before changing the cover"
                    );
                }
                let target = path.clone();
                view.mutate_vault(
                    window,
                    cx,
                    move |vault| {
                        ensure!(
                            vault.wiki_cover_path(&target) == expected,
                            "The cover changed while the picker was open"
                        );
                        vault.set_wiki_cover(&target, image.format.extension(), &image.bytes)
                    },
                    move |view, (), window, cx| {
                        view.sync_renamed_editor(&path, cx);
                        if view.mobile.is_none()
                            && view.panes[slot].document() == Some(path.as_path())
                        {
                            view.focus_pane(slot, window, cx);
                        }
                    },
                );
                Ok(())
            },
        );
    }

    fn wiki_inline_input(
        &self,
        slot: usize,
        form: Form,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id("wiki-inline-field")
            .debug_selector(|| "wiki-inline-field".to_owned())
            .min_w_0()
            .child(self.form_input.clone())
            .on_mouse_down_out(cx.listener(move |view, _, window, cx| {
                if view.form == Some((slot, form))
                    && (form != Form::CategoryDescription
                        || view.save_category_description(slot, cx))
                {
                    view.close_form(window, cx);
                }
            }))
    }

    fn wiki_editable_text(
        &self,
        slot: usize,
        form: Form,
        label: impl IntoElement,
        cx: &Context<Self>,
    ) -> gpui::Div {
        if self.platform().inline_forms && self.form == Some((slot, form)) {
            return div()
                .w_full()
                .min_w_0()
                .when(matches!(form, Form::WikiAlias(Some(_))), |field| {
                    field.w(px(150.)).max_w_full()
                })
                .child(self.wiki_inline_input(slot, form, cx));
        }
        let direct_click =
            self.touch_ui() || matches!(form, Form::WikiFact(_) | Form::CategoryDescription);
        div().child(
            div()
                .id(format!("wiki-editable-{form:?}"))
                .when(self.touch_ui(), |field| field.min_h(px(44.)).py_2())
                .debug_selector(move || format!("wiki-editable-{form:?}"))
                .cursor_text()
                .child(label)
                .on_click(
                    cx.listener(move |view, event: &gpui::ClickEvent, window, cx| {
                        if direct_click || event.click_count() == 2 {
                            view.show_form(slot, form, window, cx);
                        }
                    }),
                ),
        )
    }

    fn wiki_add_field(
        &self,
        slot: usize,
        form: Form,
        label: &'static str,
        cx: &Context<Self>,
    ) -> gpui::Div {
        if self.platform().inline_forms && self.form == Some((slot, form)) {
            return div()
                .w_full()
                .min_w_0()
                .child(self.wiki_inline_input(slot, form, cx));
        }
        div().child(
            button(
                format!("wiki-add-{form:?}"),
                label,
                IconName::Plus,
                cx,
                move |view, window, cx| view.show_form(slot, form, window, cx),
            )
            .when(self.touch_ui(), |button| button.size(ControlSize::Lg)),
        )
    }
}

impl Workspace {
    pub(super) fn tab_wiki_block(
        input: &gpui::Entity<TextInput>,
        backwards: bool,
        cx: &mut Context<Self>,
    ) {
        use contwr::markdown::{markdown_tree, mdast::Node};

        let field = input.read(cx);
        let cursor = field.cursor();
        let tree = markdown_tree(field.text());
        let mut starts = tree
            .children()
            .into_iter()
            .flatten()
            .filter(|node| !matches!(node, Node::Definition(_) | Node::Html(_)))
            .map(|node| node.position().start);
        let next = if backwards {
            starts
                .rev()
                .filter(|start| *start <= cursor)
                .nth(1)
                .unwrap_or(0)
        } else {
            starts
                .find(|start| *start > cursor)
                .unwrap_or(field.text().len())
        };
        input.update(cx, |input, cx| input.select(next..next, cx));
    }
}

#[gpui::test]
fn wiki_cover_picker_persists_the_attachment_behind_the_entry_heading(
    cx: &mut gpui::TestAppContext,
) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    let image = source.path().join("cover.svg");
    let bytes = include_bytes!("../../stwdiu_colored.svg");
    std::fs::write(&image, bytes).unwrap();
    let mut vault = Vault::open(directory.path()).unwrap();
    let wiki = vault.create_wiki("World", "Places").unwrap();
    let page = vault.create_in(Kind::Wiki, &wiki, "Village").unwrap();
    vault
        .save(
            &page,
            "# Village\n\n*Tags: place*\n\n- **Population:** 12\n\nWiki body.\n".into(),
        )
        .unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(gpui::size(px(1100.), px(760.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, page.clone(), window, cx)
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    let button = app.debug_bounds("wiki-add-cover").unwrap();
    app.simulate_click(button.center(), gpui::Modifiers::default());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        Some(vec![image])
    });
    cx.run_until_parked();
    let cover = app.debug_bounds("wiki-entry-cover").unwrap();
    let heading = app.debug_bounds("wiki-entry-heading").unwrap();
    let body = app.debug_bounds("visual-markdown-editor").unwrap();
    assert!(cover.top() < heading.top() && cover.bottom() > heading.bottom());
    assert!(cover.bottom() < body.top());
    app.simulate_click(heading.center(), gpui::Modifiers::default());
    assert!(app.debug_bounds("image-preview").is_none());
    handle
        .update(cx, |view, window, cx| {
            let input = view.panes[0].editor().unwrap().input.clone();
            let end = input.read(cx).text().len();
            input.update(cx, |input, cx| {
                input.select(end..end, cx);
                input.insert("More prose.", window, cx);
            });
            assert!(view.save_pane(0, cx));
        })
        .unwrap();
    let reopened = Vault::open(directory.path()).unwrap();
    let entry = &reopened.entries[&page];
    assert_eq!(
        std::fs::read(reopened.wiki_cover(&page).unwrap()).unwrap(),
        bytes
    );
    assert_eq!(reopened.tags(&page), ["place"]);
    assert_eq!(wiki_facts(&entry.text)[0].value, "12");
    let body = reopened.editor_text(&page, &entry.text);
    assert!(body.contains("More prose."));
    assert!(!body.contains("twome:cover"));
}

#[gpui::test]
fn wiki_gdd_typed_properties_live_embeds_and_production_actions(
    cx: &mut gpui::TestAppContext,
) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    crate::vault::save_vault_modules(directory.path(), &crate::vault::VaultModules::game_dev())
        .unwrap();

    let mut vault = Vault::open(directory.path()).unwrap();
    let board = vault.create_moodboard(Path::new("Boards"), "Bosses").unwrap();
    let asset = vault
        .store_asset(
            None,
            Some("warden"),
            "svg",
            include_bytes!("../../stwdiu_colored.svg"),
        )
        .unwrap();
    let (mut mb, _) = vault.moodboards[&board].clone();
    mb.add_item(crate::moodboard::BoardItem {
        kind: crate::moodboard::BoardItemKind::Asset,
        path: Some(
            crate::vault::portable_path(&crate::vault::relative_path(&board, &asset)).into_owned(),
        ),
        caption: Some("Warden ref".into()),
        x: 40.0,
        y: 40.0,
        w: 220.0,
        h: 160.0,
        ..Default::default()
    });
    mb.add_item(crate::moodboard::BoardItem {
        kind: crate::moodboard::BoardItemKind::Swatch,
        color: Some("#d46a7e".into()),
        title: Some("Telegraph".into()),
        x: 300.0,
        y: 40.0,
        w: 140.0,
        h: 100.0,
        ..Default::default()
    });
    vault.save_moodboard(&board, mb).unwrap();

    let kanban = vault.create_kanban(Path::new("Kanban"), "Sprint").unwrap();
    let card_path = vault
        .create_kanban_card(
            &kanban,
            "backlog",
            crate::kanban::KanbanCard {
                meta: crate::kanban::KanbanCardMeta {
                    title: "Warden rig".into(),
                    priority: crate::kanban::CardPriority::High,
                    labels: vec!["combat".into()],
                    ..Default::default()
                },
                body: "- [ ] Animate idle\n".into(),
            },
        )
        .unwrap();

    let wiki = vault.create_wiki("GDD", "Game design").unwrap();
    let starter = crate::gdd::find_gdd_starter("enemy").unwrap();
    let enemies = vault
        .create_wiki_category_with_schema(&wiki, "Enemies", starter.category(""))
        .unwrap();
    let entry = vault
        .create_wiki_from_gdd_starter(&enemies, "Iron Warden", starter, "")
        .unwrap();
    let rel_asset = crate::vault::portable_path(&crate::vault::relative_path(&entry, &asset))
        .into_owned();
    let mut source = vault.entries[&entry].text.clone();
    source.push_str(&format!(
        "\n```moodboard\nBoards/Bosses\n```\n\n```kanban\nKanban/Sprint\nlabel = combat\n```\n\n```gallery\n![Warden]({rel_asset})\n```\n"
    ));
    vault.save(&entry, source).unwrap();

    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(gpui::size(px(1200.), px(2200.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, entry.clone(), window, cx)
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    cx.run_until_parked();

    let find_bounds = |app: &mut gpui::VisualTestContext, prefix: &str| {
        (0..40).find_map(|i| {
            let sel: &'static str = Box::leak(format!("{prefix}{i}").into_boxed_str());
            app.debug_bounds(sel)
        })
    };

    // Toggle typed `Boss` property in the infobox.
    let boss_index = wiki_facts(&vault.entries[&entry].text)
        .iter()
        .position(|fact| fact.name == "Boss")
        .unwrap();
    let toggle_sel: &'static str =
        Box::leak(format!("wiki-fact-toggle-{boss_index}").into_boxed_str());
    let toggle_bounds = app.debug_bounds(toggle_sel).unwrap();
    app.simulate_click(toggle_bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    let updated_entry = Vault::open(directory.path()).unwrap().entries[&entry]
        .text
        .clone();
    let boss_fact = wiki_facts(&updated_entry)
        .into_iter()
        .find(|f| f.name == "Boss")
        .unwrap()
        .value
        .to_owned();
    assert_eq!(boss_fact, "true");

    // Verify all four live embeds render.
    assert!(find_bounds(&mut app, "embed-moodboard-").is_some());
    assert!(find_bounds(&mut app, "embed-kanban-").is_some());
    assert!(find_bounds(&mut app, "embed-gallery-").is_some());
    assert!(find_bounds(&mut app, "embed-swatches-").is_some());

    // Toggle the live Kanban checklist checkbox without revealing raw markdown.
    let check_bounds = (0..40)
        .find_map(|i| {
            let sel: &'static str =
                Box::leak(format!("embed-kanban-check-{i}-0-0").into_boxed_str());
            app.debug_bounds(sel)
        })
        .expect("embedded kanban checklist checkbox");
    app.simulate_click(check_bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    let updated_card = Vault::open(directory.path()).unwrap().entries[&card_path]
        .text
        .clone();
    assert!(updated_card.contains("- [x] Animate idle"));
    assert!(find_bounds(&mut app, "embed-kanban-").is_some());

    // Cross-surface quick actions create a linked task and pin the wiki doc to the moodboard.
    let task_btn = app.debug_bounds("wiki-create-task").unwrap();
    app.simulate_click(task_btn.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    let pin_btn = app.debug_bounds("wiki-pin-board").unwrap();
    app.simulate_click(pin_btn.center(), gpui::Modifiers::default());
    cx.run_until_parked();

    let reopened = Vault::open(directory.path()).unwrap();
    let refs = reopened.incoming_refs(&entry);
    assert!(
        refs.iter()
            .any(|r| matches!(r, crate::vault::RefSource::KanbanCard(_))),
        "expected linked kanban card ref, got {refs:?}"
    );
    assert!(
        refs.contains(&crate::vault::RefSource::Moodboard(board)),
        "expected moodboard ref, got {refs:?}"
    );
}
