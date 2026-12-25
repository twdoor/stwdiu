use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gpui::{
    App, AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement, Modifiers,
    ParentElement, Render, StatefulInteractiveElement, Styled, TestAppContext, VisualTestContext,
    Window, div, px, size,
};
use contwr::{
    ActiveTheme, IconName, IntoPx, Mode, Motion, Theme, Tone,
    canvas::{Frame, Viewport},
    controls::{
        Button, Checkbox, Field, Highlight, IconButton, InputEvent, Redo, ScrollArea, Slider,
        Switch, TextInput, Undo,
    },
    declarative::{
        ActionCallback, CustomNode, SelectOption, StyleProps, ViewHost, ViewNode, render_view,
    },
    display::{BarItem, KeyValueItem, TabItem, TimelineItem},
    icons::{known_icon_names, parse_icon_name, resolve_icon},
    markdown::{Diagram, Latex, diagram_svg, formula_svg, markdown_highlights, markdown_tree},
    overlays::ImageViewer,
    search::{SearchPanel, match_rank},
    surfaces::{Cutout, Reveal, paper_shadows, paper_shadows_with, scroll_edges},
};

fn init_for_tests(cx: &mut gpui::App) {
    let _ = contwr::init(cx);
}

#[gpui::test]
fn theme_update_syncs_base_theme_and_steady_caret(cx: &mut TestAppContext) {
    cx.update(|cx| {
        init_for_tests(cx);
        let base = gpui_base::Theme::global(cx);
        assert_eq!(base.appearance, gpui_base::ThemeAppearance::Dark);
        assert_eq!(base.tokens.colors.background, cx.theme().colors.bg);
        assert_eq!(base.tokens.colors.accent, cx.theme().colors.accent);
        assert_eq!(base.cursor_blink, gpui_base::input::CursorBlink::steady());

        Theme::set_mode_now(Mode::Light, cx);
        let base = gpui_base::Theme::global(cx);
        assert_eq!(base.appearance, gpui_base::ThemeAppearance::Light);
        assert_eq!(base.tokens.colors.background, cx.theme().colors.bg);
        assert_eq!(base.tokens.radius.md, px(6.0));

        Theme::update(cx, |theme| {
            theme.radius_px = 12.0;
            theme.steady_caret = false;
        });
        let base = gpui_base::Theme::global(cx);
        assert_eq!(base.tokens.radius.md, px(12.0));
        assert_eq!(base.cursor_blink, gpui_base::input::CursorBlink::default());
    });
}

struct InputHost {
    input: Entity<TextInput>,
    events: Rc<std::cell::RefCell<Vec<InputEvent>>>,
    _sub: gpui::Subscription,
}

impl InputHost {
    fn new(multi: bool, window: &mut Window, cx: &mut gpui::Context<Self>) -> Self {
        let events = Rc::new(std::cell::RefCell::new(Vec::new()));
        let input = cx.new(|cx| {
            let mut field = TextInput::new(window, cx);
            if multi {
                field = field.multi_line(2, 6, window, cx);
            }
            field.highlighter(
                |text, cx| {
                    if let Some(at) = text.find("mark") {
                        vec![(at..at + 4, Highlight::new(cx.theme().colors.accent))]
                    } else {
                        Vec::new()
                    }
                },
                cx,
            )
        });
        let log = events.clone();
        let _sub = cx.subscribe(&input, move |_, _, event: &InputEvent, _| {
            log.borrow_mut().push(*event);
        });
        Self {
            input,
            events,
            _sub,
        }
    }
}

impl Render for InputHost {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div().w(px(240.0)).p_2().child(self.input.clone())
    }
}

