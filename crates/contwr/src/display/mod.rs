mod gallery;
pub use gallery::{gallery, gallery_tile, labeled_swatch};

use std::rc::Rc;

use gpui::{
    AnyElement, App, Div, FontWeight, IntoElement, RenderOnce, SharedString, Styled, Window, div,
    prelude::*, px, rems, relative,
};
use serde::{Deserialize, Serialize};

use crate::controls::{Button, ButtonVariant, ProgressRing};
use crate::icons::{Icon, IconName};
use crate::layout::{column, icon, row};
use crate::theme::{ActiveTheme, ControlSize, IconSize, Tone, corner_radius};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeyValueItem {
    pub label: String,
    pub value: String,
    #[serde(default)]
    pub tone: Tone,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BarItem {
    pub label: String,
    pub value: f32,
    #[serde(default)]
    pub max: Option<f32>,
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(default)]
    pub tone: Tone,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabItem {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimelineItem {
    #[serde(default)]
    pub date: Option<String>,
    pub title: String,
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(default)]
    pub badge: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub tone: Tone,
}

pub fn heading(level: u8, text: impl Into<SharedString>, cx: &App) -> Div {
    let colors = &cx.theme().colors;
    let size = match level {
        1 => 22.,
        2 => 17.,
        3 => 13.5,
        _ => 12.5,
    };
    div()
        .text_size(px(size))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(if level >= 3 {
            colors.fg_muted
        } else {
            colors.fg
        })
        .child(text.into())
}

pub fn text(
    content: impl Into<SharedString>,
    tone: Tone,
    bold: bool,
    italic: bool,
    mono: bool,
    cx: &App,
) -> Div {
    let colors = &cx.theme().colors;
    div()
        .text_size(px(13.5))
        .text_color(tone.text_color(colors))
        .when(bold, |d| d.font_weight(FontWeight::SEMIBOLD))
        .when(italic, |d| d.italic())
        .when(mono, |d| d.font_family("monospace"))
        .child(content.into())
}

pub fn badge(label: impl Into<SharedString>, tone: Tone, cx: &App) -> Div {
    let colors = &cx.theme().colors;
    let tint = tone.accent_color(colors);
    div()
        .px_2()
        .py_0p5()
        .rounded(corner_radius(cx))
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .bg(if tone == Tone::Neutral || tone == Tone::Muted {
            colors.sunken
        } else {
            tint.opacity(0.12)
        })
        .text_color(if tone == Tone::Neutral {
            colors.fg_muted
        } else {
            tone.text_color(colors)
        })
        .child(label.into())
}

pub fn stat(
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    detail: Option<SharedString>,
    tone: Tone,
    cx: &App,
) -> Div {
    let colors = &cx.theme().colors;
    column()
        .min_w_0()
        .gap_0p5()
        .px_4()
        .py_3()
        .rounded(corner_radius(cx))
        .bg(colors.surface)
        .child(
            div()
                .text_size(px(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tone.text_color(colors))
                .child(value.into()),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(colors.fg_muted)
                .child(label.into()),
        )
        .when_some(detail, |c, d| {
            c.child(div().text_size(px(11.5)).text_color(colors.fg_muted).child(d))
        })
}

pub fn progress_bar(value: f32, max: f32, label: Option<SharedString>, tone: Tone, cx: &App) -> Div {
    let colors = &cx.theme().colors;
    let pct = if max.is_finite() && value.is_finite() && max > 0. {
        (value / max).clamp(0., 1.)
    } else {
        0.
    };
    let tint = tone.bar_color(colors);
    let pct_label = format!("{}%", (pct * 100.0).round() as u32);
    column()
        .min_w_0()
        .gap_1p5()
        .child(
            row()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.5))
                        .text_color(colors.fg)
                        .child(label.unwrap_or_default()),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(12.))
                        .text_color(colors.fg_muted)
                        .child(pct_label),
                ),
        )
        .child(
            div()
                .w_full()
                .h(px(4.))
                .rounded_full()
                .bg(colors.control_well())
                .overflow_hidden()
                .child(div().h_full().w(relative(pct)).bg(tint)),
        )
}

