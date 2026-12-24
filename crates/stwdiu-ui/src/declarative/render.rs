use std::rc::Rc;

use gpui::{
    AnyElement, App, Div, Entity, IntoElement, RenderOnce, SharedString, Styled, Subscription,
    Window, div, prelude::*, px,
};

use crate::controls::{
    Button, ButtonVariant, Checkbox, Choice, Field, IconButton, InputEvent, ScrollArea, Slider,
    Switch, TextInput, marked_row,
};
use crate::display::{
    Collapsible, Countdown, bar_chart, badge, callout, card, code_block, data_table, divider,
    empty_state, heading, key_value_list, progress_bar, stat, tabs, text, timeline,
};
use crate::icons::{Icon, IconName, resolve_icon};
use crate::layout::{column, grid, row, small_label};
use crate::overlays::Tooltip;
use crate::theme::{ActiveTheme, ControlSize, Tone, corner_radius};

use super::{Align, Justify, SelectOption, StyleProps, SurfaceKind, ViewNode};

pub type ActionCallback = Rc<dyn Fn(Option<String>, &mut Window, &mut App)>;
pub type LinkCallback = Rc<dyn Fn(String, bool, &mut Window, &mut App)>;

/// Host callbacks and extension hooks for rendering a `ViewNode<Ext>` tree.
pub trait ViewHost<Ext> {
    fn on_action(&self, action: &str, payload: Option<String>) -> ActionCallback;

    fn is_touch(&self) -> bool {
        false
    }

    fn is_compact(&self) -> bool {
        false
    }

    fn is_full_bleed(&self, _ext: &Ext) -> bool {
        false
    }

    /// Optional host-managed `TextInput` entity for `id`. When `None`, `render_view` falls back
    /// to an internal keyed-state input that dispatches `action` on change and submit.
    fn resolve_input(&self, _id: &str) -> Option<Entity<TextInput>> {
        None
    }

    /// Optional hook letting hosts wrap a resolved `TextInput` container (e.g. for mobile key
    /// routing or custom shortcuts).
    fn wrap_input(&self, _id: &str, _input: &Entity<TextInput>, el: Div) -> Div {
        el
    }

    /// Optional callback invoked when a `Timeline` item with a `path` is clicked.
    fn on_open_link(&self) -> Option<LinkCallback> {
        None
    }

    /// Renders a host-defined custom node (`ViewNode::Custom(ext)`).
    fn render_custom(&self, _ext: &Ext, id_prefix: &str, cx: &App) -> AnyElement {
        div()
            .px_2()
            .py_1()
            .text_size(px(12.))
            .text_color(cx.theme().colors.fg_muted)
            .child(format!("Unsupported node ({id_prefix})"))
            .into_any_element()
    }
}

fn node_full_bleed<Ext>(node: &ViewNode<Ext>, host: &dyn ViewHost<Ext>) -> bool {
    node.any(&|n| matches!(n, ViewNode::Custom(ext) if host.is_full_bleed(ext)))
}