#[gpui::test]
fn text_input_insert_undo_group_noop_enter_and_deferred_ops(cx: &mut TestAppContext) {
    cx.update(init_for_tests);
    let handle = cx.open_window(size(px(320.0), px(200.0)), |window, cx| {
        InputHost::new(false, window, cx)
    });
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();

    let (input, events) = handle
        .update(cx, |view, window, cx| {
            let input = view.input.clone();
            let focus = input.read(cx).focus().clone();
            window.focus(&focus, cx);
            (input, view.events.clone())
        })
        .unwrap();

    // set_text places selection at end and emits exactly one Changed.
    handle
        .update(cx, |_, window, cx| {
            input.update(cx, |field, cx| field.set_text("hello mark", window, cx));
        })
        .unwrap();
    app.run_until_parked();
    cx.update(|cx| {
        assert_eq!(input.read(cx).text(), "hello mark");
        assert_eq!(input.read(cx).selection(), 10..10);
        assert_eq!(events.borrow().as_slice(), &[InputEvent::Changed]);
    });

    // Programmatic insert increments edits by exactly 1, tracks edited_from, and emits 1 Changed.
    events.borrow_mut().clear();
    let before_edits = cx.update(|cx| input.read(cx).edits().0);
    handle
        .update(cx, |_, window, cx| {
            input.update(cx, |field, cx| {
                field.select(6..10, cx);
                field.insert("world", window, cx);
            });
        })
        .unwrap();
    app.run_until_parked();
    cx.update(|cx| {
        assert_eq!(input.read(cx).text(), "hello world");
        assert_eq!(input.read(cx).edited_from(), 6..10);
        assert_eq!(input.read(cx).edits().0, before_edits + 1);
        assert_eq!(events.borrow().as_slice(), &[InputEvent::Changed]);
    });

    // Pressing Enter in single-line mode emits Submit without a spurious Changed.
    events.borrow_mut().clear();
    cx.simulate_keystrokes(handle.into(), "enter");
    app.run_until_parked();
    assert_eq!(events.borrow().as_slice(), &[InputEvent::Submit]);

    // begin_undo_group / end_undo_group preserves final selection across Undo/Redo.
    handle
        .update(cx, |_, window, cx| {
            input.update(cx, |field, cx| {
                field.select(6..11, cx);
                field.begin_undo_group(cx);
                field.insert("**world**", window, cx);
                field.select(8..13, cx);
                field.end_undo_group(cx);
            });
        })
        .unwrap();
    app.run_until_parked();
    handle
        .update(cx, |_, window, cx| {
            input.read(cx).focus().clone().dispatch_action(&Undo, window, cx);
        })
        .unwrap();
    app.run_until_parked();
    cx.update(|cx| {
        assert_eq!(input.read(cx).text(), "hello world");
        assert_eq!(input.read(cx).selection(), 6..11);
    });
    handle
        .update(cx, |_, window, cx| {
            input.read(cx).focus().clone().dispatch_action(&Redo, window, cx);
        })
        .unwrap();
    app.run_until_parked();
    cx.update(|cx| {
        assert_eq!(input.read(cx).text(), "hello **world**");
        assert_eq!(input.read(cx).selection(), 8..13);
    });

    // Deferred mutations update cache immediately and replay cleanly on the next render.
    events.borrow_mut().clear();
    cx.update(|cx| {
        input.update(cx, |field, cx| {
            field.set_text_deferred("alpha", cx);
            field.select(5..5, cx);
            field.insert_deferred(" beta", cx);
        });
        assert_eq!(input.read(cx).text(), "alpha beta");
    });
    app.update(|window, cx| window.simulate_next_frame(cx));
    app.run_until_parked();
    cx.update(|cx| {
        assert_eq!(input.read(cx).text(), "alpha beta");
        assert_eq!(input.read(cx).selection(), 10..10);
        assert_eq!(
            events.borrow().as_slice(),
            &[InputEvent::Changed, InputEvent::Changed]
        );
    });
}

#[gpui::test]
fn text_input_multiline_bounds_for_range_splits_lines(cx: &mut TestAppContext) {
    cx.update(init_for_tests);
    let handle = cx.open_window(size(px(280.0), px(220.0)), |window, cx| {
        InputHost::new(true, window, cx)
    });
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    let content = "First line\nSecond line\nThird line";
    handle
        .update(cx, |view, window, cx| {
            view.input
                .update(cx, |field, cx| field.set_text(content, window, cx));
        })
        .unwrap();
    app.update(|window, cx| window.simulate_next_frame(cx));
    app.run_until_parked();

    handle
        .update(cx, |view, _, cx| {
            let field = view.input.read(cx);
            let single = field.bounds_for_range(0..5, cx);
            assert_eq!(single.len(), 1);
            let multi = field.bounds_for_range(0..content.len(), cx);
            assert!(multi.len() >= 3, "expected >=3 line boxes, got {multi:?}");
            assert!(multi.last().unwrap().top() > multi[0].top());
        })
        .unwrap();
}

