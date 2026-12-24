use stwdiu_ui::search::match_rank;
use stwdiu_ui::theme::corner_radius;
use stwdiu_ui::controls::IconButton;
use stwdiu_ui::overlays::Tooltip;
use stwdiu_ui::controls::Field;
use stwdiu_ui::layout::column;
use stwdiu_ui::layout::icon;
use stwdiu_ui::layout::row;
use stwdiu_ui::layout::small_label;
use std::path::PathBuf;

use stwdiu_ui::controls::Scrollbar;
use stwdiu_ui::icons::IconName;
use stwdiu_ui::primitives::FocusScope;
use stwdiu_ui::theme::{ActiveTheme, ControlSize};
use gpui::{
    App, ClickEvent, Context, Div, DragMoveEvent, FontWeight, IntoElement, Keystroke, MouseButton,
    Role, Window, canvas, div, prelude::*, px,
};

use super::{
    ChapterDropPreview, Form, Workspace,
    context_menu::Action,
    home::format_count,
    mobile::drag::{TouchDragItem, TouchDropTarget},
    outline_view::DragLabel,
    view::{button, icon_button},
};
use crate::{
    outline::Outline,
    vault::{Chapter, word_count},
};

pub(super) const ROW: f32 = 37.;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ChapterButtons {
    Empty,
    Panel,
    Bottom,
}

struct ChapterDrag {
    slot: usize,
    book: PathBuf,
    index: usize,
    title: String,
}

struct Choice {
    label: String,
    path: Option<PathBuf>,
    outline_row: Option<usize>,
}

// Filtering changes only the presentation. Jumps and edits always use the
// chapter's position in the manuscript, even for duplicate chapter titles.
fn matches(chapters: &[Chapter], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return (0..chapters.len()).collect();
    }
    let number = query.parse::<usize>().ok();
    let mut ranked = chapters
        .iter()
        .enumerate()
        .filter_map(|(index, chapter)| {
            if number == Some(index + 1) {
                Some((None, index))
            } else {
                match_rank(&chapter.title, &query).map(|rank| (Some(rank), index))
            }
        })
        .collect::<Vec<_>>();
    ranked.sort_unstable();
    ranked.into_iter().map(|(_, index)| index).collect()
}

fn chapter_moves(
    index: usize,
    count: usize,
) -> impl Iterator<Item = (&'static str, IconName, usize)> {
    [
        ("Move chapter up", IconName::ArrowUp, index.checked_sub(1)),
        (
            "Move chapter down",
            IconName::ArrowDown,
            (index + 1 < count).then_some(index + 1),
        ),
    ]
    .into_iter()
    .filter_map(|(label, icon, to)| Some((label, icon, to?)))
}

impl Workspace {
    pub(super) fn back_to_chapters(
        &mut self,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_form(window, cx);
        self.pin_chapters(slot, cx);
    }

    fn chapter_choices(&self, slot: usize, form: Form, cx: &App) -> Vec<Choice> {
        let vault = self.vault.as_ref().unwrap();
        if matches!(form, Form::AssignOutlineRow(_)) {
            let mut rows = vec![Choice {
                label: "Clear outline row".into(),
                path: None,
                outline_row: None,
            }];
            if let Some(path) = self.panes[slot]
                .document()
                .and_then(|book| vault.outline(book))
            {
                let outline = Outline::read(vault, &path);
                let source = &vault.entries[&path].text;
                for (index, number) in outline.numbering().into_iter().enumerate() {
                    let mut title = outline.title(index, source);
                    if title.is_empty()
                        && let Some(chapter) = outline.rows[index].chapters.first()
                    {
                        title = vault.entries[chapter].title.clone();
                    }
                    rows.push(Choice {
                        label: format!("{number}. {title}"),
                        path: None,
                        outline_row: Some(index),
                    });
                }
            }
            return rows;
        }
        self.link_options(slot, form, self.form_input.read(cx).text())
            .into_iter()
            .map(|path| Choice {
                label: vault.entries[&path].title.clone(),
                path: Some(path),
                outline_row: None,
            })
            .collect()
    }

