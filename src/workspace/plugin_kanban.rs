use std::rc::Rc;

use ely_core::{
    buttons::ButtonVariant,
    forms::{InputEvent, TextInput},
    layout::Scrollbar,
    primitives::IconName,
    theme::{ActiveTheme, Elevation},
};
use gpui::{
    AnyElement, App, Axis, Context, Div, Entity, FontWeight, Pixels, ScrollHandle, SharedString,
    Stateful, Subscription, Window, div, prelude::*, px,
};
use serde_json::json;

use super::{
    Workspace,
    outline_view::DragLabel,
    view::{Field, button, column, icon, icon_button, row},
};
use crate::{
    config::corner_radius,
    plugins::ui::{KanbanCardSpec, KanbanColumnSpec, UiNode, UiTone},
};

#[derive(PartialEq)]
struct Board {
    slot: usize,
    key: String,
    plugin: String,
    action: String,
    lists: Vec<(String, String)>,
}

#[derive(Clone, PartialEq)]
enum Target {
    NewList,
    List(String),
    NewCard(String),
    Card(String),
}

pub(super) struct Edit {
    board: Rc<Board>,
    target: Target,
    title: Entity<TextInput>,
    detail: Option<Entity<TextInput>>,
    deleting: bool,
    source: Option<String>,
    _subscriptions: Vec<Subscription>,
}

#[derive(Clone)]
struct CardDrag {
    board: Rc<Board>,
    source: String,
    index: usize,
    id: String,
    title: String,
}

// Keep the heading and add button in place while the cards scroll. A new
// card is appended at the bottom, which can be outside the visible stack.
#[derive(IntoElement)]
struct CardStack {
    id: SharedString,
    cards: Vec<AnyElement>,
    editing: Option<usize>,
}

impl RenderOnce for CardStack {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let count = self.cards.len();
        let state = window.use_keyed_state(self.id, cx, |_, _| (ScrollHandle::new(), count, None));
        let scroll = state.update(cx, |(scroll, previous, editing), _| {
            if let Some(index) = self.editing
                && *editing != self.editing
            {
                scroll.scroll_to_item(index);
            } else if count > *previous {
                scroll.scroll_to_bottom();
            }
            *previous = count;
            *editing = self.editing;
            scroll.clone()
        });
        column()
            .relative()
            .min_h_0()
            .child(
                column()
                    .id("cards")
                    .min_h_0()
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&scroll)
                    .on_scroll({
                        let scroll = scroll.clone();
                        move |event, window, cx| {
                            let delta = event.delta.pixel_delta(window.line_height());
                            if delta.y != Pixels::ZERO && scroll.max_offset().y > Pixels::ZERO {
                                cx.stop_propagation();
                            }
                        }
                    })
                    .gap_2()
                    .children(
                        self.cards
                            .into_iter()
                            .map(|card| div().flex_none().child(card)),
                    ),
            )
            .child(Scrollbar::new("card-scrollbar", &scroll, Axis::Vertical).auto())
    }
}

impl Board {
    fn send(
        &self,
        change: serde_json::Value,
        view: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        view.kanban_edit[self.slot] = None;
        view.dispatch_plugin_action(
            self.slot,
            &self.plugin,
            &self.action,
            Some(change.to_string()),
            window,
            cx,
        );
    }

    fn key(&self, part: &str) -> SharedString {
        format!("{}-{part}", self.key).into()
    }

    fn drop_target(
        self: &Rc<Self>,
        element: Stateful<Div>,
        lane: &str,
        position: usize,
        cx: &Context<Workspace>,
    ) -> Stateful<Div> {
        let board = self.clone();
        let lane = lane.to_owned();
        element.on_drop(cx.listener(move |view, drag: &CardDrag, window, cx| {
            if drag.board != board {
                return;
            }
            cx.stop_propagation();
            // The payload uses the index in the destination after removing the moving card.
            let index = position - usize::from(drag.source == lane && drag.index < position);
            if drag.source != lane || drag.index != index {
                board.send(
                    json!({"kind":"move_card","card":drag.id,"column":lane,"index":index}),
                    view,
                    window,
                    cx,
                );
            }
        }))
    }
}