fn apply_style(mut el: Div, style: &StyleProps, cx: &App) -> Div {
    let colors = &cx.theme().colors;
    if let Some(gap) = style.gap {
        el = el.gap(px(gap));
    }
    if let Some(pad) = style.padding {
        el = el.p(px(pad));
    }
    if let Some(px_val) = style.px {
        el = el.px(px(px_val));
    }
    if let Some(py_val) = style.py {
        el = el.py(px(py_val));
    }
    if let Some(w) = style.width {
        el = el.w(px(w));
    }
    if let Some(h) = style.height {
        el = el.h(px(h));
    }
    if let Some(mw) = style.min_width {
        el = el.min_w(px(mw));
    }
    if let Some(mw) = style.max_width {
        el = el.max_w(px(mw));
    }
    if let Some(flex) = style.flex {
        if flex > 0.0 {
            el = el.flex_grow(flex).flex_shrink(1.0).min_w_0().min_h_0();
        } else {
            el = el.flex_none();
        }
    }
    if let Some(align) = style.align {
        el = match align {
            Align::Start => el.items_start(),
            Align::Center => el.items_center(),
            Align::End => el.items_end(),
            Align::Stretch => el.items_stretch(),
            Align::Baseline => el.items_baseline(),
        };
    }
    if let Some(justify) = style.justify {
        el = match justify {
            Justify::Start => el.justify_start(),
            Justify::Center => el.justify_center(),
            Justify::End => el.justify_end(),
            Justify::Between => el.justify_between(),
            Justify::Around => el.justify_around(),
        };
    }
    if let Some(surface) = style.surface {
        el = match surface {
            SurfaceKind::None => el,
            SurfaceKind::Sunken => el.rounded(corner_radius(cx)).bg(colors.sunken),
            SurfaceKind::Surface => el.rounded(corner_radius(cx)).bg(colors.surface),
            SurfaceKind::Card => el.rounded(corner_radius(cx)).bg(colors.surface).p_3(),
            SurfaceKind::Overlay => el.rounded(corner_radius(cx)).bg(colors.overlay),
            SurfaceKind::Accent => el
                .rounded(corner_radius(cx))
                .bg(colors.accent.opacity(0.12)),
        };
    }
    if style.border {
        el = el
            .rounded(corner_radius(cx))
            .border_1()
            .border_color(colors.border);
    }
    if style.disabled {
        el = el.opacity(0.5);
    }
    el
}

fn attach_tooltip(el: Div, id: SharedString, tip: Option<&str>) -> AnyElement {
    if let Some(tip) = tip {
        el.id(id)
            .tooltip(Tooltip::text(tip.to_owned()))
            .into_any_element()
    } else {
        el.into_any_element()
    }
}

