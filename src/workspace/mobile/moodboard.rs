use std::path::{Path, PathBuf};

use contwr::{
    controls::{Button, ButtonVariant, ColorSwatch, IconButton},
    icons::IconName,
    layout::{column, icon, row},
    surfaces::Cutout,
    theme::{ActiveTheme, ControlSize, HUE_NAMES, IconSize},
};
use gpui::{ClickEvent, Context, Div, MouseButton, div, prelude::*};

use super::{Workspace, view::mobile_sheet};
use crate::{
    moodboard::{BoardItemKind, Moodboard},
    vault::normalized_join,
    workspace::{
        Page,
        context_menu::Action,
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

        let state = &self.moodboard_panes[0];
        let board = state.working_board.as_ref().unwrap_or(saved_board);
        let vp = state.viewport;
        let title = board_display_title(board_path, board);
        let zoom_pct = (vp.zoom * 100.0).round() as i32;
        let subtitle = format!(
            "{} items · {} cols · {zoom_pct}%",
            board.items.len(),
            board.columns.len()
        );

        let bp_add = board_path.to_owned();
        let can_undo = state.history.can_undo();
        let can_redo = state.history.can_redo();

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
                div()
                    .debug_selector(|| "mobile-moodboard-capture".into())
                    .child(
                        IconButton::new("m-mb-capture", IconName::Plus)
                            .size(ControlSize::Lg)
                            .tooltip("Add to moodboard")
                            .on_click(cx.listener(move |view, ev: &ClickEvent, window, cx| {
                                let bp1 = bp_add.clone();
                                let bp2 = bp_add.clone();
                                let bp3 = bp_add.clone();
                                let bp4 = bp_add.clone();
                                let bp5 = bp_add.clone();
                                let bp6 = bp_add.clone();
                                let bp7 = bp_add.clone();
                                let actions = vec![
                                    Action::new("New note", IconName::StickyNote, move |v, w, cx| {
                                        let center = v.moodboard_panes[0].viewport_center();
                                        v.place_palette_item(
                                            0,
                                            bp1.clone(),
                                            PaletteItemKind::Note,
                                            center,
                                            w,
                                            cx,
                                        );
                                    }),
                                    Action::new(
                                        "New to-do list",
                                        IconName::ListChecks,
                                        move |v, w, cx| {
                                            let center = v.moodboard_panes[0].viewport_center();
                                            v.place_palette_item(
                                                0,
                                                bp2.clone(),
                                                PaletteItemKind::Checklist,
                                                center,
                                                w,
                                                cx,
                                            );
                                        },
                                    ),
                                    Action::new("Add photo", IconName::Image, move |v, w, cx| {
                                        let bp = bp3.clone();
                                        let (x, y) = v.moodboard_panes[0].viewport_center();
                                        v.pick_image(
                                            "Choose image for moodboard",
                                            w,
                                            cx,
                                            move |view, image, window, cx| {
                                                let ext = image.format.extension().to_owned();
                                                let bytes = image.bytes.clone();
                                                let bp = bp.clone();
                                                view.mutate_vault(
                                                    window,
                                                    cx,
                                                    move |vault| {
                                                        vault.add_moodboard_asset_item(
                                                            &bp,
                                                            Some("Photo"),
                                                            &ext,
                                                            &bytes,
                                                            x - 130.0,
                                                            y - 100.0,
                                                        )
                                                    },
                                                    move |view, id, _, cx| {
                                                        view.moodboard_panes[0].selected =
                                                            Some(BoardSelection::Item(id));
                                                        cx.notify();
                                                    },
                                                );
                                                Ok(())
                                            },
                                        );
                                    }),
                                    Action::new(
                                        "Add column",
                                        IconName::Columns2,
                                        move |v, w, cx| {
                                            let center = v.moodboard_panes[0].viewport_center();
                                            v.place_palette_item(
                                                0,
                                                bp4.clone(),
                                                PaletteItemKind::Column,
                                                center,
                                                w,
                                                cx,
                                            );
                                        },
                                    ),
                                    Action::new(
                                        "Add color swatch",
                                        IconName::Palette,
                                        move |v, w, cx| {
                                            let center = v.moodboard_panes[0].viewport_center();
                                            v.place_palette_item(
                                                0,
                                                bp5.clone(),
                                                PaletteItemKind::Swatch,
                                                center,
                                                w,
                                                cx,
                                            );
                                        },
                                    ),
                                    Action::new(
                                        "New sub-board",
                                        IconName::LayoutGrid,
                                        move |v, w, cx| {
                                            let center = v.moodboard_panes[0].viewport_center();
                                            v.place_palette_item(
                                                0,
                                                bp6.clone(),
                                                PaletteItemKind::SubBoard,
                                                center,
                                                w,
                                                cx,
                                            );
                                        },
                                    ),
                                    Action::new(
                                        "Fit to content",
                                        IconName::Maximize2,
                                        move |v, _, cx| {
                                            v.moodboard_fit_content(0, &bp7, cx);
                                        },
                                    ),
                                ];
                                view.open_actions_at(ev.position(), window, actions, cx);
                            })),
                    ),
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
                            r.child(icon(IconName::ChevronRight, colors.fg_muted).size(IconSize::Sm))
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

        let subboard_prompt = state
            .inline_edit
            .as_ref()
            .filter(|e| matches!(e.target, InlineEditTarget::NewSubBoard { .. }));

        let selection_bar = (state.inline_edit.is_none())
            .then(|| self.mobile_moodboard_selection_bar(board_path, board, cx))
            .flatten();

        let canvas_surface = div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(self.moodboard_canvas(0, board_path, board, vp, vault, cx))
            .when_some(subboard_prompt, |root, edit| {
                root.child(self.moodboard_subboard_prompt(0, edit, cx))
            })
            .child(self.mobile_moodboard_bottom_dock(board_path, selection_bar, cx));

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
                    .child(canvas_surface),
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
                    && let Some(resolved) =
                        normalized_join(board_path.parent().unwrap_or(Path::new("")), Path::new(rel))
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
                                view.mutate_vault(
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

        Some(
            stop_mouse_down(div().occlude())
                .child(Cutout::floating("m-mb-sel-cutout", bar)),
        )
    }

    fn mobile_moodboard_bottom_dock(
        &self,
        board_path: &Path,
        selection_bar: Option<Div>,
        cx: &Context<Self>,
    ) -> Div {
        let colors = &cx.theme().colors;
        let state = &self.moodboard_panes[0];
        let bp_fit = board_path.to_owned();

        let mode_btn = |tool: MoodboardTool, glyph: IconName, tip: &'static str, sel: &'static str| {
            let active = state.tool == tool;
            div()
                .debug_selector(move || sel.into())
                .child(
                    IconButton::new(sel, glyph)
                        .size(ControlSize::Lg)
                        .tooltip(tip)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            let _ = view.flush_moodboard_edit(0, cx);
                            view.moodboard_panes[0].tool =
                                if tool == MoodboardTool::Pointer
                                    || view.moodboard_panes[0].tool == tool
                                {
                                    MoodboardTool::Pointer
                                } else {
                                    tool
                                };
                            cx.notify();
                        })),
                )
                .when(active, |d| {
                    d.rounded(contwr::theme::corner_radius(cx))
                        .bg(colors.active)
                })
        };

        let draw_strip = (state.tool == MoodboardTool::Draw).then(|| {
            let content = row()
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
            stop_mouse_down(div().occlude()).child(Cutout::floating("m-mb-draw-cutout", content))
        });

        let dock_bar = row()
            .debug_selector(|| "mobile-moodboard-dock".into())
            .p_1()
            .gap_1()
            .items_center()
            .child(mode_btn(
                MoodboardTool::Pointer,
                IconName::MousePointer2,
                "Select / Pan",
                "mobile-mb-tool-pointer",
            ))
            .child(mode_btn(
                MoodboardTool::Connect,
                IconName::MoveUpRight,
                "Connect arrow",
                "mobile-mb-tool-connect",
            ))
            .child(mode_btn(
                MoodboardTool::Draw,
                IconName::PenLine,
                "Freehand draw",
                "mobile-mb-tool-draw",
            ))
            .child(
                IconButton::new("m-mb-fit", IconName::Maximize2)
                    .size(ControlSize::Lg)
                    .tooltip("Fit to content")
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.moodboard_fit_content(0, &bp_fit, cx);
                    })),
            );

        column()
            .absolute()
            .left_0()
            .right_0()
            .bottom_3()
            .gap_2()
            .items_center()
            .children(selection_bar)
            .children(draw_strip)
            .child(stop_mouse_down(div().occlude()).child(Cutout::floating("m-mb-dock-cutout", dock_bar)))
    }
}