    fn choose_chapter_target(
        &mut self,
        slot: usize,
        form: Form,
        choice: &Choice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(path) = &choice.path {
            self.choose_link(slot, form, path.clone(), window, cx);
        } else if let Form::AssignOutlineRow(chapter) = form
            && self.flush(cx)
        {
            let book = self.panes[slot].document().unwrap().to_owned();
            let row = choice.outline_row;
            self.mutate_vault(
                window,
                cx,
                move |vault| vault.assign_outline_row(&book, chapter, row),
                move |view, (), window, cx| {
                    if view.mobile.is_none() {
                        view.back_to_chapters(slot, window, cx);
                    }
                },
            );
        }
    }

    pub(super) fn chapter_key(
        &mut self,
        slot: usize,
        form: Form,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if key.modifiers.modified()
            || !matches!(key.key.as_str(), "up" | "down" | "enter")
            || form == Form::NewChapter
            || !(self.form_input.read(cx).focus().is_focused(window)
                || matches!(form, Form::AssignOutlineRow(_)) && self.focus.is_focused(window))
        {
            return false;
        }
        let selected = self.panes[slot].manuscript_panel.selected;
        let count = if form == Form::Contents {
            let chapters = self
                .vault
                .as_ref()
                .unwrap()
                .chapters(self.panes[slot].document().unwrap());
            let found = matches(&chapters, self.form_input.read(cx).text());
            if key.key == "enter"
                && let Some(&index) = found.get(selected)
            {
                self.jump_to_chapter(slot, index, chapters[index].path.clone(), window, cx);
            }
            found.len()
        } else {
            let choices = self.chapter_choices(slot, form, cx);
            if key.key == "enter"
                && let Some(choice) = choices.get(selected)
            {
                self.choose_chapter_target(slot, form, choice, window, cx);
            }
            choices.len()
        };
        if key.key != "enter" && count > 0 {
            let step = if key.key == "up" { count - 1 } else { 1 };
            self.panes[slot]
                .manuscript_panel
                .select((selected + step) % count);
            cx.notify();
        }
        true
    }

    fn jump_to_chapter(
        &mut self,
        slot: usize,
        index: usize,
        path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(path) = path {
            let switching = self.panes[slot].selected_editor.as_ref() != Some(&path);
            self.close_chapters(slot, window, cx);
            self.start_editor(slot, path, None, window, cx);
            if switching && self.mobile.is_none() {
                self.center_caret(slot);
            }
        } else {
            self.pin_chapters(slot, cx);
            self.show_form(slot, Form::RelinkChapter(index), window, cx);
        }
    }

    fn chapter_menu(
        &mut self,
        slot: usize,
        index: usize,
        at: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pin_chapters(slot, cx);
        let book = self.panes[slot].document().unwrap();
        let vault = self.vault.as_ref().unwrap();
        let chapters = vault.chapters(book);
        let Some(chapter) = chapters.get(index) else {
            return;
        };
        let mut actions = Vec::new();
        if let Some(path) = &chapter.path {
            let open = path.clone();
            let rename = path.clone();
            actions.push(Action::new(
                "Open chapter",
                IconName::FileText,
                move |view, window, cx| {
                    view.jump_to_chapter(slot, index, Some(open.clone()), window, cx);
                },
            ));
            actions.push(Action::new(
                "Rename title",
                IconName::PenLine,
                move |view, window, cx| {
                    if let Some(title) = view
                        .vault
                        .as_ref()
                        .and_then(|vault| vault.entries.get(&rename))
                        .map(|entry| entry.title.clone())
                    {
                        if view.mobile.is_none() {
                            view.jump_to_chapter(slot, index, Some(rename.clone()), window, cx);
                        }
                        view.show_document_rename(slot, rename.clone(), &title, window, cx);
                    }
                },
            ));
        } else {
            actions.push(Action::new(
                "Replace missing chapter link",
                IconName::Link,
                move |view, window, cx| {
                    view.show_form(slot, Form::RelinkChapter(index), window, cx);
                },
            ));
        }
        if !vault.is_export(book) {
            if vault.outline(book).is_some() {
                actions.push(Action::new(
                    "Assign outline row",
                    IconName::List,
                    move |view, window, cx| {
                        view.show_form(slot, Form::AssignOutlineRow(index), window, cx);
                    },
                ));
            }
            for (label, glyph, destination) in chapter_moves(index, chapters.len()) {
                actions.push(Action::new(label, glyph, move |view, window, cx| {
                    view.reorder_chapter(slot, index, destination, window, cx);
                }));
            }
        }
        if let Some(path) = &chapter.path {
            actions.extend(self.path_context_actions(path));
        }
        self.open_actions_at(at, window, actions, cx);
    }