/// Renders a `ViewNode<Ext>` tree using `stwdiu-ui` controls, display widgets, and `host` hooks.
pub fn render_view<Ext>(
    node: &ViewNode<Ext>,
    id_prefix: &str,
    host: &dyn ViewHost<Ext>,
    cx: &App,
) -> AnyElement {
    let colors = &cx.theme().colors;
    let touch = host.is_touch();
    let control_size = if touch {
        ControlSize::Lg
    } else {
        ControlSize::Sm
    };

    match node {
        ViewNode::Column {
            gap,
            style,
            children,
        } => {
            let fills = children.iter().any(|c| node_full_bleed(c, host));
            let mut el = column()
                .min_w_0()
                .when(fills, |c| c.flex_1().min_h_0().w_full())
                .gap(px(gap.unwrap_or(10.)));
            el = apply_style(el, style, cx);
            el = el.children(children.iter().enumerate().map(|(i, child)| {
                render_view(child, &format!("{id_prefix}-c{i}"), host, cx)
            }));
            attach_tooltip(el, SharedString::from(id_prefix.to_owned()), style.tooltip.as_deref())
        }

        ViewNode::Row {
            gap,
            wrap,
            style,
            children,
        } => {
            let fills = children.iter().any(|c| node_full_bleed(c, host));
            let mut el = row()
                .min_w_0()
                .when(fills, |r| r.flex_1().min_h_0())
                .gap(px(gap.unwrap_or(8.)))
                .when(*wrap, |r| r.flex_wrap());
            el = apply_style(el, style, cx);
            el = el.children(children.iter().enumerate().map(|(i, child)| {
                let child_el = render_view(child, &format!("{id_prefix}-r{i}"), host, cx);
                if matches!(child, ViewNode::TextInput { .. }) {
                    div().flex_1().min_w(px(140.)).child(child_el).into_any_element()
                } else {
                    child_el
                }
            }));
            attach_tooltip(el, SharedString::from(id_prefix.to_owned()), style.tooltip.as_deref())
        }

        ViewNode::Grid {
            columns,
            gap,
            style,
            children,
        } => {
            let fills = children.iter().any(|c| node_full_bleed(c, host));
            let max_cols = (*columns).clamp(1, 4) as u16;
            let spacing = px(gap.unwrap_or(12.));
            let cells = div()
                .min_w_0()
                .when(fills, |c| c.flex_1().min_h_0())
                .gap_y(spacing)
                .children(children.iter().enumerate().map(|(i, child)| {
                    render_view(child, &format!("{id_prefix}-g{i}"), host, cx)
                }));
            let grid_el = grid(
                SharedString::from(format!("{id_prefix}-grid")),
                max_cols,
                px(180.),
                spacing,
                cells,
            );
            if style.is_empty() {
                grid_el.into_any_element()
            } else {
                let wrapped = apply_style(column().min_w_0(), style, cx).child(grid_el);
                attach_tooltip(
                    wrapped,
                    SharedString::from(id_prefix.to_owned()),
                    style.tooltip.as_deref(),
                )
            }
        }

        ViewNode::Box {
            style,
            action,
            payload,
            children,
        } => {
            let mut el = column().min_w_0();
            el = apply_style(el, style, cx);
            el = el.children(children.iter().enumerate().map(|(i, child)| {
                render_view(child, &format!("{id_prefix}-b{i}"), host, cx)
            }));
            if let Some(act) = action {
                let cb = host.on_action(act, payload.clone());
                let pay = payload.clone();
                let mut interactive = el
                    .id(SharedString::from(format!("{id_prefix}-box")))
                    .role(gpui::Role::Button)
                    .tab_index(0)
                    .cursor_pointer()
                    .when(!style.disabled, |d| {
                        d.hover(|s| s.bg(colors.hover))
                            .on_click(move |_, window, cx| cb(pay.clone(), window, cx))
                    });
                if let Some(tip) = &style.tooltip {
                    interactive = interactive.tooltip(Tooltip::text(tip.clone()));
                }
                interactive.into_any_element()
            } else {
                attach_tooltip(el, SharedString::from(id_prefix.to_owned()), style.tooltip.as_deref())
            }
        }

        ViewNode::Scroll {
            height,
            style,
            children,
        } => {
            let mut area = ScrollArea::new(SharedString::from(format!("{id_prefix}-scroll")))
                .vertical()
                .min_w_0();
            if let Some(h) = height {
                area = area.h(px(*h));
            } else {
                area = area.flex_1().min_h_0();
            }
            let inner = apply_style(
                column().min_w_0().gap(px(style.gap.unwrap_or(8.))),
                style,
                cx,
            )
            .children(children.iter().enumerate().map(|(i, child)| {
                render_view(child, &format!("{id_prefix}-s{i}"), host, cx)
            }));
            area.child(inner).into_any_element()
        }

        ViewNode::Spacer { size } => match size {
            Some(sz) => div().flex_none().size(px(*sz)).into_any_element(),
            None => div().flex_1().min_w_0().min_h_0().into_any_element(),
        },

        ViewNode::Card {
            title,
            subtitle,
            badge: badge_text,
            icon: icon_name,
            tone,
            style,
            children,
        } => {
            let fills = children.iter().any(|c| node_full_bleed(c, host));
            let glyph = icon_name
                .as_deref()
                .map(|name| resolve_icon(Some(name), IconName::Puzzle));
            let rendered_children = children
                .iter()
                .enumerate()
                .map(|(i, child)| render_view(child, &format!("{id_prefix}-k{i}"), host, cx))
                .collect();
            let el = card(
                title.clone().map(SharedString::from),
                subtitle.clone().map(SharedString::from),
                badge_text.clone().map(SharedString::from),
                glyph,
                *tone,
                fills,
                rendered_children,
                cx,
            );
            if style.is_empty() {
                el.into_any_element()
            } else {
                let el = apply_style(el, style, cx);
                attach_tooltip(
                    el,
                    SharedString::from(id_prefix.to_owned()),
                    style.tooltip.as_deref(),
                )
            }
        }

        ViewNode::Collapsible {
            id,
            title,
            badge: badge_text,
            open,
            default_open,
            action,
            children,
        } => {
            let mut col_el = Collapsible::new(
                SharedString::from(format!("{id_prefix}-col-{id}")),
                title.clone(),
            )
            .open(*open)
            .default_open(*default_open)
            .children(children.iter().enumerate().map(|(i, child)| {
                render_view(child, &format!("{id_prefix}-col-{i}"), host, cx)
            }));
            if let Some(b) = badge_text {
                col_el = col_el.badge(b.clone());
            }
            if let Some(act) = action {
                let cb = host.on_action(act, None);
                col_el = col_el.on_toggle(move |next, window, cx| {
                    cb(Some(if next { "true" } else { "false" }.into()), window, cx);
                });
            }
            col_el.into_any_element()
        }

        ViewNode::Heading { level, text: t } => heading(*level, t.clone(), cx).into_any_element(),

        ViewNode::Text {
            text: t,
            tone,
            bold,
            italic,
            mono,
        } => text(t.clone(), *tone, *bold, *italic, *mono, cx).into_any_element(),

        ViewNode::Icon { name, tone, size } => Icon::new(resolve_icon(Some(name), IconName::Sparkles))
            .size(*size)
            .color(if *tone == Tone::Neutral {
                colors.fg_muted
            } else {
                tone.text_color(colors)
            })
            .into_any_element(),

        ViewNode::Badge { text: t, tone } => badge(t.clone(), *tone, cx).into_any_element(),

        ViewNode::Stat {
            label,
            value,
            detail,
            tone,
        } => stat(
            label.clone(),
            value.clone(),
            detail.clone().map(SharedString::from),
            *tone,
            cx,
        )
        .into_any_element(),

        ViewNode::Progress {
            value,
            max,
            label,
            tone,
        } => progress_bar(*value, *max, label.clone().map(SharedString::from), *tone, cx)
            .into_any_element(),

        ViewNode::KeyValue { items } => key_value_list(items, cx).into_any_element(),

        ViewNode::Table { headers, rows } => data_table(headers, rows, cx).into_any_element(),

        ViewNode::BarChart { items } => bar_chart(items, cx).into_any_element(),

        ViewNode::Callout {
            title,
            text: t,
            icon: icon_name,
            tone,
        } => callout(
            title.clone().map(SharedString::from),
            t.clone(),
            icon_name
                .as_deref()
                .map(|n| resolve_icon(Some(n), IconName::Info)),
            *tone,
            cx,
        )
        .into_any_element(),

        ViewNode::Code { language, text: t } => {
            code_block(language.clone().map(SharedString::from), t.clone(), cx).into_any_element()
        }

        ViewNode::Divider => divider(cx).into_any_element(),

        ViewNode::Empty {
            title,
            detail,
            icon: icon_name,
        } => empty_state(
            title.clone(),
            detail.clone().map(SharedString::from),
            icon_name
                .as_deref()
                .map(|n| resolve_icon(Some(n), IconName::Info)),
            cx,
        )
        .into_any_element(),

        ViewNode::Timeline { items } => {
            timeline(id_prefix, items, touch, host.on_open_link(), cx).into_any_element()
        }

        ViewNode::Countdown {
            seconds,
            duration,
            label,
            running,
        } => Countdown::new(
            SharedString::from(format!("{id_prefix}-countdown")),
            *seconds,
            *duration,
            label.clone(),
        )
        .running(*running)
        .compact(host.is_compact())
        .into_any_element(),

        ViewNode::Button {
            label,
            action,
            payload,
            icon: icon_name,
            tone,
            subtle,
            disabled,
            tooltip,
        } => {
            let variant = if *tone == Tone::Danger {
                ButtonVariant::Danger
            } else if *tone == Tone::Accent && !*subtle {
                ButtonVariant::Primary
            } else if *subtle {
                ButtonVariant::Ghost
            } else {
                ButtonVariant::Subtle
            };
            let cb = host.on_action(action, payload.clone());
            let pay = payload.clone();
            let mut btn = Button::new(SharedString::from(id_prefix.to_owned()), label.clone())
                .size(control_size)
                .variant(variant)
                .disabled(*disabled)
                .on_click(move |_, window, cx| cb(pay.clone(), window, cx));
            if let Some(name) = icon_name.as_deref() {
                btn = btn.icon(resolve_icon(Some(name), IconName::Sparkles));
            }
            if let Some(tip) = tooltip {
                div()
                    .id(SharedString::from(format!("{id_prefix}-btn-tip")))
                    .tooltip(Tooltip::text(tip.clone()))
                    .child(btn)
                    .into_any_element()
            } else {
                btn.into_any_element()
            }
        }

        ViewNode::IconButton {
            icon: icon_name,
            action,
            payload,
            tooltip,
            disabled,
        } => {
            let cb = host.on_action(action, payload.clone());
            let pay = payload.clone();
            let mut btn = IconButton::new(
                SharedString::from(format!("{id_prefix}-ibtn")),
                resolve_icon(Some(icon_name), IconName::Sparkles),
            )
            .size(control_size)
            .disabled(*disabled)
            .on_click(move |_, window, cx| cb(pay.clone(), window, cx));
            if let Some(tip) = tooltip {
                btn = btn.tooltip(tip.clone());
            }
            btn.into_any_element()
        }

        ViewNode::TextInput {
            id,
            label,
            placeholder,
            value,
            action,
        } => {
            if let Some(entity) = host.resolve_input(id) {
                let container = column()
                    .min_w_0()
                    .gap_1()
                    .when_some(label.clone(), |c, l| c.child(small_label(l, colors.fg_muted)));
                host.wrap_input(id, &entity, container)
                    .child(Field::new(&entity).compact().clearable())
                    .into_any_element()
            } else {
                KeyedTextInput {
                    key: SharedString::from(format!("{id_prefix}-in-{id}")),
                    label: label.clone(),
                    placeholder: placeholder.clone(),
                    value: value.clone(),
                    on_action: host.on_action(action, None),
                }
                .into_any_element()
            }
        }

        ViewNode::Toggle {
            label,
            checked,
            action,
        } => {
            let cb = host.on_action(action, None);
            row()
                .justify_between()
                .gap_2()
                .child(div().flex_1().min_w_0().text_size(px(13.)).child(label.clone()))
                .child(
                    div().flex_shrink_0().child(
                        Switch::new(SharedString::from(id_prefix.to_owned()), *checked).on_change(
                            move |next, window, cx| {
                                cb(Some(if next { "true" } else { "false" }.into()), window, cx);
                            },
                        ),
                    ),
                )
                .into_any_element()
        }

        ViewNode::Checkbox {
            label,
            checked,
            action,
        } => {
            let cb = host.on_action(action, None);
            Checkbox::new(SharedString::from(format!("{id_prefix}-chk")), *checked)
                .label(label.clone())
                .on_change(move |next, window, cx| {
                    cb(Some(if next { "true" } else { "false" }.into()), window, cx);
                })
                .into_any_element()
        }

        ViewNode::Slider {
            id,
            label,
            value,
            min,
            max,
            step,
            action,
        } => {
            let cb = host.on_action(action, None);
            let mut slider = Slider::new(
                SharedString::from(format!("{id_prefix}-sl-{id}")),
                *value as f64,
            )
            .range(*min as f64, *max as f64)
            .step(*step as f64)
            .on_change(move |next, window, cx| {
                cb(Some(format!("{next}")), window, cx);
            });
            if let Some(l) = label {
                slider = slider.label(l.clone());
            }
            slider.into_any_element()
        }

        ViewNode::Select {
            id,
            label,
            selected,
            options,
            action,
        } => DeclarativeSelect {
            id: SharedString::from(format!("{id_prefix}-sel-{id}")),
            label: label.clone(),
            selected: selected.clone(),
            options: options.clone(),
            touch,
            on_select: host.on_action(action, None),
        }
        .into_any_element(),

        ViewNode::Tabs {
            active,
            items,
            action,
        } => {
            let cb = host.on_action(action, None);
            tabs(
                id_prefix,
                active,
                items,
                Rc::new(move |tab_id, window, cx| cb(Some(tab_id), window, cx)),
            )
            .into_any_element()
        }

        ViewNode::Custom(ext) => host.render_custom(ext, id_prefix, cx),
    }
}

