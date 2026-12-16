use std::{borrow::Cow, path::Path, rc::Rc};

use ely_core::{
    buttons::{Button, ButtonVariant},
    forms::TextInput,
    layout::ScrollArea,
    primitives::{FocusScope, Icon, IconName},
    theme::{ActiveTheme, ControlSize, IconSize, TextSize},
};
use ely_documents::{MarkdownBlock, MarkdownReader, MarkdownRenderer, markdown_tree, mdast};
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, Hsla, IntoElement, KeyDownEvent,
    MouseButton, NavigationDirection, ParentElement, Render, RenderOnce, SharedString, Styled,
    Window, anchored, div, point, prelude::*, px,
};

use super::{
    Form, HoverTarget, Page, Workspace,
    documents::DOCUMENT_STATUS_HEIGHT,
    edge_surface::{
        Cutout, PanelOrigin, content_opacity, ease, exit_fraction, page_radius, paper_shadows,
        progress, side_panel,
    },
    references,
    tooltip::IconButton,
};
use crate::{
    actions::Action,
    config::corner_radius,
    vault::{Kind, Vault, body_without_title, file_title, wiki_body, wiki_title},
};

pub(super) const TOOLBAR_HEIGHT: f32 = 54.;
pub(super) const PANE_HEADER_HEIGHT: f32 = 44.;
pub(super) const PAGE_INSET: f32 = 12.;
const DIVIDER_WIDTH: f32 = 12.;
const MIN_PANE_WIDTH: f32 = 432.;
const SPLIT_GUTTERS: f32 = 2. * PAGE_INSET + DIVIDER_WIDTH;

pub(super) fn split_fits(window: &Window) -> bool {
    window.viewport_size().width >= px(2. * MIN_PANE_WIDTH + SPLIT_GUTTERS)
}

// The toolbar overlays the top inset as well as the first part of the page.
pub(super) const WRITING_TOOLS_HEIGHT: f32 = TOOLBAR_HEIGHT + PANE_HEADER_HEIGHT - PAGE_INSET;

pub(super) fn toolbar_panel(cx: &App) -> Div {
    column().relative().px(page_radius(cx)).pb_2()
}

pub(super) fn toolbar_panel_overlay() -> Div {
    div().absolute().inset_0().occlude()
}

pub(super) fn kind_icon(kind: Kind) -> IconName {
    match kind {
        Kind::Text => IconName::FileText,
        Kind::Manuscript => IconName::BookOpen,
        Kind::Outline => IconName::List,
        Kind::Wiki => IconName::Globe,
    }
}

pub(super) fn icon(name: IconName, color: Hsla) -> Icon {
    Icon::new(name).size(IconSize::Sm).color(color)
}

pub(super) fn column() -> Div {
    div().flex().flex_col()
}

fn paper(cx: &App) -> Div {
    div()
        .absolute()
        .inset_0()
        .rounded(page_radius(cx))
        .bg(cx.theme().colors.sunken)
        .shadow(paper_shadows(cx).into())
}

fn pane_surface(background: Div, content: impl IntoElement, dim: f32, cx: &App) -> Div {
    column()
        .relative()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .child(background)
        .child(content)
        .when(dim > 0., |page| {
            page.child(
                div().absolute().inset_0().rounded(page_radius(cx)).bg(cx
                    .theme()
                    .colors
                    .sunken
                    .opacity(0.65 * dim)),
            )
        })
}

pub(super) fn row() -> Div {
    div().flex().items_center()
}

#[derive(IntoElement)]
pub(super) struct Field {
    state: Entity<TextInput>,
    size: ControlSize,
    clearable: bool,
}

impl Field {
    pub(super) fn new(state: &Entity<TextInput>) -> Self {
        Self {
            state: state.clone(),
            size: ControlSize::Md,
            clearable: false,
        }
    }

    pub(super) fn large(mut self) -> Self {
        self.size = ControlSize::Lg;
        self
    }

    pub(super) fn compact(mut self) -> Self {
        self.size = ControlSize::Sm;
        self
    }

    pub(super) fn clearable(mut self) -> Self {
        self.clearable = true;
        self
    }
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let input = self.state.read(cx);
        let focus = input.focus().clone();
        let theme = cx.theme();
        let colors = &theme.colors;
        let disabled = input.is_disabled();
        let background = if disabled {
            colors.sunken
        } else if focus.is_focused(window) {
            colors.surface.blend(colors.focus.opacity(0.12))
        } else {
            colors.surface
        };
        let text_size = if self.size == ControlSize::Sm {
            TextSize::Sm
        } else {
            TextSize::Base
        };
        let clear = self.state.clone();
        let can_clear = self.clearable && !input.is_empty() && !disabled;
        row()
            .gap_2()
            .px(theme.control_padding(self.size))
            .rounded(corner_radius(cx))
            .bg(background)
            .text_size(theme.text_size(text_size))
            .text_color(if disabled {
                colors.fg_disabled
            } else {
                colors.fg
            })
            .map(|field| {
                if input.is_multi_line() {
                    field.items_start().py_1p5()
                } else {
                    field.h(theme.control_height(self.size))
                }
            })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus, cx)
            })
            .child(div().min_w_0().flex_1().child(self.state))
            .when(can_clear, |field| {
                field.child(
                    IconButton::new(("input-clear", clear.entity_id()), IconName::CircleX)
                        .size(ControlSize::Sm)
                        .tooltip(ely_core::i18n::text(cx, "input.clear", &[]))
                        .on_click(move |_, window, cx| {
                            clear.update(cx, |input, cx| input.set_text("", cx));
                            window.focus(&clear.read(cx).focus().clone(), cx);
                        }),
                )
            })
    }
}

pub(super) fn small_label(label: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(color)
        .child(label.into())
}

pub(super) fn preview_card(cx: &App) -> Div {
    let theme = cx.theme();
    column()
        .w(px(255.))
        .p_3()
        .gap_1()
        .font_family(theme.font_family.clone())
        .text_size(px(13.))
        .text_color(theme.colors.fg)
}