struct ControlsHost {
    focus: FocusHandle,
    clicks: Rc<Cell<usize>>,
    switched: Rc<Cell<bool>>,
    checked: Rc<Cell<bool>>,
    value: Rc<Cell<f64>>,
}

impl Render for ControlsHost {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let clicks = self.clicks.clone();
        let switched = self.switched.clone();
        let checked = self.checked.clone();
        let value = self.value.clone();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .track_focus(&self.focus)
            .child(
                div()
                    .debug_selector(|| "test-button".into())
                    .child(Button::new("btn", "Action").on_click(move |_, _, _| {
                        clicks.set(clicks.get() + 1);
                    })),
            )
            .child(
                div().debug_selector(|| "test-switch".into()).child(
                    Switch::new("sw", switched.get())
                        .label("Enabled")
                        .on_change(move |next, _, _| switched.set(next)),
                ),
            )
            .child(
                div().debug_selector(|| "test-checkbox".into()).child(
                    Checkbox::new("cb", checked.get())
                        .label("Confirm")
                        .on_change(move |next, _, _| checked.set(next)),
                ),
            )
            .child(
                div().debug_selector(|| "test-slider".into()).child(
                    Slider::new("sl", value.get())
                        .range(0.0, 12.0)
                        .step(1.0)
                        .label("Radius")
                        .on_change(move |next, _, _| value.set(next)),
                ),
            )
    }
}

#[gpui::test]
fn controls_click_toggle_and_slider_home_key_preserve_focus(cx: &mut TestAppContext) {
    cx.update(init_for_tests);
    let clicks = Rc::new(Cell::new(0));
    let switched = Rc::new(Cell::new(false));
    let checked = Rc::new(Cell::new(false));
    let value = Rc::new(Cell::new(6.0));
    let (c1, s1, ch1, v1) = (clicks.clone(), switched.clone(), checked.clone(), value.clone());
    let handle = cx.open_window(size(px(320.0), px(260.0)), move |window, cx| {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        ControlsHost {
            focus,
            clicks: c1,
            switched: s1,
            checked: ch1,
            value: v1,
        }
    });
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();

    let btn = app.debug_bounds("test-button").unwrap();
    app.simulate_click(btn.center(), Modifiers::default());
    assert_eq!(clicks.get(), 1);
    handle
        .update(cx, |view, window, _| {
            assert!(
                view.focus.focus_handle_for_check(window).is_focused(window),
                "clicking Button must keep existing focus"
            );
        })
        .unwrap();

    let sw = app.debug_bounds("test-switch").unwrap();
    app.simulate_click(sw.center(), Modifiers::default());
    assert!(switched.get());

    let cb = app.debug_bounds("test-checkbox").unwrap();
    app.simulate_click(cb.center(), Modifiers::default());
    assert!(checked.get());

    let sl = app.debug_bounds("test-slider").unwrap();
    app.simulate_click(sl.center(), Modifiers::default());
    cx.simulate_keystrokes(handle.into(), "home");
    assert_eq!(value.get(), 0.0);
}

trait FocusCheck {
    fn focus_handle_for_check(&self, _: &Window) -> &FocusHandle;
}

impl FocusCheck for FocusHandle {
    fn focus_handle_for_check(&self, _: &Window) -> &FocusHandle {
        self
    }
}

#[test]
fn canvas_frame_and_viewport_transforms() {
    let a = Frame::new(10.0, 20.0, 100.0, 50.0);
    let b = Frame::new(50.0, 10.0, 80.0, 90.0);
    let u = a.union(&b);
    assert_eq!(u, Frame::new(10.0, 10.0, 120.0, 90.0));
    assert!(u.contains(a.center()));

    let vp = Viewport::new(20.0, 40.0, 2.0);
    let canvas_pt = (70.0, 90.0);
    let view_pt = vp.to_view(canvas_pt);
    assert_eq!(view_pt, (100.0, 100.0));
    assert_eq!(vp.to_canvas(view_pt), canvas_pt);

    let zoomed = vp.zoomed(2.0, view_pt);
    assert_eq!(zoomed.zoom, 4.0);
    assert_eq!(zoomed.to_canvas(view_pt), canvas_pt);

    let panned = vp.panned((20.0, -40.0));
    assert_eq!(panned, Viewport::new(10.0, 60.0, 2.0));

    let fitted = Viewport::fitting(u, (300.0, 200.0), 10.0);
    assert!(fitted.zoom > 0.0 && fitted.zoom <= 1.0);
}