pub fn key_value_list(items: &[KeyValueItem], cx: &App) -> Div {
    let colors = &cx.theme().colors;
    let last = items.len().saturating_sub(1);
    column()
        .min_w_0()
        .children(items.iter().enumerate().map(|(index, item)| {
            row()
                .min_w_0()
                .justify_between()
                .gap_3()
                .py_1p5()
                .when(index < last, |r| {
                    r.border_b_1().border_color(colors.border.opacity(0.5))
                })
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.5))
                        .text_color(colors.fg_muted)
                        .child(item.label.clone()),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(item.tone.text_color(colors))
                        .child(item.value.clone()),
                )
        }))
}

pub fn data_table(headers: &[String], rows: &[Vec<String>], cx: &App) -> Div {
    let colors = &cx.theme().colors;
    let mut table = column()
        .min_w_0()
        .rounded(corner_radius(cx))
        .bg(colors.surface)
        .overflow_hidden();
    if !headers.is_empty() {
        table = table.child(
            row()
                .bg(colors.sunken.opacity(0.6))
                .px_3()
                .py_2()
                .gap_2()
                .children(headers.iter().map(|h| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.fg_muted)
                        .child(h.clone())
                })),
        );
    }
    for (r_idx, r) in rows.iter().enumerate() {
        table = table.child(
            row()
                .px_3()
                .py_2()
                .gap_2()
                .when(r_idx > 0 || !headers.is_empty(), |el| {
                    el.border_t_1().border_color(colors.border.opacity(0.45))
                })
                .children(r.iter().map(|cell| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.))
                        .child(cell.clone())
                })),
        );
    }
    table
}

pub fn bar_chart(items: &[BarItem], cx: &App) -> Div {
    let colors = &cx.theme().colors;
    let global_max = items
        .iter()
        .filter_map(|item| {
            let m = item.max.unwrap_or(item.value);
            (m.is_finite() && m > 0.).then_some(m)
        })
        .fold(0.0_f32, f32::max)
        .max(1.0);
    column()
        .min_w_0()
        .gap_2p5()
        .children(items.iter().map(|item| {
            let max_val = item
                .max
                .filter(|m| m.is_finite() && *m > 0.)
                .unwrap_or(global_max);
            let frac = if item.value.is_finite() && max_val > 0. {
                (item.value / max_val).clamp(0., 1.)
            } else {
                0.
            };
            let tint = item.tone.bar_color(colors);
            let right = item.detail.clone().unwrap_or_else(|| {
                if item.value.fract().abs() < 1e-5 {
                    format!("{}", item.value.round() as i64)
                } else {
                    format!("{:.1}", item.value)
                }
            });
            column()
                .min_w_0()
                .gap_1()
                .child(
                    row()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.))
                                .child(item.label.clone()),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(12.))
                                .text_color(colors.fg_muted)
                                .child(right),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(4.))
                        .rounded_full()
                        .bg(colors.control_well())
                        .overflow_hidden()
                        .child(div().h_full().w(relative(frac)).bg(tint)),
                )
        }))
}

pub fn callout(
    title: Option<SharedString>,
    text: impl Into<SharedString>,
    glyph: Option<IconName>,
    tone: Tone,
    cx: &App,
) -> Div {
    let colors = &cx.theme().colors;
    let tint = if tone == Tone::Neutral {
        colors.accent
    } else {
        tone.accent_color(colors)
    };
    let show_header = title.is_some() || glyph.is_some();
    column()
        .min_w_0()
        .gap_1()
        .px_4()
        .py_3()
        .rounded(corner_radius(cx))
        .border_l_2()
        .border_color(tint.opacity(0.75))
        .bg(colors.surface)
        .when(show_header, |c| {
            c.child(
                row()
                    .gap_1p5()
                    .child(icon(glyph.unwrap_or(IconName::Info), tint))
                    .when_some(title, |r, t| {
                        r.child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if tone == Tone::Muted {
                                    colors.fg_muted
                                } else {
                                    colors.fg
                                })
                                .child(t),
                        )
                    }),
            )
        })
        .child(
            div()
                .text_size(px(13.))
                .text_color(colors.fg_muted)
                .child(text.into()),
        )
}