pub(super) fn wiki_preview_paragraph(markdown: &str) -> Option<MarkdownBlock> {
    let (markdown, _) = super::markdown_syntax::Syntax::read(markdown).finish();
    let tree = markdown_tree(&markdown);
    let reader = MarkdownReader::joined(&markdown, &tree);
    tree.children()?.iter().find_map(|node| {
        let mdast::Node::Paragraph(paragraph) = node else {
            return None;
        };
        let inline = reader.inline(&paragraph.children);
        (!inline.text.trim().is_empty()).then_some(MarkdownBlock::Paragraph(inline))
    })
}

pub(super) fn preview_excerpt(
    id: impl Into<gpui::ElementId>,
    excerpt: MarkdownBlock,
    cx: &App,
) -> MarkdownRenderer {
    references::render_blocks(
        id,
        vec![excerpt],
        references::ReferenceHandlers {
            follow: Rc::new(|_, _, _| {}),
            hover: Rc::new(|_, _, _| {}),
            point: None,
            visual: None,
            toggle_task: None,
            image: None,
        },
        references::MarkdownLayout {
            size: TextSize::Sm,
            base: None,
            image_radius: corner_radius(cx).into(),
        },
        Vec::new(),
        cx,
    )
}

pub(super) fn display_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

pub(super) fn button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    glyph: IconName,
    cx: &Context<Workspace>,
    on_click: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) -> Button {
    Button::new(id, label)
        .variant(ButtonVariant::Ghost)
        .size(ControlSize::Sm)
        .icon(glyph)
        .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| on_click(view, window, cx)))
}