#[gpui::test]
fn markdown_parse_highlights_latex_and_diagram_smoke(cx: &mut TestAppContext) {
    cx.update(init_for_tests);
    let source = "# Title\n\nSome **bold** text and $x^2$.\n";
    let tree = markdown_tree(source);
    assert!(tree.children().is_some_and(|nodes| !nodes.is_empty()));
    cx.update(|cx| {
        let spans = markdown_highlights(source, cx);
        assert!(!spans.is_empty());
    });

    assert!(Latex::parse("area", r"A = \pi r^2").is_ok());
    let math_svg = formula_svg(r"A = \pi r^2", true).expect("formula svg");
    assert!(math_svg.contains("<svg"));

    let _diagram = Diagram::new("flow", "graph LR\n  Draft --> Ship");
    let chart_svg = diagram_svg("graph LR\n  Draft --> Ship").expect("diagram svg");
    assert!(chart_svg.contains("<svg"));
}

type EventLog = Rc<RefCell<Vec<(String, Option<String>)>>>;

#[derive(Clone)]
struct RecordingHost {
    events: EventLog,
}

impl ViewHost<CustomNode> for RecordingHost {
    fn on_action(&self, action: &str, _payload: Option<String>) -> ActionCallback {
        let events = self.events.clone();
        let action = action.to_owned();
        Rc::new(move |payload, _, _| {
            events.borrow_mut().push((action.clone(), payload));
        })
    }

    fn render_custom(&self, ext: &CustomNode, id_prefix: &str, cx: &App) -> gpui::AnyElement {
        let cb = self.on_action("custom_click", Some(ext.kind.clone()));
        let kind = ext.kind.clone();
        let selector = format!("custom-{}", ext.kind);
        div()
            .id(gpui::SharedString::from(format!("{id_prefix}-custom")))
            .debug_selector(move || selector.clone())
            .px_2()
            .py_1()
            .bg(cx.theme().colors.surface)
            .child(format!("custom:{kind}"))
            .on_click(move |_, window, cx| cb(Some(kind.clone()), window, cx))
            .into_any_element()
    }
}

struct DeclarativeGallery {
    host: RecordingHost,
    tree: ViewNode<CustomNode>,
    btn_node: ViewNode<CustomNode>,
    chk_node: ViewNode<CustomNode>,
    tabs_node: ViewNode<CustomNode>,
    col_node: ViewNode<CustomNode>,
    custom_node: ViewNode<CustomNode>,
}

impl Render for DeclarativeGallery {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .child(
                div()
                    .debug_selector(|| "decl-btn".into())
                    .child(render_view(&self.btn_node, "b", &self.host, cx)),
            )
            .child(
                div()
                    .debug_selector(|| "decl-chk".into())
                    .child(render_view(&self.chk_node, "c", &self.host, cx)),
            )
            .child(
                div()
                    .self_start()
                    .debug_selector(|| "decl-tabs".into())
                    .child(render_view(&self.tabs_node, "t", &self.host, cx)),
            )
            .child(
                div()
                    .debug_selector(|| "decl-col".into())
                    .child(render_view(&self.col_node, "d", &self.host, cx)),
            )
            .child(render_view(&self.custom_node, "x", &self.host, cx))
            .child(render_view(&self.tree, "all", &self.host, cx))
    }
}