struct KeyedInputState {
    input: Entity<TextInput>,
    last_prop: String,
    _sub: Subscription,
}

#[derive(IntoElement)]
struct KeyedTextInput {
    key: SharedString,
    label: Option<String>,
    placeholder: Option<String>,
    value: String,
    on_action: ActionCallback,
}

impl RenderOnce for KeyedTextInput {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let on_action = self.on_action;
        let initial_value = self.value.clone();
        let placeholder = self.placeholder.clone();
        let state = window.use_keyed_state(self.key, cx, |window, cx| {
            let input = cx.new(|cx| {
                let mut i = TextInput::new(window, cx);
                if let Some(ph) = &placeholder {
                    i = i.placeholder(ph.clone(), window, cx);
                }
                if !initial_value.is_empty() {
                    i.set_text(&initial_value, window, cx);
                }
                i
            });
            let cb = on_action.clone();
            let sub = cx.subscribe_in(&input, window, move |_, entity, event, window, cx| {
                if matches!(event, InputEvent::Changed | InputEvent::Submit) {
                    cb(Some(entity.read(cx).text().to_owned()), window, cx);
                }
            });
            KeyedInputState {
                input,
                last_prop: initial_value,
                _sub: sub,
            }
        });
        let entity = {
            let existing = state.read(cx);
            let needs_sync = existing.last_prop != self.value;
            let entity = existing.input.clone();
            if needs_sync {
                let next = self.value.clone();
                let next_for_state = next.clone();
                entity.update(cx, |input, cx| {
                    if input.text() != next {
                        input.set_text(&next, window, cx);
                    }
                });
                state.update(cx, |st, _| st.last_prop = next_for_state);
            }
            entity
        };
        let colors = cx.theme().colors.clone();
        column()
            .min_w_0()
            .gap_1()
            .when_some(self.label, |c, l| c.child(small_label(l, colors.fg_muted)))
            .child(Field::new(&entity).compact().clearable())
    }
}