pub(super) fn icon_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    glyph: IconName,
    cx: &Context<Workspace>,
    on_click: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) -> IconButton {
    IconButton::new(id, glyph)
        .size(ControlSize::Sm)
        .tooltip(label)
        .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| on_click(view, window, cx)))
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.mobile.is_some() {
            return self.mobile_view(window, cx);
        }
        let now = cx.background_executor().now();
        if self
            .closing_form
            .is_some_and(|exit| cx.reduce_motion() || exit_fraction(exit.started, now) >= 1.)
        {
            self.closing_form = None;
            self.creation_fields = Default::default();
        }
        if !cx.reduce_motion()
            && self.toolbar_popup().is_some()
            && (self.closing_form.is_some() || progress(self.form_opened_at, now) < 1.)
        {
            window.request_animation_frame();
        }
        self.update_split_layout(window, cx);
        for slot in self.visible_slots() {
            self.sync_index_editor(slot, cx);
            self.sync_manuscript_editors(slot, window, cx);
        }
        let colors = cx.theme().colors.clone();
        let width = f32::from(window.viewport_size().width);
        self.prepare_writing_tools(window, cx);
        let writing = self.tools.writing;
        let compact = self.compact_sidebar(width);
        if !compact {
            self.sidebar.drawer = false;
            self.sidebar.reveal = Default::default();
        }
        let drawer = self.sidebar.reveal.animate(self.sidebar.drawer, window, cx);
        for pane in &mut self.panes {
            pane.links_reveal.animate(
                pane.panel == Some(super::documents::SidePanel::Connections),
                window,
                cx,
            );
        }
        let visible = self.sidebar.visible(compact);
        let docked_width = if visible && !compact {
            self.appearance.layout.sidebar_width
        } else {
            0.
        };
        let split = self.show_split();
        let first = self.visible_slots().start;
        let split_width = (width - docked_width - SPLIT_GUTTERS).max(1.);
        let minimum = MIN_PANE_WIDTH.min(split_width / 2.);
        let left_width = (split_width * self.split_fraction).clamp(minimum, split_width - minimum);
        let divider_center = px(docked_width + left_width + PAGE_INSET + DIVIDER_WIDTH / 2.);
        let first_width = if split {
            left_width
        } else {
            width - docked_width - 2. * PAGE_INSET
        };
        let settings_open = matches!(self.form, Some((_, Form::Settings)));
        column()
            .key_context("Twome")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::dispatch_shortcut))
            .when(settings_open, |root| {
                root.on_key_down(cx.listener(Self::workspace_key))
            })
            .when(!settings_open, |root| {
                root.capture_key_down(cx.listener(Self::workspace_key))
            })
            .size_full()
            .relative()
            .bg(colors.bg)
            .font_family(self.interface_font.clone())
            .text_size(px(14.))
            .text_color(colors.fg)
            .when(!writing, |root| {
                root.child(self.toolbar(width, visible, cx))
            })
            .child(if let Some(vault) = &self.vault {
                let home = self
                    .visible_panes()
                    .iter()
                    .any(|pane| pane.page == Page::Home && pane.picker.is_none());
                let catalog = if visible || drawer > 0. || home {
                    self.catalog(vault, home)
                } else {
                    Default::default()
                };
                row()
                    .relative()
                    .items_stretch()
                    .px(px(PAGE_INSET))
                    .pb(px(PAGE_INSET))
                    .when(writing, |body| body.pt(px(PAGE_INSET)))
                    .flex_1()
                    .min_h_0()
                    .when(visible && !compact, |body| {
                        body.child(self.project_sidebar(vault, &catalog, false, cx))
                    })
                    .child(self.pane(first, vault, &catalog, first_width, cx))
                    .when(split, |body| {
                        body.on_mouse_move(cx.listener(
                            move |view, event: &gpui::MouseMoveEvent, _, cx| {
                                if event.pressed_button == Some(MouseButton::Left) {
                                    if let Some((origin, start)) = view.split_resize {
                                        let width = (start + f32::from(event.position.x - origin))
                                            .clamp(minimum, split_width - minimum);
                                        view.split_fraction = width / split_width;
                                        cx.notify();
                                    }
                                } else {
                                    view.split_resize = None;
                                }
                            },
                        ))
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|view, _, _, _| view.split_resize = None),
                        )
                        .on_mouse_up_out(
                            MouseButton::Left,
                            cx.listener(|view, _, _, _| view.split_resize = None),
                        )
                        .child(
                            div()
                                .id("split-divider")
                                .debug_selector(|| "split-divider".into())
                                .w(px(DIVIDER_WIDTH))
                                .flex_shrink_0()
                                .cursor(gpui::CursorStyle::ResizeLeftRight)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(
                                        move |view, event: &gpui::MouseDownEvent, _, cx| {
                                            view.split_resize =
                                                Some((event.position.x, left_width));
                                            cx.stop_propagation();
                                        },
                                    ),
                                ),
                        )
                        .child(self.pane(
                            1,
                            vault,
                            &catalog,
                            split_width - left_width,
                            cx,
                        ))
                    })
                    .when(compact && (visible || drawer > 0.), |body| {
                        body.when(visible, |body| {
                            body.child(div().absolute().inset_0().occlude().on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|view, _, _, cx| {
                                    view.sidebar.drawer = false;
                                    cx.notify();
                                }),
                            ))
                        })
                        .child(
                            column()
                                .absolute()
                                .left(px(PAGE_INSET))
                                .when(split, |panel| panel.max_w(px(left_width - PAGE_INSET)))
                                .top(px(if writing {
                                    PAGE_INSET + WRITING_TOOLS_HEIGHT
                                } else {
                                    PANE_HEADER_HEIGHT
                                }))
                                .bottom(px(PAGE_INSET + DOCUMENT_STATUS_HEIGHT))
                                .child(Cutout::tracked(
                                    PanelOrigin::Left,
                                    drawer,
                                    !visible,
                                    side_panel(cx)
                                        .opacity(content_opacity(drawer))
                                        .debug_selector(|| "project-drawer".into())
                                        .child(self.project_sidebar(vault, &catalog, true, cx)),
                                )),
                        )
                    })
                    .into_any_element()
            } else {
                pane_surface(paper(cx), self.library(cx), self.toolbar_amount(cx), cx)
                    .mx_3()
                    .mb_3()
                    .into_any_element()
            })
            .when(writing, |root| {
                let vault = self.vault.as_ref().unwrap();
                // Overlay both rows so revealing navigation cannot move the text or the caret.
                root.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(16.))
                        .debug_selector(|| "writing-tools-edge".into())
                        .on_mouse_move(cx.listener(|view, event: &gpui::MouseMoveEvent, _, cx| {
                            if event.pressed_button.is_none() && !cx.has_active_drag() {
                                view.set_tools_visible(true, cx);
                            }
                        })),
                )
                .when(self.tools.visible(), |root| {
                    let amount = self.tools.amount;
                    // The lower row loses space first. Fade its labels as the clip
                    // passes through that row, before it reaches the main controls.
                    let remaining = 1. - amount;
                    let header_height = PANE_HEADER_HEIGHT - WRITING_TOOLS_HEIGHT * remaining;
                    let header_opacity = content_opacity(header_height / PANE_HEADER_HEIGHT);
                    let header = |slot, pane_width| {
                        // Move the curved edge up to the resting page inset as the bar
                        // retracts. The sheet continues below the clip in both panes.
                        div()
                            .relative()
                            .child(
                                paper(cx)
                                    .top(-px(TOOLBAR_HEIGHT - PAGE_INSET) * remaining)
                                    .bottom(-page_radius(cx) * 2.),
                            )
                            .child(
                                self.pane_header(slot, vault, pane_width, cx)
                                    .opacity(header_opacity),
                            )
                    };
                    let bar = column()
                        .id("writing-tools")
                        .debug_selector(|| "writing-tools".into())
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .occlude()
                        .bg(colors.bg)
                        .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
                            if *hovered {
                                view.set_tools_visible(true, cx);
                            } else {
                                view.delay_hiding_tools(std::time::Duration::from_millis(110), cx);
                            }
                        }))
                        .child(
                            self.toolbar(width, visible, cx)
                                .opacity(content_opacity(amount)),
                        )
                        .child(
                            row()
                                .px(px(PAGE_INSET))
                                .gap_3()
                                .child(header(first, first_width).w(px(first_width)))
                                .when(split, |headers| {
                                    headers.child(
                                        header(1, split_width - left_width).flex_1().min_w_0(),
                                    )
                                }),
                        );
                    // Keep both rows responsive if the pointer returns mid-retraction.
                    root.child(Cutout::tracked(
                        PanelOrigin::Toolbar {
                            inset: px(PAGE_INSET),
                        },
                        amount,
                        false,
                        bar,
                    ))
                })
            })
            .children(
                self.status
                    .as_ref()
                    .or(self.form_error.as_ref().filter(|_| {
                        self.form.is_some_and(|(_, form)| {
                            form == Form::RenameDocument || form.wiki_inline()
                        })
                    }))
                    .or(self.theme_error.as_ref())
                    .or(self.binding_error.as_ref())
                    .into_iter()
                    .chain(self.template_error.as_ref())
                    .map(|error| {
                        div()
                            .px_5()
                            .py_2()
                            .text_color(colors.danger)
                            .text_size(px(12.))
                            .child(error.clone())
                    }),
            )
            .children(self.hover_preview(window, cx))
            .children(self.link_completion_view(window, cx))
            .children(self.toolbar_popup().map(|(slot, form)| {
                if form == Form::PlaceDocument {
                    self.pane_chooser(divider_center, cx)
                } else {
                    self.form_view(slot, form, window, cx)
                }
            }))
            .children(self.settings_picker_view(window, cx))
            .children(self.creation_picker_view(window, cx))
            .children(self.image_preview.clone())
            .children(self.context_menu_view(window, cx))
    }
}

impl Workspace {
    pub(super) fn toolbar_popup(&self) -> Option<(usize, Form)> {
        self.form
            .or_else(|| self.closing_form.map(|exit| (exit.slot, exit.form)))
            .filter(|&(slot, form)| form.is_popup() && !self.is_chapter_form(slot, form))
    }

    fn toolbar_amount(&self, cx: &App) -> f32 {
        if self.toolbar_popup().is_none() {
            return 0.;
        }
        let now = cx.background_executor().now();
        if cx.reduce_motion() {
            1.
        } else if let Some(exit) = self.closing_form {
            exit.from * (1. - exit_fraction(exit.started, now))
        } else {
            ease(progress(self.form_opened_at, now))
        }
    }

    pub(super) fn grow_from_toolbar(&self, panel: impl IntoElement + Styled, cx: &App) -> Div {
        let amount = self.toolbar_amount(cx);
        column().w_full().items_center().child(Cutout::tracked(
            PanelOrigin::Top,
            amount,
            self.form.is_none(),
            panel.opacity(content_opacity(amount)),
        ))
    }