pub fn code_block(language: Option<SharedString>, text: impl Into<SharedString>, cx: &App) -> Div {
    let colors = &cx.theme().colors;
    column()
        .min_w_0()
        .p_3()
        .gap_1p5()
        .rounded(corner_radius(cx))
        .bg(colors.sunken)
        .when_some(language, |c, lang| {
            c.child(
                div()
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.fg_muted)
                    .child(lang),
            )
        })
        .child(
            div()
                .text_size(px(12.5))
                .font_family("monospace")
                .text_color(colors.fg)
                .child(text.into()),
        )
}

pub fn divider(cx: &App) -> Div {
    div()
        .w_full()
        .h(px(1.))
        .my_1()
        .bg(cx.theme().colors.border.opacity(0.6))
}

pub fn empty_state(
    title: impl Into<SharedString>,
    detail: Option<SharedString>,
    glyph: Option<IconName>,
    cx: &App,
) -> Div {
    let colors = &cx.theme().colors;
    column()
        .items_center()
        .justify_center()
        .gap_1p5()
        .px_6()
        .py_8()
        .rounded(corner_radius(cx))
        .bg(colors.surface.opacity(0.6))
        .when_some(glyph, |c, g| {
            c.child(Icon::new(g).size(IconSize::Lg).color(colors.fg_muted))
        })
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.fg)
                .child(title.into()),
        )
        .when_some(detail, |c, d| {
            c.child(
                div()
                    .text_size(px(12.5))
                    .text_color(colors.fg_muted)
                    .child(d),
            )
        })
}

#[allow(clippy::too_many_arguments)]
pub fn card(
    title: Option<SharedString>,
    subtitle: Option<SharedString>,
    badge_text: Option<SharedString>,
    glyph: Option<IconName>,
    tone: Tone,
    fill_height: bool,
    children: Vec<AnyElement>,
    cx: &App,
) -> Div {
    let colors = &cx.theme().colors;
    let tint = tone.accent_color(colors);
    let icon_tint = if tone == Tone::Neutral {
        colors.fg_muted
    } else {
        tint
    };
    let bg = match tone {
        Tone::Neutral | Tone::Muted => colors.surface,
        _ => colors.surface.blend(tint.opacity(0.04)),
    };
    let has_header = title.is_some() || badge_text.is_some() || glyph.is_some();
    let header_subtitle = subtitle.clone();
    column()
        .min_w_0()
        .when(fill_height, |c| c.flex_1().min_h_0())
        .gap_3()
        .p_4()
        .rounded(corner_radius(cx))
        .bg(bg)
        .when(has_header, |card| {
            card.child(
                column()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        row()
                            .justify_between()
                            .gap_2()
                            .child(
                                row()
                                    .gap_1p5()
                                    .min_w_0()
                                    .when_some(glyph, |r, g| r.child(icon(g, icon_tint)))
                                    .when_some(title, |r, t| {
                                        r.child(
                                            div()
                                                .text_size(px(15.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .truncate()
                                                .child(t),
                                        )
                                    }),
                            )
                            .when_some(badge_text, |r, b| {
                                r.child(
                                    div()
                                        .flex_shrink_0()
                                        .text_size(px(12.))
                                        .text_color(colors.fg_muted)
                                        .child(b),
                                )
                            }),
                    )
                    .when_some(header_subtitle, |hdr, sub| {
                        hdr.child(
                            div()
                                .text_size(px(12.))
                                .text_color(colors.fg_muted)
                                .child(sub),
                        )
                    }),
            )
        })
        .when(!has_header && subtitle.is_some(), |card| {
            card.child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.fg_muted)
                    .child(subtitle.unwrap_or_default()),
            )
        })
        .children(children)
}

pub type SelectCallback = Rc<dyn Fn(String, &mut Window, &mut App)>;
pub type ToggleCallback = Rc<dyn Fn(bool, &mut Window, &mut App)>;