#[derive(IntoElement)]
struct DeclarativeSelect {
    id: SharedString,
    label: Option<String>,
    selected: String,
    options: Vec<SelectOption>,
    touch: bool,
    on_select: ActionCallback,
}

impl RenderOnce for DeclarativeSelect {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let open_state = window.use_keyed_state(
            SharedString::from(format!("{}-open", self.id)),
            cx,
            |_, _| false,
        );
        let is_open = *open_state.read(cx);
        let colors = cx.theme().colors.clone();
        let current_label = self
            .options
            .iter()
            .find(|o| o.id == self.selected)
            .map(|o| o.label.clone())
            .unwrap_or_else(|| {
                if self.selected.is_empty() {
                    "Select…".into()
                } else {
                    self.selected.clone()
                }
            });
        let open_for_btn = open_state.clone();
        let trigger = Button::new(SharedString::from(format!("{}-btn", self.id)), current_label)
            .size(if self.touch {
                ControlSize::Lg
            } else {
                ControlSize::Sm
            })
            .variant(ButtonVariant::Subtle)
            .trailing_icon(if is_open {
                IconName::ChevronUp
            } else {
                IconName::ChevronDown
            })
            .on_click(move |_, _, cx| {
                open_for_btn.update(cx, |open, cx| {
                    *open = !*open;
                    cx.notify();
                });
            });
        column()
            .min_w_0()
            .gap_1()
            .when_some(self.label, |c, l| c.child(small_label(l, colors.fg_muted)))
            .child(trigger)
            .when(is_open, |c| {
                c.child(
                    column()
                        .min_w_0()
                        .gap_0p5()
                        .p_1()
                        .rounded(corner_radius(cx))
                        .bg(colors.overlay)
                        .border_1()
                        .border_color(colors.border)
                        .children(self.options.into_iter().enumerate().map(|(i, opt)| {
                            let choice = Choice::new(opt.id.clone(), opt.label);
                            let checked = opt.id == self.selected;
                            let cb = self.on_select.clone();
                            let open_close = open_state.clone();
                            let id = opt.id;
                            marked_row(
                                SharedString::from(format!("{}-opt-{i}", self.id)),
                                &choice,
                                None,
                                false,
                                Some(checked),
                                cx,
                            )
                            .on_click(move |_, window, cx| {
                                open_close.update(cx, |open, cx| {
                                    *open = false;
                                    cx.notify();
                                });
                                cb(Some(id.clone()), window, cx);
                            })
                        })),
                )
            })
    }
}
