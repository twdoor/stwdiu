use contwr::controls::IconButton;
use contwr::overlays::Tooltip;
use contwr::layout::column;
use contwr::layout::icon;
use contwr::layout::row;
use contwr::layout::small_label;
use std::path::{Path, PathBuf};

use contwr::icons::IconName;
use contwr::theme::{ActiveTheme, ControlSize};
use gpui::{
    AppContext, Bounds, ClickEvent, Context, Div, DragMoveEvent, IntoElement, ParentElement,
    Pixels, Point, Render, Styled, Window, canvas, div, prelude::*, px,
};

use contwr::theme::corner_radius;

use super::{
    Form, OutlineDropPreview, Workspace,
    context_menu::Action,
    mobile::drag::{TouchDragItem, TouchDropTarget},
    view::button,
};
use crate::{
    outline::{Outline, OutlineDrop},
    vault::Vault,
};

struct OutlineDrag {
    slot: usize,
    path: PathBuf,
    index: usize,
    label: String,
}

pub(super) struct DragLabel(pub(super) String);

impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = &cx.theme().colors;
        contwr::surfaces::Cutout::floating(
            "drag-label",
            div()
                .font_family(cx.theme().font_family.clone())
                .px_3()
                .py_2()
                .text_color(colors.fg)
                .child(self.0.clone()),
        )
    }
}

pub(super) fn outline_drop_placement(at: Point<Pixels>, bounds: Bounds<Pixels>) -> OutlineDrop {
    let height = f32::from(bounds.size.height).max(1.);
    let rel_y = f32::from(at.y - bounds.top()) / height;
    let shifted_right = at.x > bounds.left() + px(72.);
    if rel_y < 0.25 {
        OutlineDrop::Before
    } else if rel_y > 0.75 && !shifted_right {
        OutlineDrop::After
    } else {
        OutlineDrop::Inside
    }
}

pub(super) const REMOVE_SECTION: &str = "This removes the section, its notes, and its subsections from the outline. Linked document files stay in the vault.";

fn section_actions(view: &Workspace, slot: usize, index: usize) -> Vec<Action> {
    let touch = view.touch_ui();
    let mut actions = Vec::new();
    if touch {
        let path = view.panes[slot].document().unwrap();
        let outline = Outline::read(view.vault.as_ref().unwrap(), path);
        let sibling = |other: &usize| outline.rows[*other].parent == outline.rows[index].parent;
        for (label, glyph, to) in [
            (
                "Move section up",
                IconName::ArrowUp,
                (0..index).rev().find(sibling),
            ),
            (
                "Move section down",
                IconName::ArrowDown,
                (index + 1..outline.rows.len()).find(sibling),
            ),
        ] {
            if let Some(to) = to {
                actions.push(Action::new(label, glyph, move |view, _, cx| {
                    view.move_outline_section(slot, index, to, cx)
                }));
            }
        }
        if let Some(previous) = (0..index).rev().find(sibling) {
            actions.push(Action::new(
                "Nest under previous",
                IconName::ArrowRight,
                move |view, _, cx| {
                    view.move_outline_branch(slot, index, previous, OutlineDrop::Inside, cx)
                },
            ));
        }
        if let Some(parent) = outline.rows[index].parent {
            actions.push(Action::new(
                "Move out of section",
                IconName::ArrowLeft,
                move |view, _, cx| {
                    view.move_outline_branch(slot, index, parent, OutlineDrop::After, cx)
                },
            ));
        }
    }
    for (label, glyph, form) in [
        (
            "Rename section",
            IconName::PenLine,
            Form::OutlineTitle(index),
        ),
        (
            "Add subsection",
            IconName::Plus,
            Form::OutlineAdd(Some(index)),
        ),
        ("Edit note", IconName::StickyNote, Form::OutlineNote(index)),
        (
            "New chapter for this section",
            IconName::FilePlus,
            Form::NewOutlineChapter(index),
        ),
        (
            "Attach existing chapter",
            IconName::Link,
            Form::Attach(Some(index)),
        ),
        (
            "Remove section",
            IconName::Trash,
            Form::OutlineDelete(index),
        ),
    ] {
        if matches!(form, Form::Attach(_)) && !view.can_attach_chapter(slot) {
            continue;
        }
        let action = Action::new(label, glyph, move |view, window, cx| {
            view.show_form(slot, form, window, cx)
        });
        actions.push(if matches!(form, Form::OutlineDelete(_)) {
            action.danger()
        } else {
            action
        });
    }
    actions
}