impl Workspace {
    fn begin_kanban_edit(
        &mut self,
        board: Rc<Board>,
        target: Target,
        title: &str,
        detail: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let slot = board.slot;
        self.active = slot;
        if target == Target::NewList {
            self.panes[slot].scroll.scroll_to_item(board.lists.len());
        }
        let mut subscriptions = Vec::new();
        let mut field = |value: &str, hint: &'static str| {
            let input = cx.new(|cx| {
                let mut input = TextInput::new(window, cx).placeholder(hint);
                input.set_text(value, cx);
                input
            });
            subscriptions.push(cx.subscribe_in(
                &input,
                window,
                move |view, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Submit) {
                        view.submit_kanban_edit(slot, None, window, cx);
                    }
                },
            ));
            input
        };
        let list = matches!(target, Target::NewList | Target::List(_));
        let title = field(
            title,
            if list {
                "List name"
            } else {
                "Title, #tag or [[document]]"
            },
        );
        let detail = detail.map(|s| field(s, "Add a note"));
        window.focus(&title.read(cx).focus().clone(), cx);
        self.kanban_edit[slot] = Some(Edit {
            board,
            target,
            title,
            detail,
            deleting: false,
            source: self.build_document_snapshot(slot, None, cx).map(|d| d.text),
            _subscriptions: subscriptions,
        });
        cx.notify();
    }

    pub(super) fn cancel_kanban_edit(
        &mut self,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.kanban_edit[slot] = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn submit_kanban_edit(
        &mut self,
        slot: usize,
        destination: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(edit) = &self.kanban_edit[slot] else {
            return;
        };
        // An edit in a second pane can change the task at a given line.
        if self.build_document_snapshot(slot, None, cx).map(|d| d.text) != edit.source {
            self.cancel_kanban_edit(slot, window, cx);
            self.set_notice("The board changed. Open the card again to edit it.", cx);
            return;
        }
        let title = edit.title.read(cx).text().trim();
        if title.is_empty() && !edit.deleting {
            window.focus(&edit.title.read(cx).focus().clone(), cx);
            return;
        }
        let change = match &edit.target {
            Target::NewList => json!({"kind":"add_column","title":title}),
            Target::List(id) if edit.deleting => json!({"kind":"delete_column","column":id}),
            Target::List(id) => json!({"kind":"edit_column","column":id,"title":title}),
            Target::NewCard(id) => json!({"kind":"add_card","column":id,"title":title}),
            Target::Card(id) if edit.deleting => json!({"kind":"delete_card","card":id}),
            Target::Card(id) => {
                json!({"kind":"edit_card","card":id,"title":title,"column":destination,
                "detail":edit.detail.as_ref().map(|input| input.read(cx).text().trim())})
            }
        };
        let board = edit.board.clone();
        if let Some(id) = destination
            && let Some(index) = board.lists.iter().position(|(key, _)| key == id)
        {
            self.panes[slot].scroll.scroll_to_item(index);
        }
        window.focus(&self.focus, cx);
        board.send(change, self, window, cx);
    }

    fn kanban_form(
        &self,
        edit: &Edit,
        removable: bool,
        lane: Option<&str>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let slot = edit.board.slot;
        let colors = &cx.theme().colors;
        let adding = matches!(edit.target, Target::NewCard(_) | Target::NewList);
        let mut form = column()
            .id(edit.board.key("editor"))
            .gap_2()
            .p_2p5()
            .rounded(corner_radius(cx))
            .bg(colors.surface)
            .shadow(cx.theme().elevation(Elevation::Floating))
            .debug_selector(|| "kanban-editor".into())
            .capture_key_down(
                cx.listener(move |view, ev: &gpui::KeyDownEvent, window, cx| {
                    if ev.keystroke.key == "escape" {
                        cx.stop_propagation();
                        view.cancel_kanban_edit(slot, window, cx);
                    }
                }),
            );
        if edit.deleting {
            form = form.child("Delete this item?");
        } else {
            form = form.child(Field::new(&edit.title).compact()).children(
                edit.detail
                    .as_ref()
                    .map(|input| Field::new(input).compact()),
            );
        }
        let label = if edit.deleting {
            "Delete"
        } else if adding {
            "Add"
        } else {
            "Save"
        };
        let mut moves = Vec::new();
        if !edit.deleting
            && let Some(lane) = lane
            && let Some(index) = edit.board.lists.iter().position(|(id, _)| id == lane)
        {
            for (target, icon) in [
                (index.wrapping_sub(1), IconName::ArrowLeft),
                (index + 1, IconName::ArrowRight),
            ] {
                if let Some((id, title)) = edit.board.lists.get(target) {
                    let id = id.clone();
                    moves.push(
                        div()
                            .debug_selector(move || format!("kanban-move/{target}"))
                            .child(icon_button(
                                edit.board.key(&format!("move-{target}")),
                                format!("Save and move to {title}"),
                                icon,
                                cx,
                                move |view, window, cx| {
                                    view.submit_kanban_edit(slot, Some(&id), window, cx)
                                },
                            )),
                    );
                }
            }
        }
        form.child(
            row()
                .gap_1()
                .child(
                    button(
                        edit.board.key("save"),
                        label,
                        if edit.deleting {
                            IconName::Trash2
                        } else {
                            IconName::Check
                        },
                        cx,
                        move |view, window, cx| view.submit_kanban_edit(slot, None, window, cx),
                    )
                    .variant(ButtonVariant::Primary),
                )
                .child(icon_button(
                    edit.board.key("cancel"),
                    "Cancel",
                    IconName::X,
                    cx,
                    move |view, window, cx| view.cancel_kanban_edit(slot, window, cx),
                ))
                .children(moves)
                .when(removable && !edit.deleting, |r| {
                    r.child(div().flex_1()).child(
                        div()
                            .debug_selector(|| "kanban-remove".into())
                            .child(icon_button(
                                edit.board.key("remove"),
                                "Delete",
                                IconName::Trash2,
                                cx,
                                move |view, window, cx| {
                                    if let Some(edit) = &mut view.kanban_edit[slot] {
                                        edit.deleting = true;
                                        window.focus(&view.focus, cx);
                                        cx.notify();
                                    }
                                },
                            )),
                    )
                }),
        )
        .into_any_element()
    }

    fn kanban_card(
        &self,
        board: &Rc<Board>,
        lane: &KanbanColumnSpec,
        index: usize,
        card: &KanbanCardSpec,
        cx: &Context<Self>,
    ) -> AnyElement {
        let slot = board.slot;
        if let Some(edit) = &self.kanban_edit[slot]
            && &edit.board == board
            && edit.target == Target::Card(card.id.clone())
        {
            return self.kanban_form(edit, true, Some(&lane.id), cx);
        }
        let colors = &cx.theme().colors;
        let tint = match card.tone {
            UiTone::Danger => colors.danger,
            UiTone::Warning => colors.warning,
            UiTone::Success => colors.success,
            UiTone::Neutral | UiTone::Muted => colors.fg_muted,
            UiTone::Accent => colors.accent,
        };
        let text = card.edit_text.clone().unwrap_or_else(|| card.title.clone());
        let detail = card.detail.clone().unwrap_or_default();
        let click_board = board.clone();
        let id = card.id.clone();
        let check_board = board.clone();
        let check_id = id.clone();
        let check_selector = id.clone();
        let selector = id.clone();
        let drag = CardDrag {
            board: board.clone(),
            source: lane.id.clone(),
            index,
            id: id.clone(),
            title: card.title.clone(),
        };
        let content = column()
            .flex_1()
            .min_w_0()
            .gap_1()
            .when_some(card.badge.clone(), |c, badge| {
                c.child(
                    div().flex().child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded_sm()
                            .bg(tint.opacity(0.13))
                            .text_color(tint)
                            .text_size(px(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(badge),
                    ),
                )
            })
            .child(
                div()
                    .text_size(px(14.))
                    .text_color(colors.fg)
                    .when(card.checked, |s| {
                        s.line_through().text_color(colors.fg_muted)
                    })
                    .child(card.title.clone()),
            )
            .when_some(card.detail.clone(), |c, note| {
                c.child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.fg_muted)
                        .child(note),
                )
            });
        let item = row()
            .id(board.key(&format!("card-{id}")))
            .items_start()
            .gap_2()
            .p_2p5()
            .debug_selector(move || format!("kanban-card/{selector}"))
            .rounded(corner_radius(cx))
            .bg(colors.surface)
            .cursor_pointer()
            .hover(|s| s.bg(colors.surface.blend(colors.hover)))
            .drag_over::<CardDrag>(|s, _, _, cx| {
                s.border_t_2().border_color(cx.theme().colors.accent)
            })
            .on_drag(drag, |drag, _, _, cx| {
                cx.new(|_| DragLabel(drag.title.clone()))
            })
            .on_click(cx.listener(move |view, _, window, cx| {
                view.begin_kanban_edit(
                    click_board.clone(),
                    Target::Card(id.clone()),
                    &text,
                    Some(&detail),
                    window,
                    cx,
                )
            }))
            .child(
                div()
                    .id("check")
                    .debug_selector(move || format!("kanban-check/{check_selector}"))
                    .p_0p5()
                    .cursor_pointer()
                    .on_click(cx.listener(move |view, _, window, cx| {
                        cx.stop_propagation();
                        check_board.send(
                            json!({"kind":"toggle_card","card":check_id}),
                            view,
                            window,
                            cx,
                        );
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(16.))
                            .rounded_full()
                            .bg(colors.fg.opacity(0.09))
                            .hover(|s| s.bg(colors.accent.opacity(0.24)))
                            .when(card.checked, |s| {
                                s.bg(colors.success)
                                    .child(icon(IconName::Check, colors.surface))
                            }),
                    ),
            )
            .child(content)
            .when_some(card.path.clone(), |r, path| {
                r.child(
                    div()
                        .id("open")
                        .cursor_pointer()
                        .on_click(cx.listener(move |view, _, window, cx| {
                            cx.stop_propagation();
                            if view.mobile.is_some() {
                                view.follow_mobile(path.clone().into(), window, cx);
                            } else {
                                view.open_link(slot, path.clone().into(), false, window, cx);
                            }
                        }))
                        .child(icon(IconName::FileText, colors.accent)),
                )
            });
        board
            .drop_target(item, &lane.id, index, cx)
            .into_any_element()
    }

    fn kanban_list(
        &self,
        board: &Rc<Board>,
        lane: &KanbanColumnSpec,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = &cx.theme().colors;
        let edit = self.kanban_edit[board.slot]
            .as_ref()
            .filter(|e| &e.board == board);
        let header = if let Some(edit) = edit.filter(|e| e.target == Target::List(lane.id.clone()))
        {
            self.kanban_form(edit, lane.cards.is_empty(), None, cx)
        } else {
            let board = board.clone();
            let id = lane.id.clone();
            let title = lane.title.clone();
            row()
                .id("title")
                .debug_selector({
                    let key = id.clone();
                    move || format!("kanban-title/{key}")
                })
                .gap_2()
                .px_2()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .hover(|s| s.bg(colors.hover))
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.begin_kanban_edit(
                        board.clone(),
                        Target::List(id.clone()),
                        &title,
                        None,
                        window,
                        cx,
                    )
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(14.))
                        .child(lane.title.clone()),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.fg_muted)
                        .child(lane.cards.len().to_string()),
                )
                .into_any_element()
        };
        let footer =
            if let Some(edit) = edit.filter(|e| e.target == Target::NewCard(lane.id.clone())) {
                self.kanban_form(edit, false, None, cx)
            } else {
                let board = board.clone();
                let id = lane.id.clone();
                let selector = id.clone();
                row()
                    .id("add")
                    .gap_2()
                    .p_2()
                    .rounded_md()
                    .cursor_pointer()
                    .debug_selector(move || format!("kanban-add/{selector}"))
                    .text_color(colors.fg_muted)
                    .hover(|s| s.bg(colors.hover).text_color(colors.fg))
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.begin_kanban_edit(
                            board.clone(),
                            Target::NewCard(id.clone()),
                            "",
                            None,
                            window,
                            cx,
                        )
                    }))
                    .child(icon(IconName::Plus, colors.fg_muted))
                    .child("Add a card")
                    .into_any_element()
            };
        let selector = lane.id.clone();
        let list = column()
            .id(board.key(&format!("list-{}", lane.id)))
            .debug_selector(move || format!("kanban-list/{selector}"))
            .w(px(256.))
            .flex_shrink_0()
            .max_h_full()
            .min_h_0()
            .gap_2()
            .p_2p5()
            .rounded(corner_radius(cx) * 1.5)
            .bg(colors.fg.opacity(0.045))
            .drag_over::<CardDrag>(|s, _, _, cx| s.bg(cx.theme().colors.accent.opacity(0.12)))
            .child(div().flex_none().child(header))
            .when(!lane.cards.is_empty(), |c| {
                c.child(CardStack {
                    id: board.key(&format!("stack-{}", lane.id)),
                    cards: lane
                        .cards
                        .iter()
                        .enumerate()
                        .map(|(i, card)| self.kanban_card(board, lane, i, card, cx))
                        .collect(),
                    editing: edit.and_then(|e| {
                        lane.cards.iter().position(
                            |card| matches!(&e.target, Target::Card(id) if *id == card.id),
                        )
                    }),
                })
            })
            .child(div().flex_none().child(footer));
        board
            .drop_target(list, &lane.id, lane.cards.len(), cx)
            .into_any_element()
    }

    pub(super) fn render_kanban(
        &self,
        slot: usize,
        plugin: &str,
        prefix: &str,
        node: &UiNode,
        cx: &Context<Self>,
    ) -> AnyElement {
        let UiNode::Kanban {
            id,
            columns,
            on_change,
            height,
        } = node
        else {
            unreachable!()
        };
        let board = Rc::new(Board {
            slot,
            key: format!("{prefix}-{id}"),
            plugin: plugin.into(),
            action: on_change.clone(),
            lists: columns
                .iter()
                .map(|lane| (lane.id.clone(), lane.title.clone()))
                .collect(),
        });
        let colors = &cx.theme().colors;
        let add = if let Some(edit) = self.kanban_edit[slot]
            .as_ref()
            .filter(|e| e.board == board && e.target == Target::NewList)
        {
            div()
                .w(px(252.))
                .flex_none()
                .child(self.kanban_form(edit, false, None, cx))
                .into_any_element()
        } else {
            let board = board.clone();
            row()
                .id("new-list")
                .flex_none()
                .gap_2()
                .p_3()
                .rounded_lg()
                .cursor_pointer()
                .debug_selector(|| "kanban-new-list".into())
                .text_color(colors.fg_muted)
                .hover(|s| s.bg(colors.hover).text_color(colors.fg))
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.begin_kanban_edit(board.clone(), Target::NewList, "", None, window, cx)
                }))
                .child(icon(IconName::Plus, colors.fg_muted))
                .child("Add a list")
                .into_any_element()
        };
        let selector = id.clone();
        let scroll = &self.panes[slot].scroll;
        column()
            .relative()
            .min_h_0()
            .min_w_0()
            .w_full()
            .when_else(
                height.is_some(),
                |s| s.h(px(height.unwrap())),
                |s| s.flex_1(),
            )
            .child(
                div()
                    .id(board.key("scroll"))
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .gap_3()
                    .px_4()
                    .pt_1()
                    .pb_3()
                    .debug_selector(move || format!("plugin-kanban/{selector}"))
                    .w_full()
                    .min_w_0()
                    .overflow_x_scroll()
                    .track_scroll(scroll)
                    .text_size(px(13.))
                    .children(
                        columns
                            .iter()
                            .map(|lane| self.kanban_list(&board, lane, cx)),
                    )
                    .child(add),
            )
            .child(Scrollbar::new(
                board.key("scrollbar"),
                scroll,
                Axis::Horizontal,
            ))
            .into_any_element()
    }
}