#[gpui::test]
fn declarative_view_renders_all_widgets_and_dispatches_host_hooks(cx: &mut TestAppContext) {
    cx.update(init_for_tests);
    let events: EventLog = Rc::default();
    let host = RecordingHost {
        events: events.clone(),
    };
    let tree = ViewNode::Column {
        gap: Some(6.0),
        style: StyleProps::default(),
        children: vec![
            ViewNode::Row {
                gap: Some(4.0),
                wrap: true,
                style: StyleProps::default(),
                children: vec![
                    ViewNode::Badge {
                        text: "New".into(),
                        tone: Tone::Accent,
                    },
                    ViewNode::Spacer { size: None },
                    ViewNode::IconButton {
                        icon: "settings".into(),
                        action: "settings".into(),
                        payload: None,
                        tooltip: Some("Settings".into()),
                        disabled: false,
                    },
                ],
            },
            ViewNode::Card {
                title: Some("Overview".into()),
                subtitle: Some("Live stats".into()),
                badge: Some("v1".into()),
                icon: Some("sparkles".into()),
                tone: Tone::Accent,
                style: StyleProps::default(),
                children: vec![
                    ViewNode::Stat {
                        label: "Items".into(),
                        value: "42".into(),
                        detail: Some("+3".into()),
                        tone: Tone::Success,
                    },
                    ViewNode::Progress {
                        value: 50.0,
                        max: 100.0,
                        label: Some("Goal".into()),
                        tone: Tone::Success,
                    },
                    ViewNode::KeyValue {
                        items: vec![KeyValueItem {
                            label: "Mode".into(),
                            value: "Fast".into(),
                            tone: Tone::Neutral,
                        }],
                    },
                    ViewNode::Table {
                        headers: vec!["A".into(), "B".into()],
                        rows: vec![vec!["1".into(), "2".into()]],
                    },
                    ViewNode::BarChart {
                        items: vec![BarItem {
                            label: "Ch1".into(),
                            value: 10.0,
                            max: Some(20.0),
                            detail: None,
                            tone: Tone::Accent,
                        }],
                    },
                    ViewNode::Callout {
                        title: None,
                        text: "Plain callout".into(),
                        icon: None,
                        tone: Tone::Warning,
                    },
                    ViewNode::TextInput {
                        id: "fallback-q".into(),
                        label: Some("Filter".into()),
                        placeholder: Some("Type...".into()),
                        value: "abc".into(),
                        action: "search".into(),
                    },
                    ViewNode::Slider {
                        id: "vol".into(),
                        label: Some("Volume".into()),
                        value: 25.0,
                        min: 0.0,
                        max: 100.0,
                        step: 5.0,
                        action: "volume".into(),
                    },
                    ViewNode::Select {
                        id: "pick".into(),
                        label: Some("Pick".into()),
                        selected: "a".into(),
                        options: vec![
                            SelectOption {
                                id: "a".into(),
                                label: "Alpha".into(),
                            },
                            SelectOption {
                                id: "b".into(),
                                label: "Beta".into(),
                            },
                        ],
                        action: "pick".into(),
                    },
                    ViewNode::Timeline {
                        items: vec![TimelineItem {
                            date: Some("Day 1".into()),
                            title: "Start".into(),
                            detail: Some("Kickoff".into()),
                            badge: None,
                            path: None,
                            tone: Tone::Accent,
                        }],
                    },
                    ViewNode::Countdown {
                        seconds: 60,
                        duration: 120,
                        label: "Sprint".into(),
                        running: false,
                    },
                ],
            },
        ],
    };

    let btn_node = ViewNode::Button {
        label: "Run".into(),
        action: "run".into(),
        payload: Some("go".into()),
        icon: Some("play".into()),
        tone: Tone::Accent,
        subtle: false,
        disabled: false,
        tooltip: None,
    };
    let chk_node = ViewNode::Checkbox {
        label: "Active".into(),
        checked: false,
        action: "active".into(),
    };
    let tabs_node = ViewNode::Tabs {
        active: "a".into(),
        items: vec![TabItem {
            id: "a".into(),
            label: "Tab A".into(),
        }],
        action: "tab".into(),
    };
    let col_node = ViewNode::Collapsible {
        id: "sec".into(),
        title: "Details".into(),
        badge: Some("1".into()),
        open: None,
        default_open: false,
        action: Some("toggle_sec".into()),
        children: vec![ViewNode::Divider],
    };
    let custom_node = ViewNode::Custom(CustomNode {
        kind: "widget".into(),
        props: serde_json::json!({}),
        children: Vec::new(),
    });

    let (_view, app) = cx.add_window_view(|_, _| DeclarativeGallery {
        host,
        tree,
        btn_node,
        chk_node,
        tabs_node,
        col_node,
        custom_node,
    });
    app.run_until_parked();
    assert!(app.debug_bounds("plugin-countdown").is_some());

    for selector in ["decl-btn", "decl-chk", "decl-tabs", "decl-col", "custom-widget"] {
        let bounds = app.debug_bounds(selector).expect(selector);
        app.simulate_click(bounds.center(), Modifiers::default());
        app.run_until_parked();
    }

    let fired = events.borrow();
    assert!(fired.contains(&("run".into(), Some("go".into()))));
    assert!(fired.contains(&("active".into(), Some("true".into()))));
    assert!(fired.contains(&("tab".into(), Some("a".into()))));
    assert!(fired.contains(&("toggle_sec".into(), Some("true".into()))));
    assert!(fired.contains(&("custom_click".into(), Some("widget".into()))));
}