impl Workspace {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn preview_outline_drop(
        &mut self,
        slot: usize,
        path: &Path,
        from: usize,
        to: usize,
        placement: OutlineDrop,
        label: String,
        target_label: String,
        cx: &mut Context<Self>,
    ) -> bool {
        if from == to {
            return false;
        }
        let Some(vault) = self.vault.as_ref() else {
            return false;
        };
        if !vault.entries.contains_key(path) {
            return false;
        }
        let outline = Outline::read(vault, path);
        let (Some(from_row), Some(to_row)) = (outline.rows.get(from), outline.rows.get(to)) else {
            return false;
        };
        if (from_row.start..from_row.end).contains(&to_row.start) {
            return false;
        }
        // Avoid showing a no-op ghost that would push the target row away from the pointer
        // when dragging a section onto its immediate sibling's adjacent edge.
        let same_parent = from_row.parent == to_row.parent;
        let adjacent_noop = same_parent
            && match placement {
                OutlineDrop::Before => {
                    (from + 1..to).all(|i| (from_row.start..from_row.end).contains(&outline.rows[i].start))
                        && from < to
                }
                OutlineDrop::After => {
                    (to + 1..from).all(|i| (to_row.start..to_row.end).contains(&outline.rows[i].start))
                        && to < from
                }
                OutlineDrop::Inside => false,
            };
        let placement = if adjacent_noop {
            OutlineDrop::Inside
        } else {
            placement
        };
        let next = OutlineDropPreview {
            slot,
            path: path.to_owned(),
            from,
            to,
            placement,
            label,
            target_label,
        };
        if self.outline_drop.as_ref() != Some(&next) {
            self.outline_drop = Some(next);
            cx.notify();
        }
        true
    }