    fn manuscript_menu(
        &mut self,
        slot: usize,
        at: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pin_chapters(slot, cx);
        let book = self.panes[slot].document().unwrap().to_owned();
        let vault = self.vault.as_ref().unwrap();
        let mut actions = vec![];
        if vault.is_export(&book) {
            actions.push(Action::new(
                "Convert to links",
                IconName::Link,
                move |view, window, cx| {
                    view.hide_chapters(slot, cx);
                    view.show_form(slot, Form::ConvertExport, window, cx);
                },
            ));
        } else {
            if self.manuscript_editor(slot).is_some() {
                actions.push(Action::new(
                    "Split chapter at caret",
                    IconName::FilePlus,
                    move |view, window, cx| {
                        view.hide_chapters(slot, cx);
                        view.split_current_chapter(slot, window, cx);
                    },
                ));
            }
            actions.push(Action::new(
                "Link outline",
                IconName::List,
                move |view, window, cx| {
                    view.show_form(slot, Form::LinkOutline, window, cx);
                },
            ));
            actions.push(Action::new(
                "Edit manuscript source",
                IconName::PenLine,
                move |view, window, cx| {
                    view.hide_chapters(slot, cx);
                    view.start_editor(slot, book.clone(), None, window, cx);
                },
            ));
        }
        self.open_actions_at(at, window, actions, cx);
    }

