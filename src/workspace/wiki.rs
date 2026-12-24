use stwdiu_ui::search::match_rank;
use stwdiu_ui::theme::corner_radius;
use stwdiu_ui::controls::IconButton;
use stwdiu_ui::controls::Field;
use stwdiu_ui::layout::column;
use stwdiu_ui::layout::icon;
use stwdiu_ui::layout::row;
use stwdiu_ui::layout::small_label;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, ensure};

use stwdiu_ui::controls::{Button, ScrollArea, TextInput};
use stwdiu_ui::icons::IconName;
use stwdiu_ui::theme::{ActiveTheme, ControlSize};
use gpui::{
    AnyElement, Context, IntoElement, MouseButton, ObjectFit, ParentElement, SharedString, Styled,
    Window, div, img, linear_color_stop, linear_gradient, prelude::*, px, relative,
};

use crate::{
    templates::{self, DEFAULT_STYLE},
};

use super::{
    Form, Page, Workspace,
    markdown_view::ReadingMode,
    view::{button, display_name, icon_button},
};
use crate::vault::{Kind, Vault, wiki_fact_name, wiki_facts, wiki_root};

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
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(small_label("Facts for entries here", colors.fg_muted))
                    .children(category.facts.into_iter().enumerate().map(|(index, fact)| {
                        let folder = here.clone();
                        row()
                            .gap_1()
                            .px_2()
                            .rounded(corner_radius(cx))
                            .bg(colors.surface)
                            .child(fact)
                            .child(icon_button(
                                ("remove-category-fact", index),
                                "Remove default fact",
                                IconName::X,
                                cx,
                                move |view, window, cx| {
                                    view.remove_category_fact(&folder, index, window, cx)
                                },
                            ))
                    }))
                    .child(self.wiki_add_field(slot, Form::CategoryFact, "Add fact", cx)),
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
                    .facts
                    .iter()
                    .any(|fact| fact.eq_ignore_ascii_case(name)),
                "That fact already exists"
            );
            category.facts.push(name.to_owned());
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
            self.mutate_vault(
                window,
                cx,
                move |vault| {
                    let mut category = vault.wiki_category(&folder).cloned().unwrap_or_default();
                    let word_delta = Self::edit_category(&mut category, form, &input)?;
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

    pub(super) fn remove_category_fact(
        &mut self,
        folder: &Path,
        index: usize,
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
        if index < category.facts.len() {
            category.facts.remove(index);
            let folder = folder.to_owned();
            self.mutate_vault(
                window,
                cx,
                move |vault| vault.save_wiki_category(&folder, category),
                |_, (), _, cx| cx.notify(),
            );
        }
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
                        let path = path.to_owned();
                        div()
                            .self_start()
                            .debug_selector(|| "wiki-add-cover".into())
                            .child(button(
                                "wiki-cover-picker",
                                label,
                                IconName::Image,
                                cx,
                                move |view, window, cx| {
                                    view.pick_wiki_cover(slot, path.clone(), window, cx)
                                },
                            ))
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
                        let target = vault.wiki_fact_target(path, fact.value);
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
                            .child(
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
                                .when_some(
                                    target
                                        .as_ref()
                                        .filter(|_| self.mobile.is_some() && slot == 0),
                                    |field, path| {
                                        field
                                            .relative()
                                            .child(self.wiki_hold_layer(path.clone(), cx))
                                    },
                                ),
                            )
                            .children(target.map(|target| {
                                icon_button(
                                    ("fact-link", index),
                                    "Open linked wiki entry",
                                    IconName::ArrowUpRight,
                                    cx,
                                    move |view, window, cx| {
                                        view.open_link(
                                            slot,
                                            target.clone(),
                                            window.modifiers().secondary(cx),
                                            window,
                                            cx,
                                        )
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
        use stwdiu_ui::markdown::{markdown_tree, mdast::Node};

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
    cx.update(stwdiu_ui::init_for_tests);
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