    fn workspace_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        if key == "escape" && !modifiers.modified() && self.dismiss_context_menu(window, cx) {
            // Return focus to the editor that opened the menu.
        } else if key == "escape" && !modifiers.modified() && self.creation_fields.picker.is_some()
        {
            self.close_creation_picker(window, cx);
        } else if key == "escape" && !modifiers.modified() && self.settings_picker.is_some() {
            self.close_settings_picker(window, cx);
        } else if key == "escape" && !modifiers.modified() && self.cancel_shortcut_edit(window, cx)
        {
            // Stay in the shortcuts list.
        } else if key == "escape" && !modifiers.modified() && self.form.is_some() {
            self.dismiss_popup(window, cx);
        } else if key == "escape" && !modifiers.modified() && self.sidebar.drawer {
            self.sidebar.drawer = false;
            cx.notify();
        } else if key == "escape" && !modifiers.modified() && self.dismiss_chapter_hover(window, cx)
        {
            // A hover may belong to the inactive split pane.
        } else if key == "escape"
            && !modifiers.modified()
            && self.panes[self.active].panel.take().is_some()
        {
            cx.notify();
        } else if key == "escape" && !modifiers.modified() && self.tools.writing && !event.is_held {
            self.toggle_writing_tools(cx);
        } else {
            return;
        }
        cx.stop_propagation();
    }

    fn toolbar(&self, width: f32, visible: bool, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let compact = width < 870.;
        let tools = row()
            .gap_1()
            .justify_end()
            .when(self.vault.is_some(), |bar| {
                bar.when(self.can_split, |bar| {
                    bar.child(
                        button(
                            "split",
                            if self.split { "Single pane" } else { "Split" },
                            IconName::Columns2,
                            cx,
                            |view, window, cx| view.toggle_split(window, cx),
                        )
                        .size(ControlSize::Md)
                        .variant(if self.split {
                            ButtonVariant::Subtle
                        } else {
                            ButtonVariant::Ghost
                        }),
                    )
                })
                .when(self.split && !self.can_split, |bar| {
                    bar.child(
                        div().debug_selector(|| "switch-pane".into()).child(
                            icon_button(
                                "switch-pane",
                                "Switch to the other pane",
                                IconName::Repeat,
                                cx,
                                |view, window, cx| {
                                    if view.flush_inline(cx) {
                                        view.focus_pane(1 - view.active, window, cx);
                                    }
                                },
                            )
                            .size(ControlSize::Lg),
                        ),
                    )
                })
                .when(self.show_split(), |bar| {
                    bar.child(
                        icon_button(
                            "swap-panes",
                            self.keybinds.hint(&Action::Swap, "Swap panes"),
                            IconName::Repeat,
                            cx,
                            |view, window, cx| view.swap_panes(window, cx),
                        )
                        .size(ControlSize::Lg),
                    )
                })
                .child(
                    icon_button(
                        "refresh",
                        self.keybinds
                            .hint(&Action::Refresh, "Refresh vault from disk"),
                        IconName::RotateCw,
                        cx,
                        |view, window, cx| view.refresh(window, cx),
                    )
                    .size(ControlSize::Lg),
                )
            })
            .child(
                icon_button(
                    "settings",
                    self.keybinds.hint(&Action::Settings, "Settings"),
                    IconName::Settings,
                    cx,
                    |view, window, cx| view.show_form(view.active, Form::Settings, window, cx),
                )
                .size(ControlSize::Lg),
            );
        row()
            .h(px(TOOLBAR_HEIGHT))
            .px_4()
            .gap_3()
            .flex_shrink_0()
            .child(
                row()
                    .gap_1()
                    .min_w_0()
                    .flex_1()
                    .when(self.vault.is_none(), |bar| {
                        bar.gap_2()
                            .child(icon(IconName::BookOpen, colors.accent).size(IconSize::Lg))
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .font_family(cx.theme().font_family.clone())
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("Twome"),
                            )
                    })
                    .when_some(self.vault.as_ref(), |bar, vault| {
                        bar.child(
                            div().debug_selector(|| "toggle-sidebar".into()).child(
                                icon_button(
                                    "toggle-sidebar",
                                    self.keybinds.hint(
                                        &Action::Sidebar,
                                        if visible {
                                            "Hide sidebar"
                                        } else {
                                            "Show sidebar"
                                        },
                                    ),
                                    IconName::PanelLeft,
                                    cx,
                                    |view, window, cx| view.toggle_sidebar(window, cx),
                                )
                                .size(ControlSize::Lg),
                            ),
                        )
                        .child(
                            button(
                                "library",
                                "Library",
                                IconName::Library,
                                cx,
                                |view, window, cx| view.close_vault(window, cx),
                            )
                            .size(ControlSize::Md),
                        )
                        .child(icon(IconName::ChevronRight, colors.fg_muted))
                        .child(
                            div()
                                .id("vault-home")
                                .role(gpui::Role::Button)
                                .tab_index(0)
                                .min_w_0()
                                .truncate()
                                .cursor_pointer()
                                .px_1()
                                .py_1()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .hover(|style| style.text_color(colors.accent))
                                .focus_visible(|style| style.text_color(colors.accent))
                                .child(display_name(&vault.root))
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.vault_home_only(window, cx)
                                })),
                        )
                    }),
            )
            .child(
                row()
                    .id("command-panel-toggle")
                    .debug_selector(|| "command-panel-toggle".into())
                    .role(gpui::Role::Button)
                    .tab_index(0)
                    .aria_label(
                        self.keybinds
                            .hint(&Action::Palette, "Search files and commands"),
                    )
                    .cursor_pointer()
                    .rounded(corner_radius(cx))
                    .gap_2()
                    .px_2()
                    .h(px(32.))
                    .text_size(px(13.))
                    .text_color(colors.fg_muted)
                    .when(!compact, |search| {
                        search.w(px((width * 0.31).min(410.))).bg(colors.surface)
                    })
                    .hover(|style| style.bg(colors.hover).text_color(colors.fg))
                    .focus_visible(|style| style.bg(colors.active))
                    .child(icon(IconName::Search, colors.fg_muted).size(IconSize::Md))
                    .when(!compact, |search| {
                        search
                            .child(div().flex_1().min_w_0().truncate().child(
                                if self.vault.is_none() {
                                    "Search commands"
                                } else if width < 1040. {
                                    "Search"
                                } else {
                                    "Search files and commands"
                                },
                            ))
                            .when_some(
                                self.keybinds.for_action(&Action::Palette).next(),
                                |search, key| {
                                    search.child(
                                        div()
                                            .text_size(px(11.))
                                            .px_1()
                                            .rounded(px(4.))
                                            .bg(colors.bg)
                                            .child(key.to_owned()),
                                    )
                                },
                            )
                    })
                    .on_click(
                        cx.listener(|view, _, window, cx| view.toggle_command_panel(window, cx)),
                    ),
            )
            .child(if compact {
                tools
            } else {
                tools.flex_1().min_w_0()
            })
    }

    fn pane(
        &self,
        slot: usize,
        vault: &Vault,
        catalog: &super::home::Catalog,
        pane_width: f32,
        cx: &Context<Self>,
    ) -> AnyElement {
        let pane = &self.panes[slot];
        let wiki = self.wiki_context(slot);
        let content = match &pane.page {
            Page::Home => column()
                .min_h_0()
                .flex_1()
                .child(self.pane_header(slot, vault, pane_width, cx))
                .child(if let Some(picker) = &pane.picker {
                    self.split_picker(slot, picker, vault, cx)
                        .into_any_element()
                } else {
                    self.vault_home(slot, vault, catalog, pane_width, cx)
                })
                .into_any_element(),
            Page::Wiki(folder) => self.wiki(slot, folder, None, vault, pane_width, cx),
            Page::Document(path) => {
                if let Some((folder, _)) = &wiki {
                    self.wiki(slot, folder, Some(path), vault, pane_width, cx)
                } else {
                    column()
                        .min_h_0()
                        .flex_1()
                        .when(!self.tools.writing, |column| {
                            column.child(self.pane_header(slot, vault, pane_width, cx))
                        })
                        .child(self.document(slot, path, vault, pane_width, cx))
                        .into_any_element()
                }
            }
        };
        let mut dim = self.toolbar_amount(cx);
        if slot == self.visible_slots().start && !self.tools.writing {
            dim = dim.max(self.sidebar.reveal.position(cx).0);
        }
        // Align both copies of the rounded edge when the toolbar clip cuts
        // through a corner. Only the background moves, never the document.
        let background = paper(cx).when(self.tools.writing, |sheet| {
            sheet.top(px(TOOLBAR_HEIGHT - PAGE_INSET) * self.tools.amount)
        });
        // The wiki rail sits outside the paper. Keep its resize handle on the
        // actual sheet edge, including when a split puts it on the right.
        let background = background.when(wiki.is_some() && dim == 0., |sheet| {
            let width = self.wiki_rail_width(slot, pane_width);
            if width == 0. {
                sheet
            } else if self.show_split() && slot == 1 {
                sheet.right(px(width)).mr(-corner_radius(cx))
            } else {
                sheet.left(px(width)).ml(-corner_radius(cx))
            }
        });
        pane_surface(background, content, dim, cx)
            .id(("pane", slot))
            .debug_selector(move || format!("pane-frame-{slot}"))
            .when(self.show_split() && slot == 0, |pane| {
                pane.flex_none().w(px(pane_width))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, _, _, cx| {
                    if view.active != slot {
                        view.active = slot;
                        cx.notify();
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(move |view, _, window, cx| {
                    if view.form.is_none() {
                        cx.stop_propagation();
                        view.travel(slot, false, window, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(move |view, _, window, cx| {
                    if view.form.is_none() {
                        cx.stop_propagation();
                        view.travel(slot, true, window, cx);
                    }
                }),
            )
            .into_any_element()
    }

    pub(super) fn pane_header(
        &self,
        slot: usize,
        vault: &Vault,
        pane_width: f32,
        cx: &Context<Self>,
    ) -> Div {
        let pane = &self.panes[slot];
        let header = row()
            .h(px(PANE_HEADER_HEIGHT))
            .px_2()
            .gap_2()
            .flex_shrink_0();
        if self.tools.writing && self.toolbar_popup().is_some() {
            return header;
        }
        header
            .child(
                row().flex_shrink_0().children(
                    [
                        (false, IconName::ArrowLeft, "Back", &pane.history),
                        (true, IconName::ArrowRight, "Forward", &pane.forward),
                    ]
                    .into_iter()
                    .map(|(forward, icon, label, pages)| {
                        icon_button(
                            ("history", slot * 2 + usize::from(forward)),
                            label,
                            icon,
                            cx,
                            move |view, window, cx| view.travel(slot, forward, window, cx),
                        )
                        .size(if pane_width < 450. {
                            ControlSize::Sm
                        } else {
                            ControlSize::Lg
                        })
                        .disabled(pages.is_empty())
                    }),
                ),
            )
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .when(self.show_split() && self.active == slot, |title| {
                        title.text_color(cx.theme().colors.accent)
                    })
                    .child(self.pane_title(slot, vault, cx)),
            )
            .child(
                row()
                    .gap_1()
                    .flex_shrink_0()
                    .justify_end()
                    .when(pane.document().is_some(), |bar| {
                        bar.children(self.document_controls(slot, vault, pane_width, cx))
                    })
                    .when(self.show_split(), |bar| {
                        bar.child(
                            IconButton::new(("close-pane", slot), IconName::X)
                                .size(ControlSize::Sm)
                                .tooltip("Close pane")
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.close_pane(slot, window, cx)
                                })),
                        )
                    }),
            )
    }

    fn pane_title(&self, slot: usize, vault: &Vault, cx: &Context<Self>) -> Div {
        if let Some(path) = self.panes[slot].document() {
            return div()
                .min_w_0()
                .max_w_full()
                .child(self.editable_document_title(
                    slot,
                    path,
                    &vault.entries[path].title,
                    true,
                    cx,
                ));
        }
        let label = match &self.panes[slot].page {
            Page::Home if self.panes[slot].picker.is_some() => "Open beside".to_owned(),
            Page::Home => "Overview".to_owned(),
            Page::Wiki(folder) => display_name(folder),
            Page::Document(path) => vault.entries[path].title.clone(),
        };
        div()
            .min_w_0()
            .max_w_full()
            .truncate()
            .text_center()
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child(label)
    }

    pub(super) fn document_row(
        &self,
        slot: usize,
        path: &Path,
        group: &str,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let entry = &self.vault.as_ref().unwrap().entries[path];
        let path = path.to_owned();
        let context_path = path.clone();
        let overview = group == "wiki-overview-entry";
        let parent = (!overview)
            .then(|| path.parent())
            .flatten()
            .filter(|folder| !folder.as_os_str().is_empty())
            .map(|folder| folder.to_string_lossy().into_owned());
        let excerpt = overview
            .then(|| {
                let body = wiki_body(&entry.text);
                let title = wiki_title(&body).unwrap_or_else(|| file_title(&path));
                let body = body_without_title(&body, &[&entry.title, &title]);
                let markdown = self.vault.as_ref().unwrap().reading_markdown(&path, body);
                wiki_preview_paragraph(&markdown)
            })
            .flatten();
        self.pick_row(
            format!("{group}/{}", crate::vault::portable_path(&path)),
            entry.title.clone(),
            kind_icon(entry.kind),
            parent,
            cx,
        )
        .when(overview, |row| {
            row.flex_wrap().children(excerpt.map(|excerpt| {
                div()
                    .debug_selector(|| "wiki-entry-excerpt".into())
                    .w_full()
                    .pl_6()
                    .text_color(cx.theme().colors.fg_muted)
                    .child(preview_excerpt("entry-excerpt", excerpt, cx))
            }))
        })
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |view, event, window, cx| {
                if view.mobile.is_some() {
                    return;
                }
                let actions = view.document_context_actions(slot, &context_path);
                view.show_context_actions(event, window, actions, cx);
            }),
        )
        .on_click(cx.listener(move |view, _, window, cx| {
            view.open_link(
                slot,
                path.clone(),
                window.modifiers().secondary(cx),
                window,
                cx,
            )
        }))
    }

    pub(super) fn pick_row(
        &self,
        id: String,
        title: String,
        glyph: IconName,
        secondary: Option<String>,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let colors = &cx.theme().colors;
        row()
            .id(SharedString::from(id))
            .px_3()
            .py_2()
            .min_h(px(34.))
            .gap_2()
            .cursor_pointer()
            .hover(|style| style.bg(colors.hover))
            .child(icon(glyph, colors.accent))
            .child(div().min_w_0().truncate().child(title))
            .child(div().flex_1().min_w_0())
            .children(secondary.map(|secondary| {
                div()
                    .min_w_0()
                    .max_w(px(176.))
                    .truncate()
                    .text_size(px(11.))
                    .text_color(colors.fg_muted)
                    .child(secondary)
            }))
    }

    fn hover_preview(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        if self.form.is_some() {
            return None;
        }
        let (slot, hover) = self.visible_slots().find_map(|slot| {
            self.panes[slot]
                .link_hover
                .as_ref()
                .map(|hover| (slot, hover))
        })?;
        let vault = self.vault.as_ref()?;
        let target = hover.target.clone();
        let location = hover.location;
        let colors = &cx.theme().colors;
        let (title, excerpt) = match &target {
            HoverTarget::Document(path) => {
                let entry = vault.entries.get(path)?;
                let body = if entry.kind == Kind::Wiki {
                    Cow::Owned(wiki_body(&entry.text))
                } else {
                    Cow::Borrowed(entry.text.as_str())
                };
                let title = wiki_title(&body).unwrap_or_else(|| file_title(path));
                let body = body_without_title(&body, &[&entry.title, &title]);
                let excerpt = wiki_preview_paragraph(&vault.reading_markdown(path, body));
                (entry.title.clone(), excerpt)
            }
            HoverTarget::External(url) => (url.clone(), None),
        };
        let viewport = window.viewport_size();
        let card = preview_card(cx)
            .id(("wiki-preview", slot))
            .debug_selector(|| "wiki-preview-card".into())
            .max_w((viewport.width - px(12.)).max(px(1.)))
            .cursor_pointer()
            .occlude()
            .on_hover(cx.listener(move |view, inside: &bool, _, cx| {
                if let Some(hover) = &mut view.panes[slot].link_hover {
                    hover.on_card = *inside;
                }
                if *inside {
                    view.panes[slot].hover_close = None;
                } else {
                    view.delay_hover_close(slot, cx);
                }
            }))
            .on_click(cx.listener(move |view, _, window, cx| {
                view.clear_hover(slot);
                match &target {
                    HoverTarget::Document(path) => view.open_link(
                        slot,
                        path.clone(),
                        window.modifiers().secondary(cx),
                        window,
                        cx,
                    ),
                    HoverTarget::External(url) => cx.open_url(url),
                }
                cx.notify();
            }))
            .child(
                row()
                    .justify_between()
                    .child(small_label(title, colors.accent).min_w_0().truncate())
                    .child(icon(IconName::ArrowUpRight, colors.fg_muted)),
            )
            .when_some(excerpt, |card, excerpt| {
                card.child(
                    div()
                        .id("wiki-preview-body")
                        .debug_selector(|| "wiki-preview-excerpt".into())
                        .max_h((viewport.height - px(64.)).max(px(1.)))
                        .overflow_y_scroll()
                        .child(preview_excerpt(
                            ("wiki-preview-markdown", slot),
                            excerpt,
                            cx,
                        )),
                )
            });
        Some(
            anchored()
                .position(location + point(px(4.), px(5.)))
                .child(Cutout::floating("link-preview-cutout", card))
                .into_any_element(),
        )
    }

    fn dismiss_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let form = self.form;
        match form {
            Some((_, Form::CategoryDescription)) => {
                if self.flush_inline(cx) {
                    self.close_form(window, cx);
                }
            }
            Some((slot, Form::New(_))) if self.creation_fields.from_files => {
                self.show_form(slot, Form::Files, window, cx);
            }
            Some((slot, Form::NewFolder | Form::MoveFiles)) => {
                self.cancel_file_form(slot, window, cx)
            }
            Some((
                slot,
                Form::DeleteVaultItem {
                    from_files: true, ..
                },
            )) => self.show_form(slot, Form::Files, window, cx),
            Some((slot, form))
                if self.is_chapter_form(slot, form)
                    && form != Form::Contents
                    && self.panes[slot].manuscript_panel.return_to_list =>
            {
                self.back_to_chapters(slot, window, cx)
            }
            _ => self.close_form(window, cx),
        }
    }

    fn pane_chooser(&self, divider_center: gpui::Pixels, cx: &Context<Self>) -> AnyElement {
        let width = px(104.);
        div()
            .absolute()
            .inset_0()
            .when(self.form.is_some(), |layer| {
                layer.child(toolbar_panel_overlay())
            })
            .child(
                div()
                    .absolute()
                    .top(px(TOOLBAR_HEIGHT))
                    .left(divider_center - width / 2.)
                    .w(width)
                    .child(
                        self.grow_from_toolbar(
                            toolbar_panel(cx)
                                .id("pane-chooser")
                                .role(gpui::Role::Dialog)
                                .aria_label("Open in pane")
                                .debug_selector(|| "pane-chooser".into())
                                .child(
                                    row().justify_center().gap_2().py_2().children(
                                        [
                                            ("Open in left pane", IconName::PanelLeft),
                                            ("Open in right pane", IconName::PanelRight),
                                        ]
                                        .into_iter()
                                        .enumerate()
                                        .map(
                                            |(target, (label, glyph))| {
                                                icon_button(
                                                    ("place-document", target),
                                                    label,
                                                    glyph,
                                                    cx,
                                                    move |view, window, cx| {
                                                        view.place_document(target, window, cx)
                                                    },
                                                )
                                            },
                                        ),
                                    ),
                                ),
                            cx,
                        ),
                    ),
            )
            .into_any_element()
    }

    fn form_view(
        &self,
        slot: usize,
        form: Form,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        if form == Form::Commands {
            return self.command_panel_view(slot, window, cx).into_any_element();
        }
        let colors = &cx.theme().colors;
        let creation = form.creation();
        let title = match form {
            Form::Folder => "Open a vault".to_owned(),
            Form::NewVault => "Create a vault".to_owned(),
            Form::DailyGoal => "Daily word goal".to_owned(),
            Form::Files => "Files".to_owned(),
            Form::NewFolder => "New folder".to_owned(),
            Form::MoveFiles => "Move to folder".to_owned(),
            Form::DuplicateManuscript => "Duplicate manuscript with chapters".to_owned(),
            Form::RelinkChapter(_) => "Replace missing chapter link".to_owned(),
            Form::AssignOutlineRow(_) => "Assign outline row".to_owned(),
            Form::New(key) => self.templates.get(key).action_label("Create"),
            Form::NewWiki => "Create wiki".to_owned(),
            Form::NewCategory => "Create category".to_owned(),
            Form::NewChapter | Form::NewOutlineChapter(_) => "Create chapter".to_owned(),
            Form::Contents => "Chapters".to_owned(),
            Form::LinkOutline => if self.panes[slot].document().is_some_and(|path| {
                self.vault
                    .as_ref()
                    .is_some_and(|vault| vault.entries[path].kind == Kind::Outline)
            }) {
                "Link a manuscript"
            } else {
                "Link an outline"
            }
            .to_owned(),
            Form::Attach(_) => "Attach an existing chapter".to_owned(),
            Form::InsertLink => "Insert a link".to_owned(),
            Form::Settings => "Settings".to_owned(),
            Form::OutlineDelete(_) => "Remove outline section?".to_owned(),
            Form::DeleteVaultItem { folder: true, .. } => "Delete folder?".to_owned(),
            Form::DeleteVaultItem { .. } => "Delete file?".to_owned(),
            Form::ConvertExport => "Convert exported manuscript".to_owned(),
            Form::ImageAlt => "Edit image alt text".to_owned(),
            _ => unreachable!("outline fields render in their rows"),
        };
        let picker = form.picks_document();
        let settings = form == Form::Settings;
        let choice = matches!(form, Form::Files | Form::AssignOutlineRow(_));
        let body = column().px_5().py_4().gap_3();
        let body = match form {
            Form::NewVault => body.pt_1().child(self.new_vault_fields(cx)),
            Form::Settings => body.pt_1().pb_3().child(self.settings_view(
                (f32::from(window.viewport_size().height) - 154.).max(120.),
                cx,
            )),
            Form::Contents | Form::AssignOutlineRow(_) => unreachable!("shown in the chapter navigator"),
            Form::Files => body.child(self.file_browser(
                slot,
                (f32::from(window.viewport_size().height) - 245.).clamp(100., 360.),
                cx,
            )),
            Form::MoveFiles => body.child(Field::new(&self.form_input)).child(self.folder_choices(cx)),
            Form::DailyGoal => body.child(Field::new(&self.form_input)).child(
                div().text_color(colors.fg_muted).child(
                    "Press Enter to save. Leave the field blank to clear the goal.",
                ),
            ),
            Form::ConvertExport => body.child(div().text_color(colors.fg_muted).child(
                "Replace the compiled export with links to the original chapters. The numbered export files stay on disk.",
            )),
            Form::OutlineDelete(_) => body.child(div().text_color(colors.fg_muted).child(
                super::outline_view::REMOVE_SECTION,
            )),
            Form::DeleteVaultItem { folder, .. } => body
                .child(self.pending_document.as_ref().map_or_else(String::new, |path| path.display().to_string()))
                .child(div().text_color(colors.fg_muted).child(
                    if folder {
                        "This folder and everything in it will move to .twome/trash. Links to its files may stop working."
                    } else {
                        "The file will move to .twome/trash in this vault. Links to the file may stop working."
                    },
                )),
            _ if form.file_creation() => body.pt_1().child(
                ScrollArea::new("creation-body")
                    .vertical()
                    .max_h(px((f32::from(window.viewport_size().height) - 154.).max(96.)))
                    .child(self.creation_body(form, false, cx)),
            ),
            _ => body
                .when(form == Form::LinkOutline, |body| body.child(
                    div().text_color(colors.fg_muted).child("Chapters attached to this outline will be added to the manuscript.")
                ))
                .child(Field::new(&self.form_input))
                .when(picker, |body| body.child(self.picker_results(slot, form, window, cx))),
        };
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .px_5()
            .items_start()
            .pt(px(TOOLBAR_HEIGHT))
            .when(self.form.is_some(), |layer| {
                layer.child(toolbar_panel_overlay().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|view, _, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        view.dismiss_popup(window, cx);
                    }),
                ))
            })
            .child({
                let panel = toolbar_panel(cx)
                    .occlude()
                    .debug_selector(|| "toolbar-form".into())
                    .w_full()
                    .when(form == Form::Files, |panel| {
                        panel.debug_selector(|| "vault-files-panel".into())
                    })
                    .max_w(px(match form {
                        Form::Settings => 584.,
                        Form::Files => 690.,
                        _ if picker => 550.,
                        _ => 460.,
                    }))
                    .child(
                        row()
                            .px_5()
                            .py_3()
                            .justify_between()
                            .child(match form {
                                Form::Settings => self.settings_tabs(window, cx),
                                Form::New(key) => self.creation_heading(key, cx),
                                _ => div()
                                    .text_size(px(16.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(title),
                            })
                            .child(
                                row()
                                    .gap_2()
                                    .when(settings, |actions| {
                                        actions.child(icon_button(
                                            "config-file",
                                            "Show config",
                                            IconName::FolderOpen,
                                            cx,
                                            |view, _, cx| {
                                                cx.reveal_path(&view.config_dir.join("config.toml"))
                                            },
                                        ))
                                    })
                                    .child(
                                        IconButton::new("close-popup", IconName::X)
                                            .size(ControlSize::Sm)
                                            .tooltip("Close")
                                            .on_click(cx.listener(|view, _, window, cx| {
                                                view.dismiss_popup(window, cx)
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        body.children(
                            self.form_error
                                .as_ref()
                                .filter(|_| !form.file_creation())
                                .map(|message| {
                                    div().text_color(colors.danger).child(message.clone())
                                }),
                        ),
                    )
                    .when(
                        !settings
                            && !form.file_creation()
                            && !picker
                            && !choice
                            && !matches!(form, Form::Contents | Form::DailyGoal),
                        |popup| {
                            popup.child(
                                row()
                                    .justify_end()
                                    .gap_2()
                                    .px_5()
                                    .py_3()
                                    .when(form == Form::Folder, |actions| {
                                        actions.child(icon_button(
                                            "browse-popup",
                                            "Browse",
                                            IconName::FolderOpen,
                                            cx,
                                            |view, window, cx| view.browse(window, cx),
                                        ))
                                    })
                                    .when(!creation || form == Form::NewVault, |footer| {
                                        footer.child(
                                            Button::new("cancel-popup", "Cancel")
                                                .size(ControlSize::Sm)
                                                .on_click(cx.listener(|view, _, window, cx| {
                                                    view.dismiss_popup(window, cx)
                                                })),
                                        )
                                    })
                                    .child(
                                        Button::new(
                                            "submit-popup",
                                            match form {
                                                Form::Folder => "Open",
                                                Form::NewVault => "Create vault",
                                                Form::ConvertExport => "Convert",
                                                Form::ImageAlt => "Save",
                                                Form::MoveFiles => "Move",
                                                Form::DuplicateManuscript => "Duplicate",
                                                Form::OutlineDelete(_) => "Remove",
                                                Form::DeleteVaultItem { folder: true, .. } => {
                                                    "Delete folder"
                                                }
                                                Form::DeleteVaultItem { .. } => "Delete file",
                                                _ => "Create",
                                            },
                                        )
                                        .disabled(
                                            form == Form::NewVault
                                                && (self
                                                    .form_input
                                                    .read(cx)
                                                    .text()
                                                    .trim()
                                                    .is_empty()
                                                    || self.creation_fields.destination.is_none()),
                                        )
                                        .variant(if matches!(form, Form::DeleteVaultItem { .. }) {
                                            ButtonVariant::Danger
                                        } else {
                                            ButtonVariant::Primary
                                        })
                                        .size(ControlSize::Sm)
                                        .on_click(
                                            cx.listener(|view, _, window, cx| {
                                                view.submit_form(window, cx)
                                            }),
                                        ),
                                    ),
                            )
                        },
                    );
                let popup = self.grow_from_toolbar(panel, cx);
                if let Some(focus) = &self.creation_fields.focus {
                    FocusScope::new(focus)
                        .w_full()
                        .trap()
                        .child(popup)
                        .into_any_element()
                } else {
                    popup.into_any_element()
                }
            })
            .into_any_element()
    }

    pub(super) fn picker_results(
        &self,
        slot: usize,
        form: Form,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let matches = self.link_options(slot, form, self.form_input.read(cx).text());
        let vault = self.vault.as_ref().unwrap();
        column()
            .id("popup-results")
            .role(gpui::Role::ListBox)
            .aria_label("Matching documents")
            .when_else(
                self.mobile.is_some(),
                |list| list.flex_1().min_h_0(),
                |list| {
                    list.max_h(px(
                        (f32::from(window.viewport_size().height) - 250.).clamp(72., 290.)
                    ))
                },
            )
            .overflow_y_scroll()
            .track_scroll(&self.search_panel.scroll)
            .when(matches.is_empty(), |list| {
                list.child(
                    div()
                        .py_2()
                        .text_color(cx.theme().colors.fg_muted)
                        .child("No matching documents."),
                )
            })
            .children(matches.into_iter().enumerate().map(|(index, path)| {
                let selected = index == self.search_panel.selected;
                let entry = &vault.entries[&path];
                self.pick_row(
                    format!("picker/{}", crate::vault::portable_path(&path)),
                    entry.title.clone(),
                    kind_icon(entry.kind),
                    Some(path.to_string_lossy().into_owned()),
                    cx,
                )
                .role(gpui::Role::ListBoxOption)
                .when(self.mobile.is_some(), |row| row.min_h(px(52.)))
                .aria_selected(selected)
                .rounded(corner_radius(cx))
                .flex_shrink_0()
                .when(selected, |row| row.bg(cx.theme().colors.selection))
                .on_mouse_move(cx.listener(move |view, _, _, cx| {
                    if view.search_panel.selected != index {
                        view.search_panel.selected = index;
                        cx.notify();
                    }
                }))
                .debug_selector({
                    let path = path.clone();
                    move || format!("picker/{}", crate::vault::portable_path(&path))
                })
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.choose_link(slot, form, path.clone(), window, cx);
                }))
            }))
    }
}
