use stwdiu_ui::layout::row;
use std::rc::Rc;

use stwdiu_ui::canvas::{Frame, InfiniteCanvas, Topic, Viewport, at, finish};
use stwdiu_ui::controls::{InputEvent, TextInput};
use stwdiu_ui::icons::IconName;
use stwdiu_ui::primitives::{FocusNext, tab_stop};
use stwdiu_ui::theme::ActiveTheme;
use gpui::{
    App, Context, Entity, FocusHandle, FontWeight, MouseButton, PathBuilder, Pixels, Role,
    SharedString, Size, Subscription, Window, canvas, div, prelude::*, px,
};
use serde_json::json;

use super::{
    Workspace,
    plugin_links::{LinkMode, PluginLinks},
};
use crate::plugins::ui::StwdiuNode;
use stwdiu_ui::theme::corner_radius;

struct Node {
    key: SharedString,
    text: SharedString,
    parent: Option<usize>,
    frame: Frame,
}

// Keep the root at the origin and center each branch on its leaves.
fn layout(root: &Topic) -> Vec<Node> {
    fn place(nodes: &mut Vec<Node>, topic: &Topic, parent: Option<usize>, x: f32, row: &mut f32) {
        let index = nodes.len();
        let top = *row;
        nodes.push(Node {
            key: topic.key.clone(),
            text: topic.text.clone(),
            parent,
            frame: Frame::default(),
        });
        for child in &topic.children {
            place(nodes, child, Some(index), x + x.signum() * 208., row);
        }
        if topic.children.is_empty() {
            *row += 56.;
        }
        nodes[index].frame = Frame::new(x - 80., (top + *row) * 0.5 - 22., 160., 44.);
    }
    let mut nodes = vec![Node {
        key: root.key.clone(),
        text: root.text.clone(),
        parent: None,
        frame: Frame::new(-80., -22., 160., 44.),
    }];
    let (right, left) = root.children.split_at(root.children.len().div_ceil(2));
    for (topics, x) in [(right, 208.), (left, -208.)] {
        let start = nodes.len();
        let mut row = 0.;
        for topic in topics {
            place(&mut nodes, topic, Some(0), x, &mut row);
        }
        for node in &mut nodes[start..] {
            node.frame.y -= row / 2.;
        }
    }
    nodes
}

fn step(nodes: &[Node], index: usize, direction: &str) -> Option<usize> {
    let here = &nodes[index];
    let mut choices = nodes.iter().enumerate().filter(|(i, node)| {
        if matches!(direction, "up" | "down") {
            node.parent == here.parent
                && node.frame.x == here.frame.x
                && if direction == "up" {
                    *i < index
                } else {
                    *i > index
                }
        } else {
            (here.parent == Some(*i) || node.parent == Some(index))
                && (node.frame.x < here.frame.x) == (direction == "left")
        }
    });
    if direction == "up" {
        choices.next_back()
    } else {
        choices.next()
    }
    .map(|(i, _)| i)
}

struct Editing {
    key: SharedString,
    input: Entity<TextInput>,
    _subscription: Subscription,
}

#[derive(Default)]
struct MapState {
    size: Size<Pixels>,
    editing: Option<Editing>,
}