struct OverlayGallery {
    input: Entity<TextInput>,
    clicked: Rc<Cell<bool>>,
}

impl Render for OverlayGallery {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let clicked = self.clicked.clone();
        div()
            .flex()
            .items_start()
            .gap_2()
            .p_2()
            .child(Field::new(&self.input).clearable().icon(IconName::Search))
            .child(
                div()
                    .flex_none()
                    .debug_selector(|| "gallery-icon-btn".into())
                    .child(
                        IconButton::new("ib", IconName::Settings)
                            .tooltip("Open settings")
                            .on_click(move |_, _, _| clicked.set(true)),
                    ),
            )
    }
}

#[gpui::test]
fn surfaces_search_icons_field_icon_button_and_image_viewer(cx: &mut TestAppContext) {
    cx.update(init_for_tests);
    // Icons
    assert!(known_icon_names().len() >= 100);
    assert_eq!(parse_icon_name("bar-chart"), Some(IconName::ChartBar));
    assert_eq!(resolve_icon(Some("unknown-xyz"), IconName::Puzzle), IconName::Puzzle);

    // SearchPanel & match_rank
    let exact = match_rank("Chapter One", "chapter one").unwrap();
    let prefix = match_rank("Chapter One", "chapter").unwrap();
    let contains = match_rank("My Chapter One", "chapter").unwrap();
    assert!(exact < prefix && prefix < contains);

    cx.update(|cx| {
        let mut reveal = Reveal::default();
        assert_eq!(reveal.position(cx), (0.0, false));
        assert!(reveal.set(true, cx));
        assert!(!reveal.set(true, cx));

        let mut panel = SearchPanel::new(cx.focus_handle());
        panel.step(3, false);
        assert_eq!(panel.selected, 1);
        panel.step(3, true);
        assert_eq!(panel.selected, 0);
        panel.step(3, true);
        assert_eq!(panel.selected, 2);
        panel.reset();
        assert_eq!(panel.selected, 0);
    });

    // Field + IconButton + Tooltip
    let clicked = Rc::new(Cell::new(false));
    let clicked_ref = clicked.clone();
    let (_view, app) = cx.add_window_view(|window, cx| {
        let input = cx.new(|cx| TextInput::new(window, cx));
        OverlayGallery {
            input,
            clicked: clicked_ref,
        }
    });
    app.run_until_parked();
    let ib = app.debug_bounds("gallery-icon-btn").unwrap();
    app.simulate_click(ib.center(), Modifiers::default());
    assert!(clicked.get());

    // ImageViewer open & backdrop close callback
    let closed = Rc::new(Cell::new(false));
    let closed_ref = closed.clone();
    let (_viewer, app2) = cx.add_window_view(|window, cx| {
        ImageViewer::new(
            "Sample",
            Rc::new(|_, _| None),
            move |_, _| closed_ref.set(true),
            window,
            cx,
        )
    });
    app2.run_until_parked();
    let preview = app2.debug_bounds("image-preview").unwrap();
    app2.simulate_click(preview.origin + gpui::point(px(20.0), px(20.0)), Modifiers::default());
    assert!(closed.get());
}

#[test]
fn into_px_accepts_ints_floats_and_pixels() {
    assert_eq!(24_i32.into_px(), px(24.0));
    assert_eq!(24_u32.into_px(), px(24.0));
    assert_eq!(24_u16.into_px(), px(24.0));
    assert_eq!(24_usize.into_px(), px(24.0));
    assert_eq!(24.5_f64.into_px(), px(24.5));
    assert_eq!(16.25_f32.into_px(), px(16.25));
    assert_eq!(px(12.0).into_px(), px(12.0));
}