pub fn tabs(
    id_prefix: &str,
    active: &str,
    items: &[TabItem],
    on_select: SelectCallback,
) -> Div {
    row()
        .flex_wrap()
        .gap_1()
        .children(items.iter().enumerate().map(|(i, item)| {
            let selected = item.id == active;
            let tab_id = item.id.clone();
            let cb = on_select.clone();
            Button::new(
                SharedString::from(format!("{id_prefix}-tab-{i}")),
                item.label.clone(),
            )
            .size(ControlSize::Md)
            .variant(if selected {
                ButtonVariant::Subtle
            } else {
                ButtonVariant::Ghost
            })
            .on_click(move |_, window, cx| cb(tab_id.clone(), window, cx))
        }))
}

pub type OpenPathCallback = Rc<dyn Fn(String, bool, &mut Window, &mut App)>;

pub fn timeline(
    id_prefix: &str,
    items: &[TimelineItem],
    touch: bool,
    on_open_path: Option<OpenPathCallback>,
    cx: &App,
) -> Div {
    let colors = &cx.theme().colors;
    let total = items.len();
    column()
        .min_w_0()
        .gap_2()
        .children(items.iter().enumerate().map(|(i, item)| {
            let tint = if item.tone == Tone::Neutral {
                colors.accent
            } else {
                item.tone.accent_color(colors)
            };
            let mut item_card = column()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .px_3()
                .py_2p5()
                .rounded(corner_radius(cx))
                .bg(colors.surface)
                .child(
                    row()
                        .justify_between()
                        .gap_2()
                        .child(
                            row()
                                .gap_2()
                                .items_baseline()
                                .min_w_0()
                                .when_some(item.date.clone(), |r, date| {
                                    r.child(
                                        div()
                                            .flex_shrink_0()
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(colors.accent)
                                            .child(date),
                                    )
                                })
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(item.title.clone()),
                                ),
                        )
                        .when_some(item.badge.clone(), |r, b| {
                            r.child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(11.5))
                                    .text_color(colors.fg_muted)
                                    .child(b),
                            )
                        }),
                )
                .when_some(item.detail.clone(), |c, detail| {
                    c.child(
                        div()
                            .text_size(px(12.5))
                            .text_color(colors.fg_muted)
                            .child(detail),
                    )
                });
            if let (Some(path), Some(open)) = (item.path.clone(), on_open_path.clone()) {
                item_card = item_card.child(
                    div().pt_1().child(
                        Button::new(
                            SharedString::from(format!("{id_prefix}-tl-{i}")),
                            "Open document",
                        )
                        .icon(IconName::ArrowUpRight)
                        .size(if touch {
                            ControlSize::Lg
                        } else {
                            ControlSize::Sm
                        })
                        .variant(ButtonVariant::Subtle)
                        .on_click(move |event, window, cx| {
                            open(path.clone(), event.modifiers().secondary(cx), window, cx);
                        }),
                    ),
                );
            }
            row()
                .items_stretch()
                .gap_3()
                .child(
                    column()
                        .items_center()
                        .w(px(12.))
                        .pt_3()
                        .child(div().size(px(7.)).rounded_full().bg(tint.opacity(0.85)))
                        .when(i + 1 < total, |c| {
                            c.child(div().w(px(1.)).flex_1().mt_1().bg(colors.border))
                        }),
                )
                .child(item_card)
        }))
}

/// Live countdown timer with optional progress ring. Only schedules ticks while visible and running.
#[derive(IntoElement)]
pub struct Countdown {
    id: SharedString,
    seconds: i64,
    duration: u32,
    label: SharedString,
    running: bool,
    compact: bool,
}

impl Countdown {
    pub fn new(
        id: impl Into<SharedString>,
        seconds: i64,
        duration: u32,
        label: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            seconds,
            duration: duration.max(1),
            label: label.into(),
            running: false,
            compact: false,
        }
    }

    pub fn running(mut self, running: bool) -> Self {
        self.running = running;
        self
    }

    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }
}

