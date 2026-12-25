use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use contwr::{
    controls::{Button, ButtonVariant, Checkbox, Field, IconButton},
    display::{badge, divider, progress_bar},
    icons::IconName,
    layout::{column, icon, row, small_label},
    surfaces::paper_shadows,
    theme::{ActiveTheme, ControlSize, IconSize, Tone, corner_radius},
};
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, Hsla, MouseButton, ObjectFit, SharedString,
    Window, div, img, prelude::*, px,
};

use super::{Workspace, view::mobile_sheet};
use crate::{
    kanban::{CardKind, CardPriority, CardSort, KanbanBoard, KanbanCard, sort_cards},
    vault::Vault,
    workspace::{
        context_menu::Action,
        kanban_view::{KanbanViewMode, QuickEditTarget, board_title, label_hue_index},
        view::icon_button,
    },
};

impl Workspace {
    pub(super) fn mobile_kanban_page(&self, board_path: &Path, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let Some(vault) = self.vault.as_ref() else {
            return column().flex_1().child("No vault open.");
        };
        let Some((board, _)) = vault.kanbans.get(board_path) else {
            return column()
                .flex_1()
                .child(self.mobile_header("Kanban".into(), "Not found", cx))
                .child(mobile_sheet(
                    div().p_5().text_color(colors.fg_muted).child("Kanban board not found."),
                    cx,
                ));
        };

        let cards = vault.kanban_cards(board_path);
        let state = &self.native_kanban[0];
        let title = board_title(board_path, board);

        // When a card is open, present its full rich sheet cleanly on mobile.
        if let Some(drawer) = state.drawer.as_ref() {
            let card_title = cards
                .get(&drawer.card_id)
                .map(|c| c.meta.title.clone())
                .unwrap_or_else(|| "Card".into());
            let header = self.mobile_header(card_title, title, cx);
            let sheet = self.native_kanban_drawer(0, board_path, board, drawer, vault, cx);
            return column()
                .debug_selector(|| "mobile-kanban-card-sheet".into())
                .flex_1()
                .min_h_0()
                .child(header)
                .child(mobile_sheet(sheet, cx));
        }

        let filter = state.filter(cx);
        let visible_cards: BTreeMap<String, KanbanCard> = cards
            .iter()
            .filter(|(_, card)| KanbanBoard::matches_filter(card, &filter))
            .map(|(id, card)| (id.clone(), card.clone()))
            .collect();
        let active_filters = state.active_filter_count();
        let count_label = if filter.is_empty() {
            format!(
                "{} {}",
                cards.len(),
                if cards.len() == 1 { "card" } else { "cards" }
            )
        } else {
            format!("{} / {} cards", visible_cards.len(), cards.len())
        };

        let active_lane_id = state
            .mobile_lane
            .as_deref()
            .filter(|id| board.columns.iter().any(|c| c.id == *id))
            .or_else(|| board.columns.first().map(|c| c.id.as_str()))
            .map(ToOwned::to_owned);

        let bp_menu = board_path.to_owned();
        let lane_for_menu = active_lane_id.clone();
        let has_wiki_folders = !vault.wiki_folders.is_empty();
        let current_sort = state.sort;
        let is_list = state.view_mode == KanbanViewMode::List;

        let header = self
            .mobile_header(title, count_label, cx)
            .child(
                div()
                    .debug_selector(|| "mobile-kanban-filter-toggle".into())
                    .child(
                        IconButton::new("m-kb-filter", IconName::Search)
                            .size(ControlSize::Lg)
                            .tooltip(if active_filters > 0 {
                                "Filters active"
                            } else {
                                "Filter & search"
                            })
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.native_kanban[0].filter_open =
                                    !view.native_kanban[0].filter_open;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .debug_selector(|| "mobile-kanban-mode-toggle".into())
                    .child(
                        IconButton::new(
                            "m-kb-mode",
                            if is_list {
                                IconName::Columns2
                            } else {
                                IconName::List
                            },
                        )
                        .size(ControlSize::Lg)
                        .tooltip(if is_list { "Board view" } else { "List view" })
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.native_kanban[0].view_mode =
                                match view.native_kanban[0].view_mode {
                                    KanbanViewMode::Board => KanbanViewMode::List,
                                    KanbanViewMode::List => KanbanViewMode::Board,
                                };
                            cx.notify();
                        })),
                    ),
            )
            .child(
                div()
                    .debug_selector(|| "mobile-kanban-menu".into())
                    .child(
                        IconButton::new("m-kb-menu", IconName::Ellipsis)
                            .size(ControlSize::Lg)
                            .tooltip("Board actions")
                            .on_click(cx.listener(move |view, ev: &ClickEvent, window, cx| {
                                let mut actions = Vec::new();
                                actions.push(Action::new(
                                    "Add column",
                                    IconName::Plus,
                                    move |v, w, cx| {
                                        v.begin_native_quick_edit(
                                            0,
                                            QuickEditTarget::NewColumn,
                                            "",
                                            "Column title",
                                            w,
                                            cx,
                                        );
                                    },
                                ));
                                if has_wiki_folders && let Some(col_id) = &lane_for_menu {
                                    let cid = col_id.clone();
                                    actions.push(Action::new(
                                        "Import wiki category…",
                                        IconName::Globe,
                                        move |v, _, cx| {
                                            v.native_kanban[0].category_import_column =
                                                Some(cid.clone());
                                            cx.notify();
                                        },
                                    ));
                                }
                                actions.push(Action::new(
                                    "Labels & milestones",
                                    IconName::Tag,
                                    |v, _, cx| {
                                        v.native_kanban[0].manage_taxonomy =
                                            !v.native_kanban[0].manage_taxonomy;
                                        cx.notify();
                                    },
                                ));
                                for sort in CardSort::ALL {
                                    let label = if sort == current_sort {
                                        format!("Sort: {} ✓", sort.label())
                                    } else {
                                        format!("Sort: {}", sort.label())
                                    };
                                    actions.push(Action::new(
                                        label,
                                        IconName::ArrowUpDown,
                                        move |v, _, cx| {
                                            v.native_kanban[0].sort = sort;
                                            cx.notify();
                                        },
                                    ));
                                }
                                let _ = &bp_menu;
                                view.open_actions_at(ev.position(), window, actions, cx);
                            })),
                    ),
            );

        let search_row = state.filter_open.then(|| {
            column()
                .flex_none()
                .children(state.search.as_ref().map(|input| {
                    row()
                        .px_3()
                        .pt_2()
                        .gap_1p5()
                        .items_center()
                        .child(div().flex_1().min_w_0().child(Field::new(input).compact()))
                        .when(active_filters > 0, |r| {
                            r.child(
                                Button::new("m-kb-clear-filters", "Clear")
                                    .size(ControlSize::Sm)
                                    .variant(ButtonVariant::Ghost)
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.native_kanban[0].clear_filters(window, cx);
                                        cx.notify();
                                    })),
                            )
                        })
                }))
                .child(self.native_kanban_filter_bar(0, board, cx))
        });

        let taxonomy_bar = state
            .manage_taxonomy
            .then(|| self.native_kanban_taxonomy(0, board_path, board, cx));

        let new_col_bar = state
            .quick_edit
            .as_ref()
            .filter(|e| e.target == QuickEditTarget::NewColumn)
            .map(|edit| {
                row()
                    .px_3()
                    .py_2()
                    .gap_2()
                    .items_center()
                    .child(div().flex_1().min_w_0().child(Field::new(&edit.input).compact()))
                    .child(
                        Button::new("m-kb-col-save", "Add")
                            .size(ControlSize::Md)
                            .variant(ButtonVariant::Primary)
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.submit_native_quick_edit(0, window, cx);
                            })),
                    )
                    .child(
                        icon_button("m-kb-col-cancel", "Cancel", IconName::X, cx, |v, w, cx| {
                            v.cancel_native_quick_edit(0, w, cx);
                        })
                        .size(ControlSize::Md),
                    )
            });

        let body: AnyElement = if is_list {
            self.mobile_kanban_list(board_path, board, &visible_cards, cx)
                .into_any_element()
        } else {
            self.mobile_kanban_lanes(
                board_path,
                board,
                &visible_cards,
                active_lane_id.as_deref(),
                vault,
                cx,
            )
            .into_any_element()
        };

        column()
            .debug_selector(|| "mobile-kanban-page".into())
            .flex_1()
            .min_h_0()
            .child(header)
            .child(mobile_sheet(
                column()
                    .flex_1()
                    .min_h_0()
                    .children(search_row)
                    .children(taxonomy_bar)
                    .children(new_col_bar)
                    .child(body),
                cx,
            ))
    }

    fn mobile_kanban_lanes(
        &self,
        board_path: &Path,
        board: &KanbanBoard,
        visible_cards: &BTreeMap<String, KanbanCard>,
        active_lane_id: Option<&str>,
        vault: &Vault,
        cx: &Context<Self>,
    ) -> Div {
        let colors = &cx.theme().colors;
        let state = &self.native_kanban[0];

        // Horizontal lane selector tabs (swipe/tap between columns cleanly on phone screens).
        let lane_tabs = row()
            .id("mobile-kanban-lanes")
            .debug_selector(|| "mobile-kanban-lanes".into())
            .flex_none()
            .overflow_x_scroll()
            .px_3()
            .py_2()
            .gap_1p5()
            .items_center()
            .children(board.columns.iter().map(|col| {
                let is_active = active_lane_id == Some(col.id.as_str());
                let count = col
                    .cards
                    .iter()
                    .filter(|id| visible_cards.contains_key(id.as_str()))
                    .count();
                let label = if col.wip_limit > 0 {
                    format!("{} {count}/{}", col.title, col.wip_limit)
                } else {
                    format!("{} {count}", col.title)
                };
                let lane_id = col.id.clone();
                let sel_id = col.id.clone();
                div()
                    .flex_shrink_0()
                    .debug_selector(move || format!("mobile-kanban-lane/{sel_id}"))
                    .child(
                        Button::new(format!("m-lane-{}", col.id), label)
                            .size(ControlSize::Md)
                            .variant(if is_active {
                                ButtonVariant::Primary
                            } else {
                                ButtonVariant::Subtle
                            })
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.native_kanban[0].mobile_lane = Some(lane_id.clone());
                                cx.notify();
                            })),
                    )
            }))
            .child(
                div().flex_shrink_0().child(
                    IconButton::new("m-lane-add", IconName::Plus)
                        .size(ControlSize::Md)
                        .tooltip("Add column")
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.begin_native_quick_edit(
                                0,
                                QuickEditTarget::NewColumn,
                                "",
                                "Column title",
                                window,
                                cx,
                            );
                        })),
                ),
            );

        let Some(col) = active_lane_id
            .and_then(|id| board.columns.iter().find(|c| c.id == id))
            .or_else(|| board.columns.first())
        else {
            return column()
                .flex_1()
                .min_h_0()
                .child(lane_tabs)
                .child(
                    div()
                        .p_5()
                        .text_color(colors.fg_muted)
                        .child("No columns yet. Tap + to add one."),
                );
        };

        let mut col_cards: Vec<&KanbanCard> = col
            .cards
            .iter()
            .filter_map(|id| visible_cards.get(id))
            .collect();
        sort_cards(&mut col_cards, state.sort);

        let import_picker = (state.category_import_column.as_deref() == Some(col.id.as_str()))
            .then(|| {
                let folders: Vec<PathBuf> = vault.wiki_folders.iter().cloned().collect();
                column()
                    .gap_1p5()
                    .p_3()
                    .rounded(corner_radius(cx))
                    .bg(colors.surface)
                    .shadow(paper_shadows(cx))
                    .child(
                        row()
                            .justify_between()
                            .items_center()
                            .child(small_label("Import wiki category", colors.fg_muted))
                            .child(
                                IconButton::new("m-imp-close", IconName::X)
                                    .size(ControlSize::Sm)
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.native_kanban[0].category_import_column = None;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .children(folders.into_iter().map(|folder| {
                        let name = folder
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("Category")
                            .to_owned();
                        let bp = board_path.to_owned();
                        let cid = col.id.clone();
                        Button::new(format!("m-imp-{name}"), name)
                            .icon(IconName::Globe)
                            .size(ControlSize::Md)
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(move |view, _, window, cx| {
                                let bp = bp.clone();
                                let cid = cid.clone();
                                let folder = folder.clone();
                                view.native_kanban[0].category_import_column = None;
                                view.mutate_vault(
                                    window,
                                    cx,
                                    move |vault| {
                                        vault.create_kanban_card_from_wiki_category(
                                            &bp, &cid, &folder,
                                        )
                                    },
                                    |v, _, _, cx| {
                                        v.set_notice("Category imported as checklist card", cx);
                                    },
                                );
                            }))
                    }))
            });

        let adding_card = state
            .quick_edit
            .as_ref()
            .filter(|e| e.target == QuickEditTarget::NewCard(col.id.clone()));
        let add_col_id = col.id.clone();
        let footer: AnyElement = if let Some(edit) = adding_card {
            column()
                .gap_2()
                .p_3()
                .rounded(corner_radius(cx))
                .bg(colors.surface)
                .shadow(paper_shadows(cx))
                .child(Field::new(&edit.input).large())
                .child(
                    row()
                        .gap_2()
                        .child(
                            Button::new("m-kb-add-save", "Add card")
                                .size(ControlSize::Lg)
                                .variant(ButtonVariant::Primary)
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.submit_native_quick_edit(0, window, cx);
                                })),
                        )
                        .child(
                            Button::new("m-kb-add-cancel", "Cancel")
                                .size(ControlSize::Lg)
                                .variant(ButtonVariant::Ghost)
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.cancel_native_quick_edit(0, window, cx);
                                })),
                        ),
                )
                .into_any_element()
        } else {
            div()
                .debug_selector(|| "mobile-kanban-add-card".into())
                .child(
                    Button::new("m-kb-add-card", "Add a card")
                        .icon(IconName::Plus)
                        .size(ControlSize::Lg)
                        .variant(ButtonVariant::Subtle)
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.begin_native_quick_edit(
                                0,
                                QuickEditTarget::NewCard(add_col_id.clone()),
                                "",
                                "Card title…",
                                window,
                                cx,
                            );
                        })),
                )
                .into_any_element()
        };

        let card_count = col_cards.len();
        let cards_list = column()
            .id("mobile-kanban-cards")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_3()
            .pb_4()
            .gap_2p5()
            .children(import_picker)
            .when(col_cards.is_empty(), |c| {
                c.child(
                    div()
                        .p_4()
                        .rounded(corner_radius(cx))
                        .bg(colors.surface)
                        .text_color(colors.fg_muted)
                        .child("No cards in this column yet."),
                )
            })
            .children(col_cards.into_iter().enumerate().map(|(idx, card)| {
                self.mobile_kanban_card(board_path, board, &col.id, idx, card_count, card, vault, cx)
            }))
            .child(footer);

        column()
            .flex_1()
            .min_h_0()
            .child(lane_tabs)
            .child(divider(cx))
            .child(cards_list)
    }

    #[allow(clippy::too_many_arguments)]
    fn mobile_kanban_card(
        &self,
        board_path: &Path,
        board: &KanbanBoard,
        column_id: &str,
        index: usize,
        col_len: usize,
        card: &KanbanCard,
        vault: &Vault,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = &cx.theme().colors;
        let card_path = Vault::kanban_card_path(board_path, &card.meta.id);
        let cover = vault.card_cover(&card_path);
        let checklist = card.checklist_items();
        let (done, total) = card.checklist_progress();
        let card_uid = card.meta.id.clone();
        let card_sel = card.meta.id.clone();
        let open_bp = board_path.to_owned();
        let open_id = card.meta.id.clone();
        let check_bp = board_path.to_owned();
        let check_cp = card_path.clone();

        let label_chips: Vec<(String, Hsla)> = card
            .meta
            .labels
            .iter()
            .filter_map(|lid| {
                board.labels.iter().find(|l| &l.id == lid).map(|l| {
                    (
                        l.name.clone(),
                        colors.hue(label_hue_index(&l.color), "kanban-card-label"),
                    )
                })
            })
            .collect();
        let milestone_name = card.meta.milestone.as_deref().and_then(|mid| {
            board
                .milestones
                .iter()
                .find(|m| m.id == mid)
                .map(|m| m.name.clone())
        });
        let move_targets: Vec<(String, String)> = board
            .columns
            .iter()
            .filter(|c| c.id != column_id)
            .map(|c| (c.id.clone(), c.title.clone()))
            .collect();
        let act_bp = board_path.to_owned();
        let act_id = card.meta.id.clone();
        let act_col = column_id.to_owned();
        let act_path = card_path.clone();

        column()
            .id(SharedString::from(format!("m-card-{}", card.meta.id)))
            .debug_selector(move || format!("mobile-kanban-card/{card_sel}"))
            .rounded(corner_radius(cx))
            .bg(colors.surface)
            .shadow(paper_shadows(cx))
            .overflow_hidden()
            .on_click(cx.listener(move |view, _, window, cx| {
                view.open_kanban_card_drawer(0, open_bp.clone(), open_id.clone(), window, cx);
            }))
            .when_some(cover, |c, image| {
                c.child(
                    img(image)
                        .w_full()
                        .h(px(120.))
                        .object_fit(ObjectFit::Cover),
                )
            })
            .child(
                column()
                    .p_3()
                    .gap_2()
                    .when(!label_chips.is_empty(), |body| {
                        body.child(row().flex_wrap().gap_1().children(label_chips.into_iter().map(
                            |(name, tint)| {
                                div()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_full()
                                    .bg(tint.opacity(0.18))
                                    .text_size(px(11.))
                                    .text_color(tint)
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(name)
                            },
                        )))
                    })
                    .child(
                        row()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .debug_selector({
                                        let id = card.meta.id.clone();
                                        move || format!("mobile-kanban-card-title/{id}")
                                    })
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(card.meta.title.clone()),
                            )
                            .child(
                                div()
                                    .debug_selector({
                                        let id = card.meta.id.clone();
                                        move || format!("mobile-kanban-card-actions/{id}")
                                    })
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .child(
                                        IconButton::new(
                                            format!("m-card-act-{}", card.meta.id),
                                            IconName::Ellipsis,
                                        )
                                        .size(ControlSize::Md)
                                        .tooltip("Card actions")
                                        .on_click(cx.listener(
                                            move |view, ev: &ClickEvent, window, cx| {
                                                cx.stop_propagation();
                                                let mut actions = Vec::new();
                                                for (dest_id, dest_title) in &move_targets {
                                                    let bp = act_bp.clone();
                                                    let cid = act_id.clone();
                                                    let did = dest_id.clone();
                                                    actions.push(Action::new(
                                                        format!("Move to {dest_title}"),
                                                        IconName::ArrowRight,
                                                        move |v, w, cx| {
                                                            let bp = bp.clone();
                                                            let cid = cid.clone();
                                                            let did = did.clone();
                                                            v.mutate_vault(
                                                                w,
                                                                cx,
                                                                move |vault| {
                                                                    vault.move_kanban_card(
                                                                        &bp, &cid, &did, None,
                                                                    )
                                                                },
                                                                |_, (), _, cx| cx.notify(),
                                                            );
                                                        },
                                                    ));
                                                }
                                                if index > 0 {
                                                    let bp = act_bp.clone();
                                                    let cid = act_id.clone();
                                                    let col = act_col.clone();
                                                    actions.push(Action::new(
                                                        "Move up",
                                                        IconName::ArrowUp,
                                                        move |v, w, cx| {
                                                            let bp = bp.clone();
                                                            let cid = cid.clone();
                                                            let col = col.clone();
                                                            v.mutate_vault(
                                                                w,
                                                                cx,
                                                                move |vault| {
                                                                    vault.move_kanban_card(
                                                                        &bp,
                                                                        &cid,
                                                                        &col,
                                                                        Some(index - 1),
                                                                    )
                                                                },
                                                                |_, (), _, cx| cx.notify(),
                                                            );
                                                        },
                                                    ));
                                                }
                                                if index + 1 < col_len {
                                                    let bp = act_bp.clone();
                                                    let cid = act_id.clone();
                                                    let col = act_col.clone();
                                                    actions.push(Action::new(
                                                        "Move down",
                                                        IconName::ArrowDown,
                                                        move |v, w, cx| {
                                                            let bp = bp.clone();
                                                            let cid = cid.clone();
                                                            let col = col.clone();
                                                            v.mutate_vault(
                                                                w,
                                                                cx,
                                                                move |vault| {
                                                                    vault.move_kanban_card(
                                                                        &bp,
                                                                        &cid,
                                                                        &col,
                                                                        Some(index + 1),
                                                                    )
                                                                },
                                                                |_, (), _, cx| cx.notify(),
                                                            );
                                                        },
                                                    ));
                                                }
                                                let p_open = act_path.clone();
                                                actions.push(Action::new(
                                                    "Open Markdown file",
                                                    IconName::ExternalLink,
                                                    move |v, w, cx| {
                                                        v.open_link(0, p_open.clone(), false, w, cx);
                                                    },
                                                ));
                                                let bp_d = act_bp.clone();
                                                let cid_d = act_id.clone();
                                                actions.push(
                                                    Action::new(
                                                        "Delete card",
                                                        IconName::Trash,
                                                        move |v, w, cx| {
                                                            let bp_d = bp_d.clone();
                                                            let cid_d = cid_d.clone();
                                                            v.mutate_vault(
                                                                w,
                                                                cx,
                                                                move |vault| {
                                                                    vault.delete_kanban_card(
                                                                        &bp_d, &cid_d,
                                                                    )
                                                                },
                                                                |v, (), _, cx| {
                                                                    v.set_notice("Card removed", cx);
                                                                },
                                                            );
                                                        },
                                                    )
                                                    .danger(),
                                                );
                                                view.open_actions_at(
                                                    ev.position(),
                                                    window,
                                                    actions,
                                                    cx,
                                                );
                                            },
                                        )),
                                    ),
                            ),
                    )
                    .when(!checklist.is_empty(), |body| {
                        let collapsed = self.native_kanban[0]
                            .collapsed_checklists
                            .contains(&card.meta.id);
                        let toggle_id = card.meta.id.clone();
                        let toggle_sel = card.meta.id.clone();
                        let toggle_icon = if collapsed {
                            IconName::ChevronRight
                        } else {
                            IconName::ChevronDown
                        };
                        body.child(
                            column()
                                .gap_1p5()
                                .child(
                                    row()
                                        .id(SharedString::from(format!(
                                            "m-card-chk-toggle-{card_uid}"
                                        )))
                                        .debug_selector(move || {
                                            format!("mobile-kanban-chk-toggle/{toggle_sel}")
                                        })
                                        .gap_1p5()
                                        .py_0p5()
                                        .items_center()
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation();
                                        })
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            cx.stop_propagation();
                                            let set =
                                                &mut view.native_kanban[0].collapsed_checklists;
                                            if !set.remove(&toggle_id) {
                                                set.insert(toggle_id.clone());
                                            }
                                            cx.notify();
                                        }))
                                        .child(
                                            icon(toggle_icon, colors.fg_muted).size(IconSize::Sm),
                                        )
                                        .child(div().flex_1().min_w_0().child(progress_bar(
                                            done as f32,
                                            total as f32,
                                            Some(SharedString::from(format!("{done}/{total}"))),
                                            if done == total {
                                                Tone::Success
                                            } else {
                                                Tone::Accent
                                            },
                                            cx,
                                        ))),
                                )
                                .when(!collapsed, |c| {
                                    c.children(checklist.into_iter().map(|item| {
                                        let bp = check_bp.clone();
                                        let cp = check_cp.clone();
                                        let idx = item.index;
                                        let ws = cx.weak_entity();
                                        let label = item.display_text();
                                        div()
                                            .py_0p5()
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation();
                                            })
                                            .child(
                                                Checkbox::new(
                                                    SharedString::from(format!(
                                                        "m-card-chk-{card_uid}-{idx}"
                                                    )),
                                                    item.checked,
                                                )
                                                .label(label)
                                                .on_change(move |_, window, cx| {
                                                    let bp = bp.clone();
                                                    let cp = cp.clone();
                                                    let _ = ws.update(cx, |view, cx| {
                                                        view.mutate_vault(
                                                            window,
                                                            cx,
                                                            move |vault| {
                                                                vault.toggle_kanban_card_checkbox(
                                                                    &bp, &cp, idx,
                                                                )
                                                            },
                                                            |_, (), _, cx| cx.notify(),
                                                        );
                                                    });
                                                }),
                                            )
                                    }))
                                }),
                        )
                    })
                    .child(
                        row()
                            .flex_wrap()
                            .gap_1p5()
                            .items_center()
                            .text_size(px(12.))
                            .text_color(colors.fg_muted)
                            .when(card.meta.priority != CardPriority::Normal, |r| {
                                let tone = match card.meta.priority {
                                    CardPriority::Urgent => Tone::Danger,
                                    CardPriority::High => Tone::Warning,
                                    _ => Tone::Muted,
                                };
                                r.child(badge(card.meta.priority.label(), tone, cx))
                            })
                            .when(card.meta.kind != CardKind::Feature, |r| {
                                r.child(badge(card.meta.kind.label(), Tone::Neutral, cx))
                            })
                            .when_some(card.meta.due.as_ref(), |r, due| {
                                r.child(
                                    row()
                                        .gap_1()
                                        .items_center()
                                        .child(
                                            icon(IconName::Calendar, colors.fg_muted)
                                                .size(IconSize::Sm),
                                        )
                                        .child(due.clone()),
                                )
                            })
                            .when_some(milestone_name, |r, ms| r.child(badge(ms, Tone::Accent, cx)))
                            .when(!card.meta.links.is_empty(), |r| {
                                r.child(
                                    row()
                                        .gap_0p5()
                                        .items_center()
                                        .child(
                                            icon(IconName::Link, colors.fg_muted)
                                                .size(IconSize::Sm),
                                        )
                                        .child(card.meta.links.len().to_string()),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }

    fn mobile_kanban_list(
        &self,
        board_path: &Path,
        board: &KanbanBoard,
        visible_cards: &BTreeMap<String, KanbanCard>,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let colors = &cx.theme().colors;
        let mut all: Vec<&KanbanCard> = visible_cards.values().collect();
        sort_cards(&mut all, self.native_kanban[0].sort);
        column()
            .id("mobile-kanban-list")
            .debug_selector(|| "mobile-kanban-list".into())
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_3()
            .gap_2()
            .when(all.is_empty(), |c| {
                c.child(
                    div()
                        .p_4()
                        .text_color(colors.fg_muted)
                        .child("No matching cards."),
                )
            })
            .children(all.into_iter().map(|card| {
                let col_name = board
                    .columns
                    .iter()
                    .find(|c| c.id == card.meta.column)
                    .map(|c| c.title.clone())
                    .unwrap_or_else(|| card.meta.column.clone());
                let (done, total) = card.checklist_progress();
                let bp = board_path.to_owned();
                let cid = card.meta.id.clone();
                row()
                    .id(SharedString::from(format!("m-list-card-{}", card.meta.id)))
                    .p_3()
                    .gap_2()
                    .items_center()
                    .rounded(corner_radius(cx))
                    .bg(colors.surface)
                    .shadow(paper_shadows(cx))
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.open_kanban_card_drawer(0, bp.clone(), cid.clone(), window, cx);
                    }))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(card.meta.title.clone()),
                            )
                            .child(
                                row()
                                    .gap_1p5()
                                    .text_size(px(12.))
                                    .text_color(colors.fg_muted)
                                    .child(col_name)
                                    .when(total > 0, |r| r.child(format!("· {done}/{total}"))),
                            ),
                    )
                    .child(badge(card.meta.kind.label(), Tone::Neutral, cx))
            }))
    }

    pub(super) fn mobile_close_board_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.native_kanban[0].quick_edit.is_some() {
            self.cancel_native_quick_edit(0, window, cx);
            return true;
        }
        if self.native_kanban[0].category_import_column.is_some() {
            self.native_kanban[0].category_import_column = None;
            cx.notify();
            return true;
        }
        if self.native_kanban[0].drawer.is_some() {
            self.close_kanban_drawer(0, window, cx);
            return true;
        }
        if self.native_kanban[0].manage_taxonomy {
            self.native_kanban[0].manage_taxonomy = false;
            cx.notify();
            return true;
        }
        if self.native_kanban[0].filter_open {
            self.native_kanban[0].filter_open = false;
            cx.notify();
            return true;
        }
        if self.moodboard_panes[0].inline_edit.is_some() {
            let _ = self.flush_moodboard_edit(0, cx);
            window.focus(&self.focus, cx);
            cx.notify();
            return true;
        }
        if self.moodboard_panes[0].selected.is_some() {
            self.moodboard_panes[0].selected = None;
            cx.notify();
            return true;
        }
        false
    }
}