#[gpui::test]
fn paper_shadows_scale_with_extent_and_tonal_palette_contrasts(cx: &mut TestAppContext) {
    cx.update(|cx| {
        init_for_tests(cx);
        let default_shadows = paper_shadows(cx);
        let same = paper_shadows_with(5.5, cx);
        assert_eq!(default_shadows.len(), 2);
        assert_eq!(same, default_shadows);
        assert!(paper_shadows_with(0, cx).is_empty());
        assert!(paper_shadows_with(0.0, cx).is_empty());
        assert!(paper_shadows_with(-4, cx).is_empty());

        let doubled = paper_shadows_with(11, cx);
        assert_eq!(doubled.len(), 2);
        assert_eq!(doubled[0].blur_radius, px(11.0));
        assert_eq!(doubled[0].offset.y, default_shadows[0].offset.y * 2.0);
        assert_eq!(doubled[1].blur_radius, default_shadows[1].blur_radius * 2.0);

        // Dark tonal helpers stay distinguishable from surface/sunken.
        let dark = &cx.theme().colors;
        assert_ne!(dark.control_bg(), dark.surface);
        assert_ne!(dark.control_bg(), dark.control_hover());
        assert_ne!(dark.control_well(), dark.control_well_hover());
        assert!(dark.control_well().a > 0.0);

        // Light tonal helpers and Theme::light() / Motion defaults.
        Theme::set_mode_now(Mode::Light, cx);
        let light = &cx.theme().colors;
        assert_ne!(light.control_bg(), light.surface);
        assert_ne!(light.control_well(), light.control_well_hover());
        assert_eq!(cx.theme().motion, Motion::default());
        assert_eq!(cx.theme().scroll_edge_fade, 21.0);
        assert_eq!(cx.theme().edge_shadow, 5.5);

        // Custom Theme edge shadow override propagates.
        Theme::update(cx, |theme| {
            theme.edge_shadow = 0.0;
        });
        assert!(paper_shadows(cx).is_empty());
    });
}

struct FlexibleSurfacesGallery {
    scroll_v: gpui::ScrollHandle,
    scroll_h: gpui::ScrollHandle,
    value: Rc<Cell<f64>>,
}

impl Render for FlexibleSurfacesGallery {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let value = self.value.clone();
        let bg = cx.theme().colors.bg;
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .size_full()
            .child(
                div().relative().h(px(60.0)).child(
                    ScrollArea::new("sa-custom")
                        .vertical()
                        .edge_fade(28)
                        .edge_fade_color(bg)
                        .edge_fade_insets(2, 4)
                        .h(px(60.0))
                        .child(div().h(px(200.0)).child("Tall")),
                ),
            )
            .child(
                div().relative().h(px(40.0)).child(
                    ScrollArea::new("sa-theme")
                        .shadows()
                        .h(px(40.0))
                        .child(div().h(px(120.0)).child("Themed")),
                ),
            )
            .child(
                div()
                    .relative()
                    .h(px(30.0))
                    .child(scroll_edges(&self.scroll_v, bg).extent(18.5).insets(2, 2))
                    .child(
                        scroll_edges(&self.scroll_h, bg)
                            .horizontal()
                            .extent(24)
                            .opacity(0.6),
                    ),
            )
            .child(Cutout::floating("cut-zero", div().p_2().child("Flat")).shadow_extent(0))
            .child(Cutout::floating("cut-deep", div().p_2().child("Deep")).shadow_extent(12))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(Button::new("tip-btn", "Tip").tooltip("Helpful tip"))
                    .child(Switch::new("sw-sm", true).size(contwr::theme::ControlSize::Sm))
                    .child(Switch::new("sw-lg", false).size(contwr::theme::ControlSize::Lg))
                    .child(Checkbox::new("chk-ind", false).indeterminate(true).label("Mixed")),
            )
            .child(
                div()
                    .w(px(220.0))
                    .debug_selector(|| "flex-slider".into())
                    .child(
                        Slider::new("flex-sl", value.get())
                            .range(0.0, 10.0)
                            .step(1.0)
                            .label("Flex slider")
                            .on_change(move |next, _, _| value.set(next)),
                    ),
            )
    }
}