    pub(super) fn clear_outline_drop(&mut self, cx: &mut Context<Self>) {
        *self.outline_ghost_bounds.borrow_mut() = None;
        if self.outline_drop.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn move_outline_section(
        &mut self,
        slot: usize,
        from: usize,
        to: usize,
        cx: &mut Context<Self>,
    ) {
        self.clear_outline_drop(cx);
        if let Err(error) = self.update_outline(slot, cx, |outline, source| {
            outline.move_row(source, from, to)
        }) {
            self.set_status(error, cx);
        }
        cx.notify();
    }

    pub(super) fn move_outline_branch(
        &mut self,
        slot: usize,
        from: usize,
        to: usize,
        placement: OutlineDrop,
        cx: &mut Context<Self>,
    ) {
        self.clear_outline_drop(cx);
        if placement == OutlineDrop::Inside {
            self.panes[slot].outline_closed.remove(&to);
        }
        if let Err(error) = self.update_outline(slot, cx, |outline, source| {
            outline.move_branch(source, from, to, placement)
        }) {
            self.set_status(error, cx);
        }
        cx.notify();
    }

    fn outline_ghost_row(
        &self,
        preview: &OutlineDropPreview,
        depth: usize,
        inset: Pixels,
        touch: bool,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let colors = &cx.theme().colors;
        let writing = &self.appearance.typography;
        let ghost_bounds = self.outline_ghost_bounds.clone();
        let drop_slot = preview.slot;
        let drop_path = preview.path.clone();
        let drop_to = preview.to;
        let drop_placement = preview.placement;
        let nested = drop_placement == OutlineDrop::Inside;
        let badge = if nested { "Nested" } else { "Drop here" };
        let glyph = if nested {
            IconName::CornerDownRight
        } else {
            IconName::ArrowRight
        };
        row()
            .id("outline-drop-ghost")
            .debug_selector(|| "outline-drop-ghost".into())
            .relative()
            .ml(inset)
            .min_h(px(if touch { 48. } else { 36. }))
            .border_l_1()
            .border_color(if depth > 0 {
                colors.accent.opacity(0.65)
            } else {
                gpui::transparent_black()
            })
            .pl_2()
            .pr_3()
            .py_1()
            .gap_2()
            .rounded(corner_radius(cx))
            .bg(colors.accent.opacity(0.14))
            .on_drop(cx.listener(move |view, drag: &OutlineDrag, _, cx| {
                if view.flush_inline(cx)
                    && drag.slot == drop_slot
                    && drag.path == drop_path
                    && view.panes[drop_slot].document() == Some(&drop_path)
                {
                    view.move_outline_branch(drop_slot, drag.index, drop_to, drop_placement, cx);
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
            .child(icon(glyph, colors.accent))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(writing.writing_size))
                    .line_height(px(writing.line_height))
                    .text_color(colors.fg.opacity(0.88))
                    .when(depth == 0, |label| {
                        label.font_weight(gpui::FontWeight::SEMIBOLD)
                    })
                    .child(preview.label.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .px_2()
                    .py_0p5()
                    .rounded(corner_radius(cx))
                    .bg(colors.accent.opacity(0.18))
                    .text_size(px(11.))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(colors.accent)
                    .child(badge),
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

    pub(super) fn structured_outline(
        &self,
        slot: usize,
        path: &Path,
        vault: &Vault,
        width: f32,
        cx: &Context<Self>,
    ) -> Div {
        let touch = self.touch_ui();
        let attach = self.can_attach_chapter(slot);
        let compact = touch || width < 430.;
        let indent = |depth: usize| {
            if compact {
                10. * depth.min(3) as f32
            } else {
                18. * depth.min(12) as f32
            }
        };
        let colors = &cx.theme().colors;
        let writing = &self.appearance.typography;
        let outline = Outline::read(vault, path);
        let source = &vault.entries[path].text;
        let pane = &self.panes[slot];
        let form = self
            .form
            .filter(|(owner, _)| *owner == slot)
            .map(|(_, form)| form);
        let numbering = outline.numbering();
        let mut hidden = vec![false; outline.rows.len()];
        for (index, item) in outline.rows.iter().enumerate() {
            if let Some(parent) = item.parent {
                hidden[index] = hidden[parent] || pane.outline_closed.contains(&parent);
            }
        }
        let nested_draft = match form {
            Some(Form::OutlineAdd(Some(index)) | Form::OutlineAfter(index)) => {
                let branch = &outline.rows[index];
                let depth = branch.depth + usize::from(form == Some(Form::OutlineAdd(Some(index))));
                let after = outline
                    .rows
                    .iter()
                    .enumerate()
                    .rfind(|(index, row)| {
                        !hidden[*index] && (branch.start..branch.end).contains(&row.start)
                    })
                    .map(|(index, _)| index);
                after.map(|after| (after, px(indent(depth) + 26.)))
            }
            _ => None,
        };
        let preview = self
            .outline_drop
            .as_ref()
            .filter(|p| p.slot == slot && p.path == path && p.to < outline.rows.len());
        if preview.is_none() {
            *self.outline_ghost_bounds.borrow_mut() = None;
        }
        let ghost_slot = preview.map(|p| {
            let target_row = &outline.rows[p.to];
            match p.placement {
                OutlineDrop::Before => (p.to, true, target_row.depth),
                OutlineDrop::Inside | OutlineDrop::After => {
                    let after = outline
                        .rows
                        .iter()
                        .enumerate()
                        .rfind(|(i, row)| {
                            !hidden[*i] && (target_row.start..target_row.end).contains(&row.start)
                        })
                        .map_or(p.to, |(i, _)| i);
                    let depth = target_row.depth + usize::from(p.placement == OutlineDrop::Inside);
                    (after, false, depth)
                }
            }
        });
        let dragged_from = preview
            .map(|p| p.from)
            .or_else(|| self.active_touch_outline_from(slot, path))
            .filter(|&i| i < outline.rows.len());
        let mut rows = Vec::new();
        let books = vault.outline_manuscripts(path);
        for (index, item) in outline.rows.iter().enumerate() {
            if hidden[index] {
                continue;
            }
            if let Some((anchor, true, ghost_depth)) = ghost_slot
                && index == anchor
                && let Some(preview) = preview
            {
                rows.push(self.outline_ghost_row(
                    preview,
                    ghost_depth,
                    px(indent(ghost_depth)),
                    touch,
                    cx,
                ));
            }
            let has_children = outline
                .rows
                .get(index + 1)
                .is_some_and(|next| next.parent == Some(index));
            let closed = pane.outline_closed.contains(&index);
            let editing_title = form == Some(Form::OutlineTitle(index));
            let editing_note = form == Some(Form::OutlineNote(index));
            let number = numbering[index].clone();
            let title = outline.title(index, source);
            let title = if title.is_empty() {
                item.chapters
                    .first()
                    .map_or_else(String::new, |path| vault.entries[path].title.clone())
            } else {
                title
            };
            let note = outline.note(index, source);
            let label = if title.is_empty() {
                "Untitled section".to_owned()
            } else {
                title
            };
            let inset = px(indent(item.depth));
            let drag = OutlineDrag {
                slot,
                path: path.to_owned(),
                index,
                label: label.clone(),
            };
            let label = gpui::StyledText::new(label);
            let label_layout = label.layout().clone();
            let drop_path = path.to_owned();
            let links = (!item.chapters.is_empty()).then(|| {
                row()
                    .gap_1()
                    .flex_wrap()
                    .children(item.chapters.iter().enumerate().map(|(link, path)| {
                        let target = path.clone();
                        let chapter = &vault.entries[path];
                        let hint = format!("Open {}", chapter.title);
                        div()
                            .id(("chapter-word-count", link))
                            .debug_selector(move || format!("outline-chapter-{index}-{link}"))
                            .role(gpui::Role::Button)
                            .tab_index(0)
                            .aria_label(hint.clone())
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(icon(IconName::BookOpen, colors.accent))
                            .flex_shrink_0()
                            .px_2()
                            .py_1()
                            .rounded(corner_radius(cx))
                            .bg(colors.surface)
                            .text_color(colors.fg_muted)
                            .text_size(px(12.))
                            .cursor_pointer()
                            .hover(|style| style.text_color(colors.accent))
                            .when(touch, |link| {
                                link.w_full().min_h(px(44.)).child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .child(chapter.title.clone()),
                                )
                            })
                            .child(super::home::word_count(chapter.draft_words))
                            .tooltip(Tooltip::text(hint))
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.open_document(slot, target.clone(), window, cx)
                            }))
                    }))
            });
            let (inline_links, stacked_links) = if compact || item.chapters.len() > 1 {
                (None, links.map(|links| links.ml_5()))
            } else {
                (links, None)
            };

            let touch_item = TouchDragItem::OutlineSection {
                slot,
                path: path.to_owned(),
                index,
                label: drag.label.clone(),
            };
            let touch_drop = TouchDropTarget::OutlineRow {
                slot,
                path: path.to_owned(),
                index,
                placement: OutlineDrop::Before,
                label: drag.label.clone(),
            };
            let in_dragged_branch = dragged_from.is_some_and(|from| {
                let branch = &outline.rows[from];
                (branch.start..branch.end).contains(&item.start)
            });
            let is_nest_parent = preview.is_some_and(|p| {
                p.to == index && p.placement == OutlineDrop::Inside
            });
            let move_path = path.to_owned();
            let target_title = drag.label.clone();
            let pane_scroll = self.panes[slot].scroll.clone();

            rows.push(
                column()
                    .id(gpui::SharedString::from(format!("{}/outline-row/{index}", path.display())))
                    .debug_selector(move || format!("outline-row-{index}"))
                    .relative()
                    .group("outline-row")
                    .ml(inset)
                    .border_l_1()
                    .border_color(if item.depth > 0 {
                        colors.border
                    } else {
                        gpui::transparent_black()
                    })
                    .pl_2()
                    .py_1()
                    .gap_1()
                    .when(in_dragged_branch, |row| row.opacity(0.3))
                    .when(is_nest_parent, |row| {
                        row.bg(colors.accent.opacity(0.08))
                    })
                    .when(touch, |row| {
                        row.children(self.touch_drag_source(
                            touch_item.clone(),
                            false,
                            pane_scroll.clone(),
                        ))
                        .children(self.touch_drop_target(touch_drop))
                    })
                    .on_mouse_down(gpui::MouseButton::Right, cx.listener(move |view, event, window, cx| {
                        view.show_context_actions(event, window, section_actions(view, slot, index), cx);
                    }))
                    .rounded(corner_radius(cx))
                    .hover(|style| style.bg(colors.surface))
                    .on_drag_move::<OutlineDrag>(cx.listener(
                        move |view, event: &DragMoveEvent<OutlineDrag>, _, cx| {
                            if !event.bounds.contains(&event.event.position) {
                                return;
                            }
                            if view
                                .outline_ghost_bounds
                                .borrow()
                                .is_some_and(|b| b.contains(&event.event.position))
                            {
                                return;
                            }
                            let drag = event.drag(cx);
                            if drag.slot != slot || drag.path != move_path {
                                return;
                            }
                            let from = drag.index;
                            let drag_label = drag.label.clone();
                            let placement =
                                outline_drop_placement(event.event.position, event.bounds);
                            view.preview_outline_drop(
                                slot,
                                &move_path,
                                from,
                                index,
                                placement,
                                drag_label,
                                target_title.clone(),
                                cx,
                            );
                        },
                    ))
                    .on_drop(cx.listener(move |view, drag: &OutlineDrag, _, cx| {
                        if view.flush_inline(cx)
                            && drag.slot == slot
                            && drag.path == drop_path
                            && view.panes[slot].document() == Some(&drop_path)
                        {
                            if let Some(preview) = view.outline_drop.clone().filter(|p| {
                                p.slot == slot && p.path == drop_path && p.from == drag.index
                            }) {
                                view.move_outline_branch(
                                    slot,
                                    preview.from,
                                    preview.to,
                                    preview.placement,
                                    cx,
                                );
                            } else {
                                view.move_outline_section(slot, drag.index, index, cx);
                            }
                        }
                    }))
                    .child(
                        row()
                            .min_h(px(if touch { 48. } else { 33. }))
                            .gap_1()
                            .when_else(
                                touch,
                                |line| {
                                    line.child(
                                        row()
                                            .id(("drag-section", index))
                                            .debug_selector(move || {
                                                format!("outline-drag-grip-{index}")
                                            })
                                            .relative()
                                            .w(px(32.))
                                            .h(px(40.))
                                            .justify_center()
                                            .flex_none()
                                            .opacity(0.75)
                                            .children(self.touch_drag_source(
                                                touch_item,
                                                true,
                                                pane_scroll,
                                            ))
                                            .child(icon(IconName::GripVertical, colors.fg_muted)),
                                    )
                                },
                                |line| {
                                    line.child(
                                        div()
                                            .id(("drag-section", index))
                                            .debug_selector(move || {
                                                format!("outline-drag-grip-{index}")
                                            })
                                            .cursor(gpui::CursorStyle::OpenHand)
                                            .p_1()
                                            .opacity(0.)
                                            .group_hover("outline-row", |style| style.opacity(1.))
                                            .tooltip(Tooltip::text("Drag to reorder this section"))
                                            .on_drag(drag, |drag, _, _, cx| {
                                                cx.new(|_| DragLabel(drag.label.clone()))
                                            })
                                            .child(icon(IconName::GripVertical, colors.fg_muted)),
                                    )
                                },
                            )
                            .when(touch && !has_children, |line| line.pl_1())
                            .when(has_children, |line| {
                                line.child(
                                    IconButton::new(
                                        ("fold", index),
                                        if closed {
                                            IconName::ChevronRight
                                        } else {
                                            IconName::ChevronDown
                                        },
                                    )
                                    .tooltip(if closed {
                                        "Expand section"
                                    } else {
                                        "Collapse section"
                                    })
                                    .size(if touch { ControlSize::Lg } else { ControlSize::Sm })
                                    .on_click(cx.listener(
                                        move |view, _, _, cx| {
                                            let pane = &mut view.panes[slot];
                                            if !pane.outline_closed.remove(&index) {
                                                pane.outline_closed.insert(index);
                                            }
                                            cx.notify();
                                        },
                                    )),
                                )
                            })
                            .child(div().min_w(px(23.)).text_size(px(12.)).text_color(colors.fg_muted).child(number))
                            .when_else(
                                editing_title,
                                |line| {
                                    line.child(
                                        self.inline_outline_field(
                                            slot,
                                            Form::OutlineTitle(index),
                                            cx,
                                        )
                                        .flex_1()
                                        .min_w_0()
                                        .when(item.depth == 0, |el| {
                                            el.font_weight(gpui::FontWeight::SEMIBOLD)
                                        }),
                                    )
                                },
                                |line| {
                                    line.child(
                                        div()
                                            .id(("edit-outline-title", index))
                                            .cursor(gpui::CursorStyle::IBeam)
                                            .flex_1()
                                            .px_1()
                                            .py_1()
                                            .min_w_0()
                                            .text_size(px(writing.writing_size))
                                            .line_height(px(writing.line_height))
                                            .when(item.depth == 0, |label| {
                                                label.font_weight(gpui::FontWeight::SEMIBOLD)
                                            })
                                            .child(label)
                                            .when(touch, |title| title.min_h(px(42.)).on_click(cx.listener(move |view, _, window, cx| {
                                                view.show_form(slot, Form::OutlineTitle(index), window, cx)
                                            })))
                                            .when(!touch, |title| title.on_mouse_down(gpui::MouseButton::Left, cx.listener(move |view, event: &gpui::MouseDownEvent, window, cx| {
                                                let offset = label_layout.index_for_position(event.position).unwrap_or_else(|offset| offset);
                                                view.show_form(slot, Form::OutlineTitle(index), window, cx);
                                                if view.form == Some((slot, Form::OutlineTitle(index))) {
                                                    view.form_input.update(cx, |input, cx| {
                                                        let offset = input.text().floor_char_boundary(offset.min(input.text().len()));
                                                        input.select(offset..offset, cx);
                                                    });
                                                }
                                            }))),
                                    )
                                },
                            )
                            .children(inline_links)
                            .child(
                                div()
                                    .debug_selector(move || format!("outline-actions-{index}"))
                                    .flex_shrink_0()
                                    .child(
                                        IconButton::new(("row-actions", index), IconName::Ellipsis)
                                            .tooltip("Section actions")
                                            .when(touch, |button| button.size(ControlSize::Lg))
                                            .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                                                view.open_actions_at(event.position(), window, section_actions(view, slot, index), cx);
                                            })),
                                    ),
                            ),
                    )
                    .children(stacked_links)
                    .when_else(
                        editing_note,
                        |body| {
                            body.child(
                                self.inline_outline_field(slot, Form::OutlineNote(index), cx)
                                    .ml_5(),
                            )
                        },
                        |body| {
                            body.when(!note.is_empty(), |body| {
                                body.child(
                                    div()
                                        .id(("edit-note", index))
                                        .ml_5()
                                        .text_size(px(writing.writing_size))
                                        .line_height(px(writing.line_height))
                                        .text_color(colors.fg_muted)
                                        .cursor_pointer()
                                        .when(touch, |note| note.min_h(px(40.)))
                                        .child(note)
                                        .on_click(cx.listener(move |view, _, window, cx| {
                                            view.show_form(
                                                slot,
                                                Form::OutlineNote(index),
                                                window,
                                                cx,
                                            )
                                        })),
                                )
                            })
                        },
                    )
                    .into_any_element(),
            );

            if let Some((anchor, false, ghost_depth)) = ghost_slot
                && index == anchor
                && let Some(preview) = preview
            {
                rows.push(self.outline_ghost_row(
                    preview,
                    ghost_depth,
                    px(indent(ghost_depth)),
                    touch,
                    cx,
                ));
            }

            if let Some((after, inset)) = nested_draft
                && index == after
            {
                rows.push(
                    self.inline_outline_field(slot, form.unwrap(), cx)
                        .ml(inset)
                        .into_any_element(),
                );
            }
        }
        let form_button = |id: &'static str, label: &'static str, icon, form| {
            button((id, slot), label, icon, cx, move |view, window, cx| {
                view.show_form(slot, form, window, cx)
            })
            .size(if touch {
                ControlSize::Lg
            } else {
                ControlSize::Sm
            })
        };
        column()
            .gap_3()
            .child(
                row()
                    .flex_wrap()
                    .justify_between()
                    .gap_2()
                    .pb_2()
                    .children(books.map(|path| {
                        let entry = &vault.entries[path];
                        let target = path.clone();
                        row()
                            .gap_2()
                            .when(!compact, |line| {
                                line.child(small_label("Manuscript", colors.fg_muted))
                            })
                            .child(
                                button(
                                    format!("followed-by/{}", path.display()),
                                    entry.title.clone(),
                                    IconName::BookOpen,
                                    cx,
                                    move |view, window, cx| {
                                        view.open_document(slot, target.clone(), window, cx)
                                    },
                                )
                                .when(touch, |button| button.size(ControlSize::Lg)),
                            )
                    }))
                    .child(form_button(
                        "link-manuscript",
                        "Link manuscript",
                        IconName::Link,
                        Form::LinkOutline,
                    )),
            )
            .child(column().gap_1().children(rows))
            .when(form == Some(Form::OutlineAdd(None)), |body| {
                body.child(self.inline_outline_field(slot, Form::OutlineAdd(None), cx))
            })
            .when(form.is_some_and(Form::inline), |body| {
                body.children(
                    self.form_error
                        .as_ref()
                        .map(|message| div().text_color(colors.danger).child(message.clone())),
                )
            })
            .child(
                row()
                    .flex_wrap()
                    .gap_2()
                    .child(form_button(
                        "append-section",
                        "Add section",
                        IconName::Plus,
                        Form::OutlineAdd(None),
                    ))
                    .when(attach, |line| {
                        line.child(form_button(
                            "append-text",
                            "Attach existing chapter",
                            IconName::Link,
                            Form::Attach(None),
                        ))
                    }),
            )
    }

    fn inline_outline_field(
        &self,
        slot: usize,
        form: Form,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let writing = &self.appearance.typography;
        div()
            .id("inline-outline-input")
            .px_1()
            .py_1()
            .min_w_0()
            .text_size(px(writing.writing_size))
            .line_height(px(writing.line_height))
            .child(self.form_input.clone())
            .on_mouse_down_out(cx.listener(move |view, _, window, cx| {
                if view.form == Some((slot, form)) {
                    view.close_form(window, cx);
                }
            }))
    }
}