impl RenderOnce for Countdown {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.running {
            window.use_keyed_state(self.id.clone(), cx, |window, cx| {
                cx.spawn_in(window, async move |ticker, cx| {
                    loop {
                        cx.background_executor()
                            .timer(std::time::Duration::from_secs(1))
                            .await;
                        if ticker.update(cx, |_, cx| cx.notify()).is_err() {
                            break;
                        }
                    }
                })
            });
        }
        let seconds = self.seconds.unsigned_abs();
        let sign = if self.seconds < 0 { "+" } else { "" };
        let face = if self.compact {
            row().gap_3()
        } else {
            column()
        }
        .items_center()
        .child(
            div()
                .text_size(px(26.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(format!("{sign}{:02}:{:02}", seconds / 60, seconds % 60)),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(cx.theme().colors.fg_muted)
                .child(self.label),
        );
        let progress = (1. - self.seconds as f32 / self.duration as f32).clamp(0., 1.);
        row()
            .debug_selector(|| "plugin-countdown".into())
            .justify_center()
            .child(if self.compact {
                face.into_any_element()
            } else {
                ProgressRing::new(self.id, progress)
                    .size(rems(9.))
                    .inside(face)
                    .into_any_element()
            })
    }
}

/// Disclosure container with controlled or keyed uncontrolled open state.
#[derive(IntoElement)]
pub struct Collapsible {
    id: SharedString,
    title: SharedString,
    badge: Option<SharedString>,
    open: Option<bool>,
    default_open: bool,
    on_toggle: Option<ToggleCallback>,
    children: Vec<AnyElement>,
}

impl Collapsible {
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            badge: None,
            open: None,
            default_open: false,
            on_toggle: None,
            children: Vec::new(),
        }
    }

    pub fn badge(mut self, badge: impl Into<SharedString>) -> Self {
        self.badge = Some(badge.into());
        self
    }

    pub fn open(mut self, open: Option<bool>) -> Self {
        self.open = open;
        self
    }

    pub fn default_open(mut self, default_open: bool) -> Self {
        self.default_open = default_open;
        self
    }

    pub fn on_toggle(mut self, cb: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(cb));
        self
    }

    pub fn children(mut self, children: impl IntoIterator<Item = AnyElement>) -> Self {
        self.children.extend(children);
        self
    }
}

impl RenderOnce for Collapsible {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(
            SharedString::from(format!("{}-open", self.id)),
            cx,
            |_, _| self.default_open,
        );
        let is_open = self.open.unwrap_or_else(|| *state.read(cx));
        let colors = cx.theme().colors.clone();
        let on_toggle = self.on_toggle;
        let state_for_click = state.clone();
        let chevron = if is_open {
            IconName::ChevronDown
        } else {
            IconName::ChevronRight
        };
        column()
            .min_w_0()
            .rounded(corner_radius(cx))
            .bg(colors.surface)
            .overflow_hidden()
            .child(
                row()
                    .id(SharedString::from(format!("{}-hdr", self.id)))
                    .role(gpui::Role::Button)
                    .aria_label(self.title.clone())
                    .tab_index(0)
                    .cursor_pointer()
                    .px_3()
                    .py_2()
                    .gap_2()
                    .hover(|s| s.bg(colors.hover))
                    .on_click(move |_, window, cx| {
                        let next = !is_open;
                        state_for_click.update(cx, |open, cx| {
                            *open = next;
                            cx.notify();
                        });
                        if let Some(cb) = &on_toggle {
                            cb(next, window, cx);
                        }
                    })
                    .child(icon(chevron, colors.fg_muted))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.fg)
                            .child(self.title),
                    )
                    .when_some(self.badge, |r, b| {
                        r.child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(11.5))
                                .text_color(colors.fg_muted)
                                .child(b),
                        )
                    }),
            )
            .when(is_open, |c| {
                c.child(
                    column()
                        .min_w_0()
                        .gap_2()
                        .px_3()
                        .pb_3()
                        .pt_1()
                        .children(self.children),
                )
            })
    }
}