    pub(super) fn chapter_navigator(
        &self,
        slot: usize,
        chapters: &[Chapter],
        outlines: Vec<PathBuf>,
        width: f32,
        writable: bool,
        cx: &Context<Self>,
    ) -> Div {
        let colors = &cx.theme().colors;
        let touch = self.touch_ui();
        let size = if touch {
            ControlSize::Lg
        } else {
            ControlSize::Sm
        };
        let state = &self.panes[slot].manuscript_panel;
        let form = self.visible_chapter_form(slot);
        let list = form.is_none() || form == Some(Form::Contents);
        let title = match form {
            Some(Form::NewChapter) => "New chapter",
            Some(Form::Attach(_)) => "Attach a file",
            Some(Form::LinkOutline) => "Link outline",
            Some(Form::RelinkChapter(_)) => "Replace link",
            Some(Form::AssignOutlineRow(_)) => "Outline row",
            _ => "Chapters",
        };
        let header = row()
            .h(px(if touch { 54. } else { 42. }))
            .flex_none()
            .px_1()
            .gap_1()
            .when(!list, |bar| {
                bar.child(icon_button(
                    ("back-to-chapters", slot),
                    "Back to chapters",
                    IconName::ArrowLeft,
                    cx,
                    move |view, window, cx| view.back_to_chapters(slot, window, cx),
                ))
            })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .pl_1()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .when(list && width > 222., |bar| {
                bar.child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.fg_muted)
                        .child(chapters.len().to_string()),
                )
            })
            .child(div().flex_1())
            .when(form.is_none(), |bar| {
                bar.child(
                    div()
                        .debug_selector(move || format!("find-chapter-{slot}"))
                        .child(
                            icon_button(
                                ("find-chapter", slot),
                                self.action_hint(&crate::actions::Action::Chapters, "Find a chapter"),
                                IconName::Search,
                                cx,
                                move |view, window, cx| {
                                    view.show_form(slot, Form::Contents, window, cx)
                                },
                            )
                            .size(size),
                        ),
                )
            })
            .when(form.is_none() && !touch, |bar| {
                bar.child(
                    div()
                        .debug_selector(move || format!("manuscript-actions-{slot}"))
                        .child(
                            IconButton::new(("manuscript-actions", slot), IconName::Ellipsis)
                                .size(ControlSize::Sm)
                                .tooltip("Manuscript actions")
                                .on_click(cx.listener(
                                    move |view, event: &ClickEvent, window, cx| {
                                        view.manuscript_menu(slot, event.position(), window, cx)
                                    },
                                )),
                        ),
                )
            })
            .child(
                icon_button(
                    ("close-chapters", slot),
                    "Close chapters",
                    IconName::X,
                    cx,
                    move |view, window, cx| view.close_chapters(slot, window, cx),
                )
                .size(size),
            );
        let body = column()
            .debug_selector(move || format!("document-panel-{slot}"))
            .when(touch, |body| body.flex_1())
            .px_3()
            .pb_1()
            .when(
                !writable || !list && form != Some(Form::NewChapter),
                |body| body.pb_3(),
            )
            .min_h_0()
            .child(header)
            .when_some(
                form.filter(|f| *f != Form::NewChapter)
                    .and(self.form_error.as_ref()),
                |body, error| {
                    body.child(
                        div()
                            .px_2()
                            .text_size(px(12.))
                            .text_color(colors.danger)
                            .child(error.clone()),
                    )
                },
            );
        if form == Some(Form::NewChapter) {
            return body.child(self.new_chapter_view(slot, cx));
        }
        let body = body.when(
            form.is_some() && !matches!(form, Some(Form::AssignOutlineRow(_))),
            |body| {
                body.child(
                    div()
                        .px_1()
                        .pb_2()
                        .child(Field::new(&self.form_input).compact().clearable()),
                )
            },
        );
        let rows = column()
            .id(("chapter-list", slot))
            .debug_selector(move || format!("chapter-list-{slot}"))
            .when_else(
                touch,
                |rows| rows.flex_1(),
                |rows| rows.max_h(px(ROW * 10.)),
            )
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&state.scroll);
        let scrollable = |rows: gpui::Stateful<Div>| {
            column()
                .when(touch, |body| body.flex_1())
                .relative()
                .min_h_0()
                .mr(-px(10.))
                .pr(px(10.))
                .child(rows)
                .child(
                    Scrollbar::new(
                        ("chapter-scrollbar", slot),
                        &state.scroll,
                        gpui::Axis::Vertical,
                    )
                    .presence(0.55),
                )
        };
        if let Some(form) = form
            && !list
        {
            let choices = self.chapter_choices(slot, form, cx);
            let rows = rows
                .when(choices.is_empty(), |rows| {
                    rows.child(small_label("No matching files", colors.fg_muted).p_2())
                })
                .children(choices.into_iter().enumerate().map(|(index, choice)| {
                    let selector = choice.path.as_ref().map_or_else(
                        || format!("assign-row/{:?}", choice.outline_row),
                        |path| format!("picker/{}", crate::vault::portable_path(path)),
                    );
                    column()
                        .id(("chapter-choice", index))
                        .debug_selector(move || selector.clone())
                        .rounded(corner_radius(cx))
                        .px_2()
                        .py_1p5()
                        .flex_none()
                        .role(Role::Button)
                        .tab_index(0)
                        .cursor_pointer()
                        .when(index == state.selected, |line| line.bg(colors.active))
                        .focus_visible(|style| style.bg(colors.active))
                        .hover(|style| style.bg(colors.hover))
                        .child(div().truncate().child(choice.label.clone()))
                        .when_some(choice.path.as_ref(), |line, path| {
                            line.child(
                                div()
                                    .truncate()
                                    .text_size(px(11.))
                                    .text_color(colors.fg_muted)
                                    .child(path.display().to_string()),
                            )
                        })
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.choose_chapter_target(slot, form, &choice, window, cx)
                        }))
                }));
            return body.child(scrollable(rows));
        }
        let query = if form.is_some() {
            self.form_input.read(cx).text()
        } else {
            ""
        };
        let found = matches(chapters, query);
        let reorder =
            (writable && query.is_empty() && chapters.len() > 1).then_some(chapters.len());
        let book_path = self.panes[slot].document();
        let chapter_preview = self.chapter_drop.as_ref().filter(|p| {
            reorder.is_some()
                && p.slot == slot
                && book_path == Some(p.book.as_path())
                && p.from != p.to
                && p.to < chapters.len()
        });
        if chapter_preview.is_none() {
            *self.chapter_ghost_bounds.borrow_mut() = None;
        }
        let mut chapter_elements: Vec<gpui::AnyElement> = Vec::with_capacity(found.len() + 1);
        for (position, index) in found.into_iter().enumerate() {
            if let Some(preview) = chapter_preview
                && preview.to == index
                && preview.from > preview.to
            {
                chapter_elements.push(self.chapter_ghost_row(preview, touch, cx));
            }
            chapter_elements.push(
                self.chapter_row(
                    slot,
                    index,
                    &chapters[index],
                    reorder,
                    (form.is_some() || touch) && position == state.selected,
                    cx,
                )
                .into_any_element(),
            );
            if let Some(preview) = chapter_preview
                && preview.to == index
                && preview.from < preview.to
            {
                chapter_elements.push(self.chapter_ghost_row(preview, touch, cx));
            }
        }
        let rows = rows
            .when(chapter_elements.is_empty(), |rows| {
                rows.child(
                    small_label(
                        if chapters.is_empty() {
                            "No chapters yet"
                        } else {
                            "No matching chapters"
                        },
                        colors.fg_muted,
                    )
                    .p_2(),
                )
            })
            .children(chapter_elements)
            .children(
                outlines
                    .into_iter()
                    .filter(|_| form.is_none())
                    .map(|outline| {
                        self.document_row(slot, &outline, "book-outline", cx)
                            .when(touch, |row| row.min_h(px(48.)))
                            .flex_none()
                            .rounded(corner_radius(cx))
                    }),
            );
        let buttons = writable && (!touch || (form.is_none() && self.can_attach_chapter(slot)));
        body.child(scrollable(rows)).when(buttons, |body| {
            body.child(self.chapter_buttons(slot, ChapterButtons::Panel, cx))
        })
    }

    pub(super) fn chapter_buttons(
        &self,
        slot: usize,
        placement: ChapterButtons,
        cx: &Context<Self>,
    ) -> Div {
        use ChapterButtons::*;
        let empty = placement == Empty;
        let attach = if empty {
            "Add existing file"
        } else {
            "Attach file"
        };
        let buttons = [
            (
                "new-chapter",
                "New chapter",
                IconName::Plus,
                Form::NewChapter,
            ),
            ("add-file", attach, IconName::Link, Form::Attach(None)),
        ];
        row()
            .flex_none()
            .flex_wrap()
            .when_else(
                empty,
                |line| line.gap_2(),
                |line| line.justify_between().py_2(),
            )
            .children(buttons.into_iter().map(|(id, label, glyph, form)| {
                let selector = match placement {
                    Empty if form == Form::NewChapter => "first-chapter".into(),
                    Empty => "first-draft".into(),
                    Panel => format!("chapter-panel-{id}"),
                    Bottom => format!("manuscript-{id}"),
                };
                let action = button((id, slot), label, glyph, cx, move |view, window, cx| {
                    if placement == Panel && view.mobile.is_none() {
                        view.pin_chapters(slot, cx);
                    }
                    view.show_form(slot, form, window, cx);
                })
                .when(empty || self.touch_ui(), |button| {
                    button.size(ControlSize::Lg)
                })
                .when(empty && form == Form::NewChapter, |button| button.primary());
                div().debug_selector(move || selector).child(action)
            }))
    }

    fn new_chapter_view(&self, slot: usize, cx: &Context<Self>) -> impl IntoElement + use<> {
        column()
            .id(("new-chapter-form", slot))
            .debug_selector(move || format!("new-chapter-form-{slot}"))
            .min_h_0()
            .overflow_y_scroll()
            .pb_4()
            .px_1()
            .child({
                let body = self.creation_body(Form::NewChapter, true, cx);
                if let Some(focus) = &self.creation_fields.focus {
                    FocusScope::new(focus).trap().child(body).into_any_element()
                } else {
                    body.into_any_element()
                }
            })
    }

    pub(super) fn preview_chapter_drop(
        &mut self,
        slot: usize,
        book: &std::path::Path,
        from: usize,
        to: usize,
        title: String,
        cx: &mut Context<Self>,
    ) {
        if from == to {
            return;
        }
        let next = ChapterDropPreview {
            slot,
            book: book.to_owned(),
            from,
            to,
            title,
        };
        if self.chapter_drop.as_ref() != Some(&next) {
            self.chapter_drop = Some(next);
            cx.notify();
        }
    }

    pub(super) fn clear_chapter_drop(&mut self, cx: &mut Context<Self>) {
        *self.chapter_ghost_bounds.borrow_mut() = None;
        if self.chapter_drop.take().is_some() {
            cx.notify();
        }
    }

    fn chapter_ghost_row(
        &self,
        preview: &ChapterDropPreview,
        touch: bool,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let colors = &cx.theme().colors;
        let ghost_bounds = self.chapter_ghost_bounds.clone();
        let slot = preview.slot;
        let book = preview.book.clone();
        let to = preview.to;
        row()
            .id("chapter-drop-ghost")
            .debug_selector(|| "chapter-drop-ghost".into())
            .relative()
            .h(px(if touch { 54. } else { ROW }))
            .flex_none()
            .gap_2()
            .px_2()
            .rounded(corner_radius(cx))
            .bg(colors.accent.opacity(0.16))
            .on_drop(cx.listener(move |view, drag: &ChapterDrag, window, cx| {
                view.clear_chapter_drop(cx);
                if drag.slot == slot
                    && drag.index != to
                    && view.panes[slot].document() == Some(book.as_path())
                {
                    view.reorder_chapter(slot, drag.index, to, window, cx);
                }
            }))
            .child(
                div()
                    .w(px(3.))
                    .h(px(if touch { 24. } else { 18. }))
                    .rounded_full()
                    .bg(colors.accent)
                    .flex_none(),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.accent)
                    .child(format!("{:02}", to + 1)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.fg.opacity(0.88))
                    .child(preview.title.clone()),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), _, _| {
                        *ghost_bounds.borrow_mut() = Some(bounds);
                    },
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element()
    }

    fn chapter_row(
        &self,
        slot: usize,
        index: usize,
        chapter: &Chapter,
        order: Option<usize>,
        highlighted: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let colors = &cx.theme().colors;
        let pane = &self.panes[slot];
        let touch = self.touch_ui();
        let reorder = order.is_some();
        let current = chapter.path.is_some() && chapter.path == pane.selected_editor;
        let missing = chapter.path.is_none();
        let path = chapter.path.clone();
        let book = pane.document().unwrap().to_owned();
        let touch_item = TouchDragItem::Chapter {
            slot,
            book: book.clone(),
            index,
            title: chapter.title.clone(),
        };
        let touch_drop = TouchDropTarget::ChapterRow {
            slot,
            book: book.clone(),
            index,
        };
        let dragging = reorder
            && (self.chapter_drop.as_ref().is_some_and(|p| {
                p.slot == slot && p.book == book && p.from == index
            }) || (touch
                && self.is_touch_dragging(|item| {
                    matches!(
                        item,
                        TouchDragItem::Chapter {
                            slot: s,
                            book: b,
                            index: i,
                            ..
                        } if *s == slot && *b == book && *i == index
                    )
                })));
        let list_scroll = pane.manuscript_panel.scroll.clone();
        let words = chapter.path.as_ref().map(|path| {
            let entry = &self.vault.as_ref().unwrap().entries[path];
            let editor = pane
                .editors
                .get(path)
                .or_else(|| self.other_editor(slot, path));
            if let Some(editor) = editor
                && editor.dirty(cx)
            {
                word_count(path, &entry.title, editor.input.read(cx).text())
            } else {
                entry.draft_words
            }
        });
        let number = div()
            .text_size(px(12.))
            .text_color(if current {
                colors.accent
            } else {
                colors.fg_muted
            })
            .when(reorder && !touch, |num| {
                num.group_hover("chapter-row", |style| style.opacity(0.))
            })
            .child(format!("{:02}", index + 1));
        let grip = if touch {
            row()
                .flex_none()
                .h_full()
                .gap_1()
                .when(reorder, |grip| {
                    grip.child(
                        row()
                            .id(("chapter-grip", index))
                            .debug_selector(move || format!("manuscript-chapter-grip-{slot}-{index}"))
                            .relative()
                            .w(px(32.))
                            .h_full()
                            .justify_center()
                            .opacity(0.75)
                            .children(self.touch_drag_source(
                                touch_item.clone(),
                                true,
                                list_scroll.clone(),
                            ))
                            .child(icon(IconName::GripVertical, colors.fg_muted)),
                    )
                })
                .child(row().w(px(22.)).justify_center().child(number))
        } else {
            row()
                .relative()
                .w(px(25.))
                .h_full()
                .justify_center()
                .flex_none()
                .child(number)
                .when(reorder, |grip| {
                    let drag = ChapterDrag {
                        slot,
                        book: book.clone(),
                        index,
                        title: chapter.title.clone(),
                    };
                    grip.child(
                        row()
                            .id(("chapter-grip", index))
                            .debug_selector(move || {
                                format!("manuscript-chapter-grip-{slot}-{index}")
                            })
                            .absolute()
                            .inset_0()
                            .justify_center()
                            .opacity(0.)
                            .group_hover("chapter-row", |style| style.opacity(1.))
                            .cursor(gpui::CursorStyle::OpenHand)
                            .tooltip(Tooltip::text("Drag to reorder"))
                            .on_drag(drag, |drag, _, _, cx| {
                                cx.new(|_| DragLabel(drag.title.clone()))
                            })
                            .child(icon(IconName::GripVertical, colors.fg_muted)),
                    )
                })
        };
        let jump = row()
            .id(("jump-to-manuscript-chapter", index))
            .debug_selector(move || format!("jump-to-manuscript-chapter-{slot}-{index}"))
            .role(Role::Button)
            .aria_label(chapter.title.clone())
            .when(touch, |item| item.flex_col().items_start().justify_center())
            .tab_index(0)
            .focus_visible(|style| style.bg(colors.active))
            .h_full()
            .flex_1()
            .min_w_0()
            .pl_1()
            .cursor_pointer()
            .when(!touch, |item| {
                item.tooltip(Tooltip::text(match words {
                    Some(words) => format!(
                        "{} · {} {}",
                        chapter.title,
                        format_count(words as u64),
                        if words == 1 { "word" } else { "words" }
                    ),
                    None => format!("{} · Missing file · Replace link", chapter.title),
                }))
            })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(if missing {
                        colors.danger
                    } else if current {
                        colors.accent
                    } else {
                        colors.fg
                    })
                    .when(current, |title| title.font_weight(FontWeight::SEMIBOLD))
                    .child(chapter.title.clone()),
            )
            .when(touch, |item| {
                let detail = words.map_or_else(|| "Missing file".into(), super::home::word_count);
                item.child(small_label(detail, colors.fg_muted))
            })
            .on_click(cx.listener(move |view, _, window, cx| {
                view.jump_to_chapter(slot, index, path.clone(), window, cx)
            }));
        let more =
            row()
                .relative()
                .w(px(40.))
                .h_full()
                .flex_none()
                .justify_end()
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(if missing {
                            colors.danger
                        } else {
                            colors.fg_muted
                        })
                        .group_hover("chapter-row", |style| style.opacity(0.))
                        .child(words.map_or_else(
                            || "Relink".to_owned(),
                            |words| format_count(words as u64),
                        )),
                )
                .child(
                    row()
                        .id(("chapter-more", index))
                        .debug_selector(move || format!("chapter-actions-{slot}-{index}"))
                        .role(Role::Button)
                        .aria_label(format!("Actions for {}", chapter.title))
                        .tab_index(0)
                        .absolute()
                        .inset_0()
                        .justify_end()
                        .pr_1()
                        .cursor_pointer()
                        .opacity(0.)
                        .group_hover("chapter-row", |style| style.opacity(1.))
                        .focus_visible(|style| style.opacity(1.).bg(colors.active))
                        .tooltip(Tooltip::text("Chapter actions"))
                        .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                            view.chapter_menu(slot, index, event.position(), window, cx)
                        }))
                        .child(icon(IconName::Ellipsis, colors.fg)),
                );
        row()
            .id(("chapter-row", index))
            .relative()
            .group("chapter-row")
            .debug_selector(move || format!("manuscript-panel-chapter-{slot}-{index}"))
            .h(px(if touch { 54. } else { ROW }))
            .flex_none()
            .gap_1()
            .px_1p5()
            .rounded(corner_radius(cx))
            .when(current, |line| line.bg(colors.accent.opacity(0.11)))
            .when(highlighted, |line| line.bg(colors.active))
            .when(dragging, |line| line.opacity(0.3))
            .when(touch && reorder, |line| {
                line.children(self.touch_drag_source(touch_item, false, list_scroll))
                    .children(self.touch_drop_target(touch_drop))
            })
            .hover(|style| style.bg(colors.hover))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |view, event: &gpui::MouseDownEvent, window, cx| {
                    if !touch {
                        view.chapter_menu(slot, index, event.position, window, cx);
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }),
            )
            .when(reorder, |line| {
                let move_book = book.clone();
                line.on_drag_move::<ChapterDrag>(cx.listener(
                    move |view, event: &DragMoveEvent<ChapterDrag>, _, cx| {
                        if !event.bounds.contains(&event.event.position) {
                            return;
                        }
                        if view
                            .chapter_ghost_bounds
                            .borrow()
                            .is_some_and(|b| b.contains(&event.event.position))
                        {
                            return;
                        }
                        let drag = event.drag(cx);
                        if drag.slot != slot || drag.book != move_book || drag.index == index {
                            return;
                        }
                        let from = drag.index;
                        let title = drag.title.clone();
                        view.preview_chapter_drop(slot, &move_book, from, index, title, cx);
                    },
                ))
                .on_drop(cx.listener(
                    move |view, drag: &ChapterDrag, window, cx| {
                        view.clear_chapter_drop(cx);
                        if drag.slot == slot
                            && drag.index != index
                            && view.panes[slot].document() == Some(drag.book.as_path())
                        {
                            view.reorder_chapter(slot, drag.index, index, window, cx);
                        }
                    },
                ))
            })
            .child(grip)
            .child(jump)
            .when(!touch, |line| line.child(more))
            .when(touch, |line| {
                line.child(
                    IconButton::new(("chapter-actions", index), IconName::Ellipsis)
                        .size(ControlSize::Lg)
                        .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                            view.chapter_menu(slot, index, event.position(), window, cx);
                        })),
                )
            })
    }
}