#[gpui::test]
fn flexible_surfaces_controls_and_slider_edge_clicks(cx: &mut TestAppContext) {
    cx.update(init_for_tests);
    let value = Rc::new(Cell::new(5.0));
    let value_ref = value.clone();
    let handle = cx.open_window(size(px(360.0), px(420.0)), move |_, _| {
        FlexibleSurfacesGallery {
            scroll_v: gpui::ScrollHandle::new(),
            scroll_h: gpui::ScrollHandle::new(),
            value: value_ref,
        }
    });
    let mut app = VisualTestContext::from_window(handle.into(), cx);
    app.run_until_parked();

    let sl = app.debug_bounds("flex-slider").unwrap();
    let mid_y = sl.center().y;
    // Left edge sets value near min.
    app.simulate_click(gpui::point(sl.left() + px(8.0), mid_y), Modifiers::default());
    assert!(value.get() <= 1.0, "expected near min, got {}", value.get());

    // Right edge sets value near max.
    app.simulate_click(gpui::point(sl.right() - px(8.0), mid_y), Modifiers::default());
    assert!(value.get() >= 9.0, "expected near max, got {}", value.get());

    // Clicking the thumb at center still focuses the slider for keyboard navigation.
    app.simulate_click(sl.center(), Modifiers::default());
    cx.simulate_keystrokes(handle.into(), "home");
    assert_eq!(value.get(), 0.0);
    cx.simulate_keystrokes(handle.into(), "end");
    assert_eq!(value.get(), 10.0);
}

struct HoverAndFieldGallery {
    input: Entity<TextInput>,
    parent_focus: FocusHandle,
}

impl Render for HoverAndFieldGallery {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("field-parent")
            .track_focus(&self.parent_focus)
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .child(
                div()
                    .debug_selector(|| "hover-checkbox".into())
                    .child(Checkbox::new("hc", false).label("Check")),
            )
            .child(
                div()
                    .debug_selector(|| "hover-switch".into())
                    .child(Switch::new("hs", false).label("Toggle")),
            )
            .child(
                div()
                    .w(px(220.0))
                    .debug_selector(|| "padded-field".into())
                    .child(Field::new(&self.input).clearable()),
            )
    }
}

#[gpui::test]
fn checkbox_switch_hover_repaints_and_field_padding_focuses_input(cx: &mut TestAppContext) {
    cx.update(init_for_tests);
    let mut input_entity = None;
    let mut parent_focus = None;
    let (view, app) = cx.add_window_view(|window, cx| {
        let input = cx.new(|cx| TextInput::new(window, cx));
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        input_entity = Some(input.clone());
        parent_focus = Some(focus.clone());
        HoverAndFieldGallery {
            input,
            parent_focus: focus,
        }
    });
    let input = input_entity.unwrap();
    let parent_focus = parent_focus.unwrap();
    let renders = Rc::new(Cell::new(0usize));
    let renders_ref = renders.clone();
    let _sub = app.update(|_, cx| {
        cx.observe(&view, move |_, _| {
            renders_ref.set(renders_ref.get() + 1);
        })
    });
    app.run_until_parked();

    let outside = gpui::point(px(2.0), px(2.0));
    for selector in ["hover-checkbox", "hover-switch"] {
        let bounds = app.debug_bounds(selector).unwrap();
        let target = gpui::point(bounds.left() + px(8.0), bounds.center().y);
        app.simulate_mouse_move(outside, None, Modifiers::default());
        renders.set(0);
        app.simulate_mouse_move(target, None, Modifiers::default());
        assert!(
            renders.get() > 0,
            "hovering {selector} should trigger repaint"
        );
        renders.set(0);
        app.simulate_mouse_move(outside, None, Modifiers::default());
        assert!(
            renders.get() > 0,
            "leaving {selector} should trigger repaint"
        );
    }

    let field_bounds = app.debug_bounds("padded-field").unwrap();
    app.update(|window, cx| {
        assert!(!input.read(cx).focus().is_focused(window));
        assert!(parent_focus.is_focused(window));
    });
    app.simulate_click(
        gpui::point(field_bounds.left() + px(3.0), field_bounds.center().y),
        Modifiers::default(),
    );
    app.update(|window, cx| {
        assert!(
            input.read(cx).focus().is_focused(window),
            "clicking Field leading padding should focus TextInput inside track_focus parent"
        );
    });
}