type SendAction = Rc<dyn Fn(&Option<String>, String, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub(super) struct MindMapView {
    links: PluginLinks,
    id: SharedString,
    root: Topic,
    selected: Option<String>,
    viewport: Option<Viewport>,
    select: Option<String>,
    add: Option<String>,
    remove: Option<String>,
    rename: Option<String>,
    pan: Option<String>,
    send: SendAction,
}

impl Workspace {
    pub(super) fn mindmap_view(
        &self,
        slot: usize,
        plugin: &str,
        prefix: &str,
        node: &StwdiuNode,
        cx: &Context<Self>,
    ) -> MindMapView {
        let StwdiuNode::MindMap {
            id,
            root,
            selected,
            viewport,
            on_select,
            on_add,
            on_remove,
            on_rename,
            on_viewport,
            ..
        } = node
        else {
            unreachable!()
        };
        let workspace = cx.weak_entity();
        let plugin = plugin.to_owned();
        MindMapView {
            links: PluginLinks::new(slot, cx),
            id: format!("{prefix}-mm-{id}").into(),
            root: root.to_canvas_topic(),
            selected: selected.clone(),
            viewport: viewport.map(|v| v.to_canvas_viewport()),
            select: on_select.clone(),
            add: on_add.clone(),
            remove: on_remove.clone(),
            rename: on_rename.clone(),
            pan: on_viewport.clone(),
            send: Rc::new(move |action, payload, window, cx| {
                if let Some(action) = action {
                    let _ = workspace.update(cx, |view, cx| {
                        view.dispatch_plugin_action(
                            slot,
                            &plugin,
                            action,
                            Some(payload),
                            window,
                            cx,
                        )
                    });
                }
            }),
        }
    }
}

impl RenderOnce for MindMapView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = tab_stop(
            (gpui::ElementId::from(self.id.clone()), "focus").into(),
            true,
            window,
            cx,
        );
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| MapState::default());
        let nodes = Rc::new(layout(&self.root));
        if state
            .read(cx)
            .editing
            .as_ref()
            .is_some_and(|edit| !nodes.iter().any(|n| n.key == edit.key))
        {
            state.update(cx, |s, _| s.editing = None);
        }
        let selected = nodes
            .iter()
            .position(|n| Some(n.key.as_ref()) == self.selected.as_deref());
        let size = state.read(cx).size;
        let view = self.viewport.unwrap_or_else(|| {
            let bounds = nodes
                .iter()
                .fold(nodes[0].frame, |all, n| all.union(&n.frame));
            Viewport::fitting(bounds, (size.width.into(), size.height.into()), 24.)
        });
        let measured = state.clone();
        let ink = cx.theme().colors.border_strong;
        let branches = nodes.clone();
        let lines = canvas(
            move |bounds, _, cx| {
                if measured.read(cx).size != bounds.size {
                    measured.update(cx, |state, cx| {
                        state.size = bounds.size;
                        cx.notify();
                    });
                }
            },
            move |bounds, _, window, _| {
                for n in branches.iter().skip(1) {
                    let parent = branches[n.parent.unwrap()].frame;
                    let (from, to) = if n.frame.x > parent.x {
                        (parent, n.frame)
                    } else {
                        (n.frame, parent)
                    };
                    let a = at(bounds.origin, view.to_view((from.right(), from.center().1)));
                    let b = at(bounds.origin, view.to_view((to.x, to.center().1)));
                    let mid = (a.x + b.x) * 0.5;
                    let mut path = PathBuilder::stroke(px(2.));
                    path.move_to(a);
                    path.cubic_bezier_to(b, gpui::point(mid, a.y), gpui::point(mid, b.y));
                    finish(path, ink, window);
                }
            },
        )
        .absolute()
        .inset_0();

        let map = Rc::new(self);
        let rename = {
            let (map, focus, state, nodes) =
                (map.clone(), focus.clone(), state.clone(), nodes.clone());
            Rc::new(move |i: usize, window: &mut Window, cx: &mut App| {
                if map.rename.is_none() {
                    return;
                }
                let key = nodes[i].key.clone();
                let text = nodes[i].text.clone();
                let input = map.links.input(&text, "", false, window, cx);
                let finish = map.clone();
                let back = focus.clone();
                let sub = state.update(cx, |_, cx| {
                    cx.subscribe_in(
                        &input,
                        window,
                        move |state, input, event: &InputEvent, window, cx| {
                            if !matches!(event, InputEvent::Blur | InputEvent::Submit) {
                                return;
                            }
                            let Some(edit) = state.editing.take() else {
                                return;
                            };
                            let next = input.read(cx).text().trim();
                            if !next.is_empty() && next != text.as_ref() {
                                let payload =
                                    json!({"key":edit.key.as_ref(),"text":next}).to_string();
                                (finish.send)(&finish.rename, payload, window, cx);
                            }
                            if matches!(event, InputEvent::Submit) {
                                window.focus(&back, cx);
                            }
                            cx.notify();
                        },
                    )
                });
                window.focus(&input.read(cx).focus().clone(), cx);
                state.update(cx, |s, cx| {
                    s.editing = Some(Editing {
                        key,
                        input,
                        _subscription: sub,
                    });
                    cx.notify();
                });
            })
        };
        let colors = cx.theme().colors.clone();
        let mut layer = div().absolute().inset_0().child(lines);
        for (i, node) in nodes.iter().enumerate() {
            let (x, y) = view.to_view((node.frame.x, node.frame.y));
            let chosen = selected == Some(i);
            let name = node.key.clone();
            let button = div()
                .id(node.key.clone())
                .role(Role::TreeItem)
                .aria_label(node.text.clone())
                .aria_selected(chosen)
                .debug_selector(move || format!("map-topic/{name}"))
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(node.frame.w * view.zoom))
                .h(px(node.frame.h * view.zoom))
                .flex()
                .items_center()
                .justify_center()
                .rounded(corner_radius(cx))
                .px(px(10. * view.zoom))
                .bg(if chosen {
                    colors.surface.blend(colors.accent.opacity(0.18))
                } else {
                    colors.surface
                })
                .text_color(if chosen { colors.accent } else { colors.fg })
                .text_size(px(14. * view.zoom))
                .when(i == 0, |d| d.font_weight(FontWeight::SEMIBOLD));
            let edit = state
                .read(cx)
                .editing
                .as_ref()
                .filter(|edit| edit.key == node.key);
            layer = if let Some(edit) = edit {
                layer.child(
                    button
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .debug_selector(|| "map-inline-editor".into())
                                .on_key_down(super::plugin_ui::plugin_typing(edit.input.clone()))
                                .child(edit.input.clone()),
                        ),
                )
            } else {
                let (focus, key, pick, rename) =
                    (focus.clone(), node.key.clone(), map.clone(), rename.clone());
                layer.child(
                    button
                        .cursor_pointer()
                        .hover(|d| d.bg(colors.hover))
                        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                            cx.stop_propagation();
                            window.focus(&focus, cx);
                            if !chosen {
                                (pick.send)(&pick.select, key.to_string(), window, cx);
                            }
                            if chosen || ev.click_count >= 2 {
                                window.prevent_default();
                                rename(i, window, cx);
                            }
                        })
                        .child(div().min_w_0().truncate().child(map.links.label(
                            "topic",
                            &node.text,
                            LinkMode::Canvas,
                            cx,
                        ))),
                )
            };
        }
        let pan = map.clone();
        let plane = InfiniteCanvas::new((gpui::ElementId::from(map.id.clone()), "plane"), view)
            .layer(layer)
            .on_viewport(move |v, window, cx| {
                (pan.send)(
                    &pan.pan,
                    json!({"x":v.x,"y":v.y,"zoom":v.zoom}).to_string(),
                    window,
                    cx,
                )
            });
        let tab = map.clone();
        let tab_state = state.clone();
        let back = focus.clone();
        let home = focus.clone();
        let cancel = state.clone();
        let owner = map.links.workspace.clone();
        let history_owner = map.links.workspace.clone();
        let history_slot = map.links.slot;
        let editing_now = state.read(cx).editing.is_some();
        let toolbar_map = map.clone();
        let toolbar_nodes = nodes.clone();
        let toolbar_focus = focus.clone();
        let toolbar_size = size;
        let toolbar_bounds = nodes
            .iter()
            .fold(nodes[0].frame, |all, n| all.union(&n.frame));
        let touch = owner.upgrade().is_some_and(|ws| ws.read(cx).touch_ui());
        let tool_h = if touch { px(40.) } else { px(28.) };
        let colors = &cx.theme().colors;
        let can_add = toolbar_map.add.is_some();
        let can_edit = toolbar_map.rename.is_some() && selected.is_some();
        let can_sibling = can_add && selected.is_some_and(|i| i != 0);
        let can_delete = toolbar_map.remove.is_some() && selected.is_some_and(|i| i != 0);
        let can_fit = toolbar_map.pan.is_some()
            && toolbar_size.width > px(0.)
            && toolbar_size.height > px(0.);
        type ToolbarAction = Box<dyn Fn(&mut Window, &mut App)>;
        let pill_btn = |btn_id: &'static str,
                        selector: &'static str,
                        label: &'static str,
                        glyph: IconName,
                        enabled: bool,
                        active_focus: &FocusHandle,
                        refocus: bool,
                        action: ToolbarAction| {
            let fg = if enabled {
                colors.fg
            } else {
                colors.fg_muted.opacity(0.45)
            };
            let focus_after = active_focus.clone();
            div()
                .id(btn_id)
                .debug_selector(move || selector.into())
                .role(Role::Button)
                .aria_label(label)
                .h(tool_h)
                .min_w(tool_h)
                .px_2()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .text_size(px(12.))
                .text_color(fg)
                .when(enabled, |b| {
                    b.cursor_pointer()
                        .hover(|s| s.bg(colors.hover))
                        .on_click(move |_, window, cx| {
                            action(window, cx);
                            if refocus {
                                window.focus(&focus_after, cx);
                            }
                        })
                })
                .child(stwdiu_ui::layout::icon(glyph, fg))
        };
        let toolbar = (!editing_now && (can_add || can_edit || can_delete || can_fit)).then(|| {
            let add_child_map = toolbar_map.clone();
            let add_child_nodes = toolbar_nodes.clone();
            let add_child_idx = selected.unwrap_or(0);
            let add_sib_map = toolbar_map.clone();
            let add_sib_nodes = toolbar_nodes.clone();
            let delete_map = toolbar_map.clone();
            let delete_nodes = toolbar_nodes.clone();
            let fit_map = toolbar_map.clone();
            let rename_fn = rename.clone();
            row()
                .id("map-toolbar")
                .debug_selector(|| "map-toolbar".into())
                .absolute()
                .bottom(px(12.))
                .left_0()
                .right_0()
                .justify_center()
                .child(
                    row()
                        .gap_1()
                        .p_1()
                        .rounded(px(10.))
                        .bg(colors.surface)
                        .border_1()
                        .border_color(colors.border)
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_scroll(|_, _, cx| cx.stop_propagation())
                        .child(pill_btn(
                            "map-add-child",
                            "map-tool/add-child",
                            "Add child topic",
                            IconName::Plus,
                            can_add,
                            &toolbar_focus,
                            true,
                            Box::new(move |window, cx| {
                                let key = add_child_nodes[add_child_idx].key.to_string();
                                (add_child_map.send)(&add_child_map.add, key, window, cx);
                            }),
                        ))
                        .child(pill_btn(
                            "map-add-sibling",
                            "map-tool/add-sibling",
                            "Add sibling topic",
                            IconName::CornerDownRight,
                            can_sibling,
                            &toolbar_focus,
                            true,
                            Box::new(move |window, cx| {
                                if let Some(i) = selected {
                                    let parent_i = add_sib_nodes[i].parent.unwrap_or(i);
                                    let key = add_sib_nodes[parent_i].key.to_string();
                                    (add_sib_map.send)(&add_sib_map.add, key, window, cx);
                                }
                            }),
                        ))
                        .child(pill_btn(
                            "map-edit-topic",
                            "map-tool/edit",
                            "Edit topic",
                            IconName::Pencil,
                            can_edit,
                            &toolbar_focus,
                            false,
                            Box::new(move |window, cx| {
                                if let Some(i) = selected {
                                    rename_fn(i, window, cx);
                                }
                            }),
                        ))
                        .child(pill_btn(
                            "map-delete-topic",
                            "map-tool/delete",
                            "Delete topic",
                            IconName::Trash,
                            can_delete,
                            &toolbar_focus,
                            true,
                            Box::new(move |window, cx| {
                                if let Some(i) = selected
                                    && i != 0
                                {
                                    let key = delete_nodes[i].key.to_string();
                                    (delete_map.send)(&delete_map.remove, key, window, cx);
                                }
                            }),
                        ))
                        .child(pill_btn(
                            "map-fit-view",
                            "map-tool/fit",
                            "Fit mind map",
                            IconName::Maximize2,
                            can_fit,
                            &toolbar_focus,
                            true,
                            Box::new(move |window, cx| {
                                let pad = if touch { 56. } else { 36. };
                                let v = Viewport::fitting(
                                    toolbar_bounds,
                                    (toolbar_size.width.into(), toolbar_size.height.into()),
                                    pad,
                                );
                                (fit_map.send)(
                                    &fit_map.pan,
                                    json!({"x":v.x,"y":v.y,"zoom":v.zoom}).to_string(),
                                    window,
                                    cx,
                                );
                            }),
                        )),
                )
        });
        let select_root_map = map.clone();
        let root_key = nodes[0].key.to_string();
        let root_tab_state = tab_state.clone();
        let history_state = state.clone();
        div()
            .id(map.id.clone())
            .role(Role::Tree)
            .aria_label(map.root.text.clone())
            .relative()
            .size_full()
            .track_focus(&focus)
            .on_mouse_down_out(move |ev, window, cx| {
                if owner
                    .upgrade()
                    .is_some_and(|ws| ws.read(cx).over_link_menu(ev.position))
                {
                    return;
                }
                if let Some(edit) = state.read(cx).editing.as_ref()
                    && edit.input.read(cx).focus().is_focused(window)
                {
                    window.focus(&back, cx);
                }
            })
            .capture_key_down(move |ev, window, cx| {
                if ev.keystroke.key == "escape" && cancel.read(cx).editing.is_some() {
                    cx.stop_propagation();
                    cancel.update(cx, |s, cx| {
                        s.editing = None;
                        cx.notify();
                    });
                    window.focus(&focus, cx);
                }
            })
            .on_key_down(move |event, window, cx| {
                if history_state.read(cx).editing.is_some() {
                    return;
                }
                let m = event.keystroke.modifiers;
                let k = event.keystroke.key.as_str();
                if m.secondary(cx) && !m.alt {
                    let redo = if k == "z" {
                        Some(m.shift)
                    } else if !cfg!(target_os = "macos") && k == "y" && !m.shift {
                        Some(true)
                    } else {
                        None
                    };
                    if let Some(redo) = redo
                        && history_owner
                            .update(cx, |ws, cx| {
                                ws.step_doc_plugin_history(history_slot, redo, window, cx)
                            })
                            .unwrap_or(false)
                    {
                        cx.stop_propagation();
                    }
                }
            })
            .when(selected.is_none(), |d| {
                let rk = root_key.clone();
                let sm = select_root_map.clone();
                d.on_key_down(move |event, window, cx| {
                    if root_tab_state.read(cx).editing.is_some() {
                        return;
                    }
                    if matches!(
                        event.keystroke.key.as_str(),
                        "up" | "down" | "left" | "right" | "enter"
                    ) {
                        (sm.send)(&sm.select, rk.clone(), window, cx);
                    }
                })
            })
            .when_some(selected, |d, i| {
                let key = nodes[i].key.clone();
                let editing = tab_state.clone();

                d.capture_action(move |_: &FocusNext, window, cx| {
                    cx.stop_propagation();
                    if editing.read(cx).editing.is_some() {
                        window.focus(&home, cx);
                    } else {
                        (tab.send)(&tab.add, key.to_string(), window, cx);
                    }
                })
                .on_key_down(move |event, window, cx| {
                    if tab_state.read(cx).editing.is_some() {
                        return;
                    }
                    let key = event.keystroke.key.as_str();
                    let node = &nodes[i];
                    match key {
                        "up" | "down" | "left" | "right" => {
                            if let Some(next) = step(&nodes, i, key) {
                                (map.send)(&map.select, nodes[next].key.to_string(), window, cx);
                            }
                        }
                        "enter" => (map.send)(
                            &map.add,
                            nodes[node.parent.unwrap_or(i)].key.to_string(),
                            window,
                            cx,
                        ),
                        "delete" | "backspace" if i != 0 => {
                            (map.send)(&map.remove, node.key.to_string(), window, cx)
                        }
                        "f2" => rename(i, window, cx),
                        "escape" => (map.send)(&map.select, String::new(), window, cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                })
            })
            .child(plane)
            .children(toolbar)
    }
}
