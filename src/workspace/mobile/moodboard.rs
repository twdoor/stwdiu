use std::path::{Path, PathBuf};

use contwr::{
    controls::{Button, ButtonVariant, ColorSwatch, Field, IconButton},
    icons::IconName,
    layout::{column, icon, row},
    surfaces::Cutout,
    theme::{ActiveTheme, ControlSize, HUE_NAMES, IconSize},
};
use gpui::{Context, Div, MouseButton, div, prelude::*, px};

use super::{Workspace, board_picker::BoardTarget, view::mobile_sheet};
use crate::{
    moodboard::{BoardItemKind, Moodboard},
    vault::normalized_join,
    workspace::{
        Page,
        moodboard_view::{
            BoardSelection, InlineEditTarget, MoodboardTool, PaletteItemKind, board_display_title,
        },
        view::display_name,
    },
};

const MOBILE_DRAW_WIDTHS: [f32; 3] = [2.0, 4.0, 8.0];

fn stop_mouse_down<E: InteractiveElement>(el: E) -> E {
    el.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

impl Workspace {
    pub(super) fn mobile_moodboard_page(&self, board_path: &Path, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let Some(vault) = self.vault.as_ref() else {
            return column().flex_1().child("No vault open.");
        };
        let Some((saved_board, _)) = vault.moodboards.get(board_path) else {
            return column()
                .flex_1()
                .child(self.mobile_header("Moodboard".into(), "Not found", cx))
                .child(mobile_sheet(
                    div()
                        .p_5()
                        .text_color(colors.fg_muted)
                        .child("Moodboard not found."),
                    cx,
                ));
        };

        if let Some(picker) = &self.phone().board_picker {
            return self.board_picker_view(picker, vault, board_path, cx);
        }
        let state = &self.moodboard_panes[0];
        let board = state.working_board.as_ref().unwrap_or(saved_board);
        let vp = state.viewport;
        let title = board_display_title(board_path, board);
        let zoom_pct = (vp.zoom * 100.0).round() as i32;
        let subtitle = match (&state.tool, &state.selected) {
            (MoodboardTool::Draw, _) => format!("Drag to draw · {zoom_pct}%"),
            (MoodboardTool::Connect, _) => format!("Connect items · {zoom_pct}%"),
            (_, Some(BoardSelection::Item(id)))
                if board.items.iter().any(|i| i.id == *id && i.locked) =>
            {
                "Item locked".into()
            }
            (_, Some(BoardSelection::Item(_))) => "Drag to move · Corner to resize".into(),
            (_, Some(_)) => "Drag to move".into(),
            _ => format!("Tap to select · {zoom_pct}%"),
        };
        if let Some(edit) = &state.inline_edit {
            let heading = match edit.target {
                InlineEditTarget::Note(_) => "Edit note",
                InlineEditTarget::Swatch(_) => "Edit swatch",
                InlineEditTarget::Link(_) => "Edit link",
                InlineEditTarget::ColumnTitle(_) => "Column title",
                InlineEditTarget::ChecklistAdd(_) => "Add to-do",
                InlineEditTarget::ConnectorLabel(_) => "Arrow label",
                InlineEditTarget::NewSubBoard { .. } => "New sub-board",
            };
            let header = self.mobile_header(heading.into(), title, cx).child(
                div()
                    .debug_selector(|| "mobile-moodboard-save".into())
                    .child(
                        Button::new("mb-save-edit", "Done")
                            .primary()
                            .size(ControlSize::Lg)
                            .on_click(cx.listener(|view, _, window, cx| {
                                if matches!(
                                    view.moodboard_panes[0]
                                        .inline_edit
                                        .as_ref()
                                        .map(|e| &e.target),
                                    Some(InlineEditTarget::NewSubBoard { .. })
                                ) {
                                    view.commit_moodboard_inline_edit(0, window, cx);
                                } else if view.flush_moodboard_edit(0, cx) {
                                    window.focus(&view.focus, cx);
                                    cx.notify();
                                }
                            })),
                    ),
            );
            let content =
                column()
                    .id("m-board-editor")
                    .debug_selector(|| "mobile-moodboard-editor".into())
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_4()
                    .gap_3()
                    .child(Field::new(&edit.primary).large())
                    .when_some(edit.secondary.as_ref(), |body, field| {
                        body.child(Field::new(field).large())
                    })
                    .when_some(
                        match &edit.target {
                            InlineEditTarget::ChecklistAdd(id) => {
                                board.items.iter().find(|i| i.id == *id)
                            }
                            _ => None,
                        },
                        |body, item| {
                            body.child(
                                Button::new("m-add-next", "Add another")
                                    .size(ControlSize::Lg)
                                    .icon(IconName::Plus)
                                    .on_click(cx.listener(|v, _, w, cx| {
                                        v.commit_moodboard_inline_edit(0, w, cx)
                                    })),
                            )
                            .children(item.checklist.iter().map(|task| {
                                div().text_color(colors.fg_muted).child(task.text.clone())
                            }))
                        },
                    );
            return column()
                .flex_1()
                .min_h_0()
                .child(header)
                .child(mobile_sheet(content, cx));
        }
        let can_undo = state.history.borrow().can_undo();
        let can_redo = state.history.borrow().can_redo();

        let header = self
            .mobile_header(title, subtitle, cx)
            .when(can_undo, |bar| {
                bar.child(
                    IconButton::new("m-mb-undo", IconName::Undo2)
                        .size(ControlSize::Lg)
                        .tooltip("Undo")
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.moodboard_undo(0, window, cx);
                        })),
                )
            })
            .when(can_redo, |bar| {
                bar.child(
                    IconButton::new("m-mb-redo", IconName::Redo2)
                        .size(ControlSize::Lg)
                        .tooltip("Redo")
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.moodboard_redo(0, window, cx);
                        })),
                )
            })
            .child(
                IconButton::new("m-mb-fit", IconName::Maximize2)
                    .size(ControlSize::Lg)
                    .tooltip("Fit to content")
                    .on_click(cx.listener({
                        let path = board_path.to_owned();
                        move |v, _, _, cx| v.moodboard_fit_content(0, &path, cx)
                    })),
            );

        let breadcrumbs = (state.trail.len() > 1).then(|| {
            let trail = &state.trail;
            row()
                .id("mobile-moodboard-crumbs")
                .debug_selector(|| "mobile-moodboard-breadcrumbs".into())
                .flex_none()
                .overflow_x_scroll()
                .px_3()
                .py_1p5()
                .gap_1()
                .items_center()
                .children(trail.iter().enumerate().map(|(i, crumb)| {
                    let is_last = i + 1 == trail.len();
                    let label = vault
                        .moodboards
                        .get(crumb)
                        .map(|(b, _)| board_display_title(crumb, b))
                        .unwrap_or_else(|| display_name(crumb.parent().unwrap_or(crumb)));
                    let target = crumb.clone();
                    let trimmed: Vec<PathBuf> = trail[..=i].to_vec();
                    row()
                        .flex_shrink_0()
                        .gap_1()
                        .items_center()
                        .when(i > 0, |r| {
                            r.child(
                                icon(IconName::ChevronRight, colors.fg_muted).size(IconSize::Sm),
                            )
                        })
                        .child(
                            Button::new(format!("m-mb-crumb-{i}"), label)
                                .size(ControlSize::Sm)
                                .variant(if is_last {
                                    ButtonVariant::Subtle
                                } else {
                                    ButtonVariant::Ghost
                                })
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.moodboard_panes[0].trail = trimmed.clone();
                                    view.navigate(0, Page::Moodboard(target.clone()), window, cx);
                                })),
                        )
                }))
        });

        let selection_bar = self.mobile_moodboard_selection_bar(board_path, board, cx);
        let canvas_surface = div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(self.moodboard_canvas(0, board_path, board, vp, vault, cx))
            .when(
                board.items.is_empty()
                    && board.columns.is_empty()
                    && board.strokes.is_empty()
                    && board.links.is_empty()
                    && state.tool == MoodboardTool::Pointer
                    && !state.adding,
                |surface| {
                    surface.child(
                        column()
                            .absolute()
                            .inset_0()
                            .justify_center()
                            .items_center()
                            .gap_2()
                            .text_color(colors.fg_muted)
                            .child(icon(IconName::LayoutGrid, colors.fg_muted).size(IconSize::Lg))
                            .child("Tap Add to start your board")
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .child("Drag to pan · Pinch to zoom"),
                            ),
                    )
                },
            );

        column()
            .debug_selector(|| "mobile-moodboard-page".into())
            .flex_1()
            .min_h_0()
            .child(header)
            .child(mobile_sheet(
                column()
                    .flex_1()
                    .min_h_0()
                    .children(breadcrumbs)
                    .child(canvas_surface)
                    .child(self.mobile_moodboard_bottom_dock(board_path, board, selection_bar, cx)),
                cx,
            ))
    }

    fn mobile_moodboard_selection_bar(
        &self,
        board_path: &Path,
        board: &Moodboard,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let sel = self.moodboard_panes[0].selected.as_ref()?;
        let bp_del = board_path.to_owned();
        let mut bar = row()
            .debug_selector(|| "mobile-moodboard-selection".into())
            .px_2()
            .py_1()
            .gap_1()
            .items_center();

        match sel {
            BoardSelection::Item(id) => {
                let item = board.items.iter().find(|i| &i.id == id)?;
                let edit_target = match item.kind {
                    BoardItemKind::Note => Some(InlineEditTarget::Note(id.clone())),
                    BoardItemKind::Swatch => Some(InlineEditTarget::Swatch(id.clone())),
                    BoardItemKind::Link => Some(InlineEditTarget::Link(id.clone())),
                    BoardItemKind::Checklist => Some(InlineEditTarget::ChecklistAdd(id.clone())),
                    _ => None,
                };
                if let Some(target) = edit_target {
                    bar = bar.child(
                        Button::new("m-mb-sel-edit", "Edit")
                            .icon(IconName::PenLine)
                            .size(ControlSize::Md)
                            .variant(ButtonVariant::Subtle)
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.begin_moodboard_inline_edit(0, target.clone(), window, cx);
                            })),
                    );
                }
                if let Some(rel) = item.path.as_deref()
                    && let Some(resolved) = normalized_join(
                        board_path.parent().unwrap_or(Path::new("")),
                        Path::new(rel),
                    )
                {
                    if item.kind == BoardItemKind::Board {
                        let parent = board_path.to_owned();
                        bar = bar.child(
                            Button::new("m-mb-sel-open-sub", "Open board")
                                .icon(IconName::LayoutGrid)
                                .size(ControlSize::Md)
                                .variant(ButtonVariant::Subtle)
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.open_sub_moodboard(
                                        0,
                                        &parent,
                                        resolved.clone(),
                                        window,
                                        cx,
                                    );
                                })),
                        );
                    } else if item.kind == BoardItemKind::Doc {
                        bar = bar.child(
                            Button::new("m-mb-sel-open-doc", "Open")
                                .icon(IconName::ArrowUpRight)
                                .size(ControlSize::Md)
                                .variant(ButtonVariant::Subtle)
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    let page = view
                                        .vault
                                        .as_ref()
                                        .and_then(|v| Self::page_for_path(v, &resolved));
                                    if let Some(page) = page {
                                        view.navigate(0, page, window, cx);
                                    }
                                })),
                        );
                    }
                }
                if item.kind == BoardItemKind::Note {
                    let bp = board_path.to_owned();
                    let note_id = id.clone();
                    bar = bar.child(
                        Button::new("m-mb-sel-promote", "To doc")
                            .icon(IconName::FilePlus)
                            .size(ControlSize::Md)
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(move |view, _, window, cx| {
                                let bp = bp.clone();
                                let note_id = note_id.clone();
                                view.mutate_board(
                                    window,
                                    cx,
                                    move |vault| vault.promote_moodboard_note_to_doc(&bp, &note_id),
                                    |view, doc, _, cx| {
                                        view.set_notice(
                                            format!("Promoted to {}", doc.display()),
                                            cx,
                                        );
                                    },
                                );
                            })),
                    );
                }
            }
            BoardSelection::Column(id) => {
                let cid = id.clone();
                bar = bar.child(
                    Button::new("m-mb-sel-col-ren", "Rename")
                        .icon(IconName::PenLine)
                        .size(ControlSize::Md)
                        .variant(ButtonVariant::Subtle)
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.begin_moodboard_inline_edit(
                                0,
                                InlineEditTarget::ColumnTitle(cid.clone()),
                                window,
                                cx,
                            );
                        })),
                );
            }
            BoardSelection::Connector(id) => {
                let lid = id.clone();
                bar = bar.child(
                    Button::new("m-mb-sel-conn-lbl", "Label")
                        .icon(IconName::PenLine)
                        .size(ControlSize::Md)
                        .variant(ButtonVariant::Subtle)
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.begin_moodboard_inline_edit(
                                0,
                                InlineEditTarget::ConnectorLabel(lid.clone()),
                                window,
                                cx,
                            );
                        })),
                );
            }
            BoardSelection::Stroke(_) => {}
        }

        bar = bar.child(
            div()
                .debug_selector(|| "mobile-moodboard-sel-delete".into())
                .child(
                    IconButton::new("m-mb-sel-del", IconName::Trash)
                        .size(ControlSize::Md)
                        .tooltip("Delete")
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.delete_moodboard_selection(0, bp_del.clone(), window, cx);
                        })),
                ),
        );

        Some(stop_mouse_down(div().occlude()).child(Cutout::floating("m-mb-sel-cutout", bar)))
    }

    fn mobile_moodboard_bottom_dock(
        &self,
        board_path: &Path,
        board: &Moodboard,
        selection_bar: Option<Div>,
        cx: &Context<Self>,
    ) -> Div {
        let colors = &cx.theme().colors;
        let state = &self.moodboard_panes[0];
        let adding = state.adding;
        let palette = adding.then(|| {
            let center = state.mobile_placement(board);
            // Keep the full label on narrow screens and in split view.
            let show_icons = self.phone().viewport.width >= px(352.);
            let choice = |kind: PaletteItemKind| {
                let bp = board_path.to_owned();
                div()
                    .flex_1()
                    .min_w_0()
                    .debug_selector(move || format!("mobile-add-{}", kind.label()))
                    .child(
                        Button::new(format!("mb-add-{}", kind.label()), kind.label())
                            .when(show_icons, |button| button.icon(kind.glyph()))
                            .size(ControlSize::Lg)
                            .full_width()
                            .variant(ButtonVariant::Subtle)
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.moodboard_panes[0].adding = false;
                                view.place_palette_item(0, bp.clone(), kind, center, window, cx);
                            })),
                    )
            };
            let bp = board_path.to_owned();
            let photo = div().flex_1().min_w_0().child(
                Button::new("mb-add-photo", "Photo")
                    .when(show_icons, |button| button.icon(IconName::Image))
                    .size(ControlSize::Lg)
                    .full_width()
                    .variant(ButtonVariant::Subtle)
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.moodboard_panes[0].adding = false;
                        let bp = bp.clone();
                        let (x, y) = center;
                        v.pick_image("Add photo", w, cx, move |v, image, _, cx| {
                            v.insert_moodboard_asset(
                                0,
                                &bp,
                                Some("Photo"),
                                image.format.extension(),
                                &image.bytes,
                                (x, y),
                                cx,
                            )
                        });
                    })),
            );
            column()
                .w_full()
                .px_2()
                .pt_2()
                .gap_2()
                .child(
                    div()
                        .debug_selector(|| "mobile-moodboard-from-file".into())
                        .child(
                            Button::new("mb-from-file", "From file")
                                .icon(IconName::FilePlus)
                                .size(ControlSize::Lg)
                                .full_width()
                                .variant(ButtonVariant::Subtle)
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.open_board_picker(
                                        BoardTarget::Canvas(center),
                                        "Add to moodboard".into(),
                                        window,
                                        cx,
                                    );
                                })),
                        ),
                )
                .child(
                    row()
                        .gap_2()
                        .child(choice(PaletteItemKind::Note))
                        .child(choice(PaletteItemKind::Checklist))
                        .child(photo),
                )
                .child(
                    row()
                        .gap_2()
                        .child(choice(PaletteItemKind::Column))
                        .child(choice(PaletteItemKind::Swatch))
                        .child(choice(PaletteItemKind::SubBoard)),
                )
        });

        let mode_btn =
            |tool: MoodboardTool, glyph: IconName, label: &'static str, sel: &'static str| {
                let active = state.tool == tool && !adding;
                column()
                    .id(sel)
                    .debug_selector(move || sel.into())
                    .flex_1()
                    .h(px(52.))
                    .items_center()
                    .justify_center()
                    .gap_1()
                    .rounded(contwr::theme::corner_radius(cx))
                    .text_size(px(12.))
                    .when(active, |d| d.bg(colors.active).text_color(colors.accent))
                    .child(icon(glyph, if active { colors.accent } else { colors.fg }))
                    .child(label)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        let pane = &mut view.moodboard_panes[0];
                        pane.adding = false;
                        pane.selected = None;
                        pane.tool = if active { MoodboardTool::Pointer } else { tool };
                        cx.notify();
                    }))
            };

        let draw_strip = (state.tool == MoodboardTool::Draw).then(|| {
            let content = row()
                .id("board-ink")
                .overflow_x_scroll()
                .w_full()
                .px_2()
                .py_1p5()
                .gap_1p5()
                .items_center()
                .children(HUE_NAMES.iter().enumerate().map(|(i, _)| {
                    let c = colors.hue(i, "moodboard-draw-hue");
                    let active = state.draw_hue == i;
                    div()
                        .id(format!("m-mb-hue-{i}"))
                        .child(
                            ColorSwatch::new(format!("m-mb-sw-{i}"), c)
                                .size(ControlSize::Sm)
                                .selected(active),
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.moodboard_panes[0].draw_hue = i;
                            cx.notify();
                        }))
                }))
                .children(MOBILE_DRAW_WIDTHS.into_iter().map(|w| {
                    let active = (state.draw_width - w).abs() < 0.1;
                    Button::new(format!("m-mb-w-{}", w as u32), format!("{}px", w as u32))
                        .size(ControlSize::Sm)
                        .variant(if active {
                            ButtonVariant::Subtle
                        } else {
                            ButtonVariant::Ghost
                        })
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.moodboard_panes[0].draw_width = w;
                            cx.notify();
                        }))
                }));
            div().w_full().child(content)
        });

        let dock_bar = row()
            .debug_selector(|| "mobile-moodboard-dock".into())
            .p_1()
            .gap_1()
            .w_full()
            .items_center()
            .child(
                column()
                    .id("m-add")
                    .debug_selector(|| "mobile-moodboard-capture".into())
                    .flex_1()
                    .h(px(52.))
                    .gap_1()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .rounded(contwr::theme::corner_radius(cx))
                    .bg(colors.accent)
                    .text_color(colors.bg)
                    .child(icon(
                        if adding { IconName::X } else { IconName::Plus },
                        colors.bg,
                    ))
                    .child(if adding { "Close" } else { "Add" })
                    .on_click(cx.listener(move |view, _, _, cx| {
                        let pane = &mut view.moodboard_panes[0];
                        pane.selected = None;
                        pane.tool = MoodboardTool::Pointer;
                        pane.adding = !adding;
                        cx.notify();
                    })),
            )
            .child(mode_btn(
                MoodboardTool::Pointer,
                IconName::MousePointer2,
                "Select",
                "mobile-mb-tool-pointer",
            ))
            .child(mode_btn(
                MoodboardTool::Connect,
                IconName::MoveUpRight,
                "Connect",
                "mobile-mb-tool-connect",
            ))
            .child(mode_btn(
                MoodboardTool::Draw,
                IconName::PenLine,
                "Draw",
                "mobile-mb-tool-draw",
            ));

        column()
            .w_full()
            .flex_none()
            .items_center()
            .bg(colors.surface)
            .border_t_1()
            .border_color(colors.border)
            .children(palette)
            .when(!adding && state.tool == MoodboardTool::Pointer, |c| {
                c.children(selection_bar)
            })
            .when(state.tool == MoodboardTool::Connect, |c| {
                c.child(
                    div()
                        .py_2()
                        .text_size(px(13.))
                        .text_color(colors.fg_muted)
                        .child("Drag between two items to connect them"),
                )
            })
            .children(draw_strip)
            .child(dock_bar)
    }
}
