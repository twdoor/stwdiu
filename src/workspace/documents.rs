use contwr::surfaces::{Cutout, PanelOrigin, content_opacity, scroll_edges, side_panel};
use contwr::theme::corner_radius;
use contwr::controls::IconButton;
use contwr::overlays::Tooltip;
use contwr::layout::column;
use contwr::layout::row;
use contwr::layout::small_label;
use std::{collections::BTreeSet, ops::Range, path::Path, rc::Rc};

use contwr::controls::{ButtonVariant, Scrollbar, TextInput};
use contwr::icons::IconName;
use contwr::theme::{ActiveTheme, ControlSize};
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, MouseButton, MouseDownEvent, ParentElement, Pixels,
    Render, SharedString, Stateful, Styled, Window, canvas, div, point, prelude::*, px,
};

use crate::{
    templates::{self, DEFAULT_STYLE, DocumentView},
};

use super::{
    Form, HoverTarget, LinkHover, Page, Workspace,
    kanban_view::{board_title, priority_color},
    markdown_view::ReadingMode,
    references,
    view::{WRITING_TOOLS_HEIGHT, button, icon_button},
};
use crate::vault::{
    Chapter, Kind, ManuscriptItem, Vault, body_without_title, file_title, word_count,
};

#[derive(Clone, PartialEq, Eq)]
pub(super) enum SidePanel {
    Chapters,
    Connections,
    Plugin(String, String),
}

impl SidePanel {
    pub(super) fn is_right_panel(&self) -> bool {
        matches!(self, Self::Connections | Self::Plugin(_, _))
    }
}

pub(super) const DOCUMENT_STATUS_HEIGHT: f32 = 28.;
const PANEL_WIDTH: f32 = 268.;
const PLUGIN_PANEL_WIDTH: f32 = 320.;
const PAGE_PADDING: f32 = 24.;

fn visible_text_range(
    input: &TextInput,
    field: Bounds<Pixels>,
    viewport: Bounds<Pixels>,
    cx: &App,
) -> Range<usize> {
    let at = |y| input.offset_for_point(point(field.left(), y), cx);
    let start = at(viewport.top().max(field.top()));
    let end = at(viewport.bottom().min(field.bottom()));
    let text = input.text();
    let end = text[end..]
        .find('\n')
        .map_or(text.len(), |length| end + length);
    start..end
}

fn with_manuscript_shortcuts(
    surface: Stateful<Div>,
    slot: usize,
    cx: &Context<Workspace>,
) -> Stateful<Div> {
    surface
        .key_context("StwdiuManuscript")
        .capture_key_down(cx.listener(move |view, event, window, cx| {
            view.handle_manuscript_key(slot, event, window, cx)
        }))
}

// Keep the full layout height for scrolling. Only prepare text and input
// geometry near the viewport, including the target of an offscreen caret jump.
pub(super) struct VisibleBlock {
    pub(super) child: AnyElement,
    pub(super) selected: bool,
}

impl Element for VisibleBlock {
    type RequestLayoutState = ();
    type PrepaintState = bool;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let visible = bounds.intersects(&window.content_mask().bounds);
        if visible || self.selected {
            self.child.prepaint(window, cx);
        }
        visible
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        visible: &mut bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        // A selected field still registers its input handlers when clipped.
        if *visible || self.selected {
            self.child.paint(window, cx);
        }
    }
}

pub(super) struct ManuscriptSurface {
    workspace: gpui::WeakEntity<Workspace>,
    slot: usize,
    _updates: gpui::Subscription,
    #[cfg(test)]
    pub(super) renders: usize,
}

impl ManuscriptSurface {
    pub(super) fn new(
        workspace: &gpui::Entity<Workspace>,
        slot: usize,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            workspace: workspace.downgrade(),
            slot,
            _updates: cx.observe(workspace, |_, _, cx| cx.notify()),
            #[cfg(test)]
            renders: 0,
        }
    }
}

impl Render for ManuscriptSurface {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        self.workspace
            .update(cx, |view, cx| {
                let vault = view.vault.as_ref().unwrap();
                let book = view.panes[self.slot].document().unwrap();
                let chapters = vault.chapters(book);
                view.writing_surface(
                    self.slot,
                    book,
                    vault,
                    view.manuscript(self.slot, chapters, vault, window, cx),
                    cx,
                )
            })
            .unwrap_or_else(|_| div().into_any_element())
    }
}

impl Workspace {
    pub(super) fn document_controls(
        &self,
        slot: usize,
        vault: &Vault,
        pane_width: f32,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let pane = &self.panes[slot];
        let path = pane.document().unwrap();
        if self.document_plugin_view(path).is_some() {
            return Vec::new();
        }
        let document_view = self.templates.view(&vault.entries[path]);
        let source = pane.editors.contains_key(path);
        let mut buttons = Vec::new();
        for (panel, id, label, glyph) in [
            (SidePanel::Chapters, "chapters", "Chapters", IconName::List),
            (SidePanel::Connections, "links", "Links", IconName::Link),
        ] {
            if panel == SidePanel::Chapters && (document_view != DocumentView::Manuscript || source)
            {
                continue;
            }
            let active = pane.panel.as_ref() == Some(&panel);
            let variant = if active {
                ButtonVariant::Subtle
            } else {
                ButtonVariant::Ghost
            };
            let panel_for_toggle = panel.clone();
            let toggle = move |view: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                if panel_for_toggle == SidePanel::Chapters {
                    if active {
                        view.close_chapters(slot, window, cx);
                    } else {
                        view.pin_chapters(slot, cx);
                    }
                } else {
                    view.active = slot;
                    view.sidebar.drawer = false;
                    view.panes[slot].manuscript_panel = Default::default();
                    view.panes[slot].set_panel((!active).then(|| panel_for_toggle.clone()));
                    cx.notify();
                }
            };
            let control = if pane_width >= 490. {
                button((id, slot), label, glyph, cx, toggle)
                    .size(ControlSize::Md)
                    .variant(variant)
                    .into_any_element()
            } else {
                icon_button((id, slot), label, glyph, cx, toggle)
                    .selected(active)
                    .into_any_element()
            };
            buttons.push(
                div()
                    .debug_selector(move || format!("toggle-{id}-{slot}"))
                    .child(control)
                    .into_any_element(),
            );
        }
        for view_def in self.plugins.panel_views() {
            let panel_id = SidePanel::Plugin(view_def.plugin_id.clone(), view_def.id.clone());
            let active = pane.panel.as_ref() == Some(&panel_id);
            let variant = if active {
                ButtonVariant::Subtle
            } else {
                ButtonVariant::Ghost
            };
            let glyph = contwr::icons::resolve_icon(view_def.icon.as_deref(), IconName::Puzzle);
            let label = view_def.name.clone();
            let full_id = view_def.full_id.clone();
            let toggle_id = SharedString::from(format!("plugin-panel-btn-{slot}-{}", view_def.full_id));
            let pid = view_def.plugin_id.clone();
            let vid = view_def.id.clone();
            let toggle = move |view: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                view.active = slot;
                view.sidebar.drawer = false;
                view.panes[slot].manuscript_panel = Default::default();
                view.panes[slot].set_panel((!active).then(|| panel_id.clone()));
                if !active {
                    view.prepare_plugin_view_inputs(slot, &pid, &vid, window, cx);
                }
                cx.notify();
            };
            let control = if pane_width >= 600. {
                button(toggle_id, label, glyph, cx, toggle)
                    .size(ControlSize::Md)
                    .variant(variant)
                    .into_any_element()
            } else {
                icon_button(toggle_id, label, glyph, cx, toggle)
                    .selected(active)
                    .into_any_element()
            };
            buttons.push(
                div()
                    .debug_selector(move || format!("toggle-plugin-panel-{full_id}-{slot}"))
                    .child(control)
                    .into_any_element(),
            );
        }
        let (icon, tooltip) = match (document_view, source) {
            (DocumentView::Markdown { .. }, true) => (IconName::BookOpen, "Preview Markdown"),
            (DocumentView::Markdown { .. }, false) => (IconName::PenLine, "Edit Markdown"),
            (DocumentView::Manuscript, true) => (IconName::BookOpen, "Return to manuscript"),
            (DocumentView::Outline, true) => (IconName::List, "Return to outline"),
            (DocumentView::Outline, false) => (IconName::PenLine, "Edit outline Markdown"),
            _ => return buttons,
        };
        let path = path.to_owned();
        buttons.push(
            IconButton::new(("document-mode", slot), icon)
                .size(if pane_width >= 490. {
                    ControlSize::Lg
                } else {
                    ControlSize::Sm
                })
                .tooltip(tooltip)
                .on_click(cx.listener(move |view, _, window, cx| {
                    if source {
                        if view.save_pane(slot, cx) {
                            view.panes[slot].close_editor();
                            if !matches!(document_view, DocumentView::Markdown { .. }) {
                                view.begin_writing(slot, window, cx);
                            }
                            view.focus_pane(slot, window, cx);
                        }
                    } else {
                        view.start_editor(slot, path.clone(), None, window, cx);
                    }
                }))
                .into_any_element(),
        );
        buttons
    }

    pub(super) fn document(
        &self,
        slot: usize,
        path: &Path,
        vault: &Vault,
        pane_width: f32,
        cx: &Context<Self>,
    ) -> AnyElement {
        let entry = &vault.entries[path];
        let (view, style) = self.templates.renderer(entry);
        let markdown_style = style.markdown(&DEFAULT_STYLE);
        let pane = &self.panes[slot];
        let colors = &cx.theme().colors;
        let editor = pane.editor().or_else(|| self.other_editor(slot, path));
        let chapter = pane.editor().filter(|editor| editor.path != path);
        let raw = pane.editors.contains_key(path);
        let manuscript = view == DocumentView::Manuscript;
        let chapters = (manuscript && !raw).then(|| vault.chapters(path));
        let popup = self.toolbar_popup().is_some();
        let right_panel_open = pane.panel.as_ref().is_some_and(SidePanel::is_right_panel);
        let links = pane.links_reveal.position(cx).0;
        let connections_open = right_panel_open;
        let rendered_panel = pane
            .panel
            .as_ref()
            .filter(|p| p.is_right_panel())
            .or_else(|| (links > 0.).then_some(pane.last_right_panel.as_ref()).flatten());
        let is_plugin_panel = matches!(rendered_panel, Some(SidePanel::Plugin(_, _)));
        let panel_width = if is_plugin_panel {
            PLUGIN_PANEL_WIDTH
        } else {
            PANEL_WIDTH
        };
        let manuscript_panel = chapters
            .as_ref()
            .filter(|_| {
                self.mobile.is_none()
                    && !right_panel_open
                    && !popup
                    && !self.sidebar.drawer
            })
            .map(|chapters| self.manuscript_panel(slot, path, chapters, vault, cx));
        let panel = ((connections_open || links > 0.) && !popup).then(|| match rendered_panel {
            Some(SidePanel::Plugin(plugin_id, view_id)) => {
                self.render_plugin_side_panel(slot, plugin_id, view_id, cx)
            }
            _ => self.connections(slot, path, vault, cx).into_any_element(),
        });
        let chapter_title = chapter.map(|editor| {
            chapters
                .as_ref()
                .and_then(|chapters| {
                    chapters
                        .iter()
                        .find(|chapter| chapter.path.as_ref() == Some(&editor.path))
                })
                .map_or_else(
                    || vault.entries[&editor.path].title.clone(),
                    |chapter| chapter.title.clone(),
                )
        });
        let text = editor.map_or(entry.text.as_str(), |editor| editor.input.read(cx).text());
        let contents = chapters
            .as_ref()
            .filter(|_| self.mobile.is_some() && chapter.is_none());
        let words = if let Some(chapters) = contents {
            Some(
                chapters
                    .iter()
                    .filter_map(|chapter| chapter.path.as_ref())
                    .map(|path| vault.entries[path].draft_words)
                    .sum(),
            )
        } else if !self.mobile_compact() && (!manuscript || editor.is_some()) {
            let source = editor.map_or(path, |editor| editor.path.as_path());
            let entry = &vault.entries[source];
            Some(if entry.kind == Kind::Text && entry.text == text {
                entry.draft_words
            } else {
                word_count(source, &entry.title, text)
            })
        } else {
            None
        };
        let measure = style.width.unwrap_or(self.appearance.layout.writing_width);
        let margin = (pane_width - measure).max(0.) / 2. + PAGE_PADDING;
        // A live tool such as a writing timer stays usable alongside the text.
        let docked = connections_open && is_plugin_panel && pane_width >= panel_width + 320.;
        let mut dim = if !docked && panel.is_some() && margin < panel_width {
            links
        } else {
            0.
        };
        if self.tools.writing
            && slot == self.visible_slots().start
            && margin < self.appearance.layout.sidebar_width
        {
            dim = dim.max(self.sidebar.reveal.position(cx).0);
        }
        let body = match (view, raw) {
            (DocumentView::Manuscript, false) => {
                let mut bounds = div().size_full();
                self.manuscript_surfaces[slot]
                    .clone()
                    .cached(bounds.style().clone())
                    .into_any_element()
            }
            (DocumentView::Outline, false) => self
                .structured_outline(slot, path, vault, pane_width.min(measure), cx)
                .into_any_element(),
            (DocumentView::Wiki, true) => self
                .live_editor(slot, &pane.editors[path], 0, markdown_style, cx)
                .into_any_element(),
            (DocumentView::Wiki, false) => {
                let saved = editor.is_none().then(|| vault.editor_text(path, text));
                let text = saved.as_deref().unwrap_or(text);
                let visual = editor.map(|e| e.visual.clone()).unwrap_or_default();
                let body = self.reading_view(
                    slot,
                    path,
                    text,
                    ReadingMode::ClickToEdit {
                        start: 0,
                        chapter: false,
                        visual: visual.clone(),
                    },
                    markdown_style,
                    cx,
                );
                self.click_to_edit(slot, path, Some((0, visual)), body, cx)
            }
            (DocumentView::Markdown { prose }, _) => {
                let text = if editor.is_none() {
                    templates::without_binding(text)
                } else {
                    text
                };
                let body = body_without_title(text, &[&entry.title, &file_title(path)]);
                let start = text.len() - body.len();
                if raw {
                    self.live_editor(slot, &pane.editors[path], start, markdown_style, cx)
                        .into_any_element()
                } else {
                    let (mode, visual) = if prose {
                        (ReadingMode::Plain { start }, None)
                    } else {
                        let visual = editor.map(|e| e.visual.clone()).unwrap_or_default();
                        (
                            ReadingMode::ClickToEdit {
                                start,
                                chapter: false,
                                visual: visual.clone(),
                            },
                            Some((start, visual)),
                        )
                    };
                    let body = self.reading_view(slot, path, body, mode, markdown_style, cx);
                    self.click_to_edit(slot, path, visual, body, cx)
                }
            }
            (_, true) => self.editor_view(slot, &pane.editors[path], cx),
        };

        let document = column()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(
                column()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .when(dim > 0., |page| page.opacity(1. - dim * 0.65))
                    .child(if manuscript && !raw {
                        div().absolute().inset_0().child(body).into_any_element()
                    } else {
                        self.writing_surface(slot, path, vault, body, cx)
                    })
                    .when(
                        self.tools.writing
                            && self.mobile.is_none()
                            && view != DocumentView::Outline,
                        |page| {
                            // Keep the fade inside the page margins and clear of the scrollbar.
                            page.child(
                                scroll_edges(&pane.scroll, cx.theme().colors.sunken)
                                    .top_inset(px(WRITING_TOOLS_HEIGHT) * self.tools.amount)
                                    .left(px(PAGE_PADDING / 2.))
                                    .right(px(PAGE_PADDING / 2.)),
                            )
                        },
                    )
                    .children(manuscript_panel),
            )
            .when(contents.is_none(), |page| {
                page.child(
                    row()
                        .px_4()
                        .h(px(DOCUMENT_STATUS_HEIGHT))
                        .when(self.mobile_compact(), |bar| bar.hidden())
                        .opacity(self.tools.amount)
                        .flex_shrink_0()
                        .gap_2()
                        .text_size(px(12.))
                        .text_color(colors.fg_muted)
                        .when(self.mobile.is_none() && self.dirty(slot, cx), |bar| {
                            bar.child("Saving…")
                        })
                        .children(
                            chapter_title.map(|title| div().min_w_0().truncate().child(title)),
                        )
                        .child(div().flex_1())
                        .when(
                            self.tools.writing
                                && self.mobile.is_none()
                                && self.appearance.layout.writing_hints
                                && !self.show_split()
                                && self.form.is_none()
                                && pane.panel.is_none()
                                && !self.sidebar.drawer,
                            |bar| {
                                let selected = pane
                                    .writing_input()
                                    .is_some_and(|input| !input.read(cx).selection().is_empty());
                                let hint = if selected {
                                    "Right-click to format selection"
                                } else if manuscript && !raw && pane_width >= 660. {
                                    "Pause at the left edge for chapters"
                                } else if pane_width < 660. {
                                    "Esc for controls"
                                } else {
                                    "Move to the top or press Esc for controls"
                                };
                                bar.child(div().min_w_0().truncate().child(hint))
                                    .child(div().flex_1())
                            },
                        )
                        .children(words.map(|words| {
                            format!("{words} {}", if words == 1 { "word" } else { "words" })
                        })),
                )
            })
            .when(
                manuscript
                    && self.mobile.is_none()
                    && !raw
                    && !vault.is_export(path)
                    && pane.panel.is_none()
                    && !popup
                    && !self.sidebar.drawer,
                |pane| pane.child(self.manuscript_add_edge(slot, cx)),
            );
        row()
            .relative()
            .flex_1()
            .min_h_0()
            .items_stretch()
            .when(docked, |r| r.pr(px(panel_width)))
            .child(document.when(connections_open && !docked, |doc| {
                doc.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |view, _, _, cx| {
                        view.panes[slot].panel = None;
                        cx.notify();
                    }),
                )
            }))
            .when_some(panel, |body, panel| {
                let top = if self.tools.writing && self.mobile.is_none() {
                    WRITING_TOOLS_HEIGHT
                } else {
                    0.
                };
                body.child(
                    column()
                        .absolute()
                        .top(px(top))
                        .right_0()
                        .bottom(px(DOCUMENT_STATUS_HEIGHT))
                        .w(px(panel_width))
                        .max_w(gpui::relative(0.94))
                        .child(
                            Cutout::tracked(
                                PanelOrigin::Right,
                                links,
                                !connections_open,
                                side_panel(cx)
                                    .opacity(content_opacity(links))
                                    .debug_selector(move || format!("document-panel-{slot}"))
                                    .child(panel),
                            )
                            .in_pane(slot, self.show_split()),
                        ),
                )
            })
            .children(self.find_bar_view(slot, cx))
            .into_any_element()
    }

    fn writing_surface(
        &self,
        slot: usize,
        path: &Path,
        vault: &Vault,
        body: impl IntoElement,
        cx: &Context<Self>,
    ) -> AnyElement {
        let pane = &self.panes[slot];
        let (top, bottom) = pane.writing_padding.get();
        let (view, style) = self.templates.renderer(&vault.entries[path]);
        let wiki = self.mobile.is_none() && view == DocumentView::Wiki;
        let local_template = (self.mobile.is_none() && !wiki)
            .then(|| self.templates.template_for(&vault.entries[path]))
            .flatten();
        let width = style.width.unwrap_or(self.appearance.layout.writing_width);
        column()
            .size_full()
            .min_h_0()
            .child(
                column()
                    .id(("writing", slot))
                    .overflow_y_scroll()
                    .overflow_x_hidden()
                    .track_scroll(&pane.scroll)
                    .flex_1()
                    .min_h_0()
                    .child(
                        column()
                            .max_w(px(width))
                            .flex_shrink_0()
                            .when(view != DocumentView::Outline, |body| {
                                body.font_family(cx.theme().font_family.clone())
                            })
                            .w_full()
                            .mx_auto()
                            .px(px(PAGE_PADDING))
                            .pt(px(if self.tools.writing && self.mobile.is_none() {
                                WRITING_TOOLS_HEIGHT + 16.
                            } else if self.tools.writing && !self.mobile_compact() {
                                super::mobile::view::MOBILE_HEADER_HEIGHT + 14.
                            } else if self.mobile_compact() {
                                6.
                            } else {
                                22.
                            }) + top)
                            .pb(px(if self.tools.writing && self.mobile.is_some() {
                                128.
                            } else {
                                76.
                            }) + bottom)
                            .gap_5()
                            .when(wiki, |body| {
                                body.child(self.wiki_entry_header(slot, path, vault, cx))
                            })
                            .when_some(local_template, |body, template| {
                                body.child(self.template_entry_header(slot, path, vault, template, cx))
                            })
                            .child(body)
                            .when(wiki && pane.panel != Some(SidePanel::Connections), |body| {
                                body.child(self.wiki_relations(slot, path, vault, cx))
                            }),
                    ),
            )
            .child(
                Scrollbar::new(
                    ("writing-scrollbar", slot),
                    &pane.scroll,
                    gpui::Axis::Vertical,
                )
                .auto(),
            )
            .child(pane.smooth_scroll.capture_wheel(&pane.scroll))
            .relative()
            .into_any_element()
    }

    fn template_entry_header(
        &self,
        slot: usize,
        path: &Path,
        vault: &Vault,
        template: &crate::templates::Template,
        cx: &Context<Self>,
    ) -> Div {
        let colors = &cx.theme().colors;
        let writing = &self.appearance.typography;
        let eyebrow = template
            .style
            .header_badge
            .clone()
            .unwrap_or_else(|| {
                let mut chars = template.name().chars();
                match chars.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                }
            });
        let tint = template
            .style
            .accent
            .as_deref()
            .and_then(|hex| hex.strip_prefix('#'))
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .map(|val| gpui::Hsla::from(gpui::rgb(val)))
            .unwrap_or(colors.accent);
        let rename_path = path.to_owned();
        let title = vault.entries[path].title.clone();
        let rename_title = title.clone();
        column()
            .debug_selector(|| "template-entry-header".into())
            .gap_1()
            .pb_4()
            .border_b_1()
            .border_color(colors.border.opacity(0.45))
            .when(!eyebrow.is_empty(), |col| {
                col.child(
                    div()
                        .font_family(self.interface_font.clone())
                        .text_size(px(12.))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(tint)
                        .child(eyebrow),
                )
            })
            .child(
                div()
                    .id(("template-entry-heading", slot))
                    .debug_selector(|| "template-entry-heading".into())
                    .cursor_text()
                    .tooltip(Tooltip::text("Double-click to rename"))
                    .text_size(px(writing.writing_size * 1.6))
                    .line_height(gpui::relative(1.25))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(title)
                    .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                        if event.click_count() == 2 {
                            view.show_document_rename(
                                slot,
                                rename_path.clone(),
                                &rename_title,
                                window,
                                cx,
                            );
                        }
                    })),
            )
    }

    fn manuscript(
        &self,
        slot: usize,
        chapters: Vec<Chapter>,
        vault: &Vault,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let colors = &cx.theme().colors;
        let pane = &self.panes[slot];
        let book = pane.document().unwrap();
        let manuscript_style = &templates::builtin(Kind::Manuscript).style;
        let focus_active = self.appearance.layout.focus_mode
            && pane
                .editors
                .values()
                .any(|ed| ed.input.read(cx).focus().is_focused(window));
        let mut shown = BTreeSet::new();
        let items = vault.manuscript_items(book, &chapters);
        column()
            .gap_6()
            .when(items.is_empty() && !vault.is_export(book), |body| {
                body.child(
                    column()
                        .gap_4()
                        .pt_4()
                        .child(
                            div()
                                .text_size(px(24.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(vault.entries[book].title.clone()),
                        )
                        .when_else(
                            self.can_attach_chapter(slot),
                            |body| {
                                body.child(
                                    self.chapter_buttons(
                                        slot,
                                        super::chapter_navigator::ChapterButtons::Empty,
                                        cx,
                                    )
                                    .font_family(self.interface_font.clone()),
                                )
                            },
                            |body| body.child("No chapters linked yet."),
                        ),
                )
            })
            .when(chapters.is_empty() && vault.is_export(book), |body| {
                body.child(
                    div()
                        .text_color(colors.fg_muted)
                        .child("No chapters found."),
                )
            })
            .children(items.into_iter().enumerate().map(|(position, item)| {
                let index = match item {
                    ManuscriptItem::Section(title) => {
                        let selector = format!("manuscript-section-{title}");
                        return row()
                            .id(("manuscript-section", position))
                            .debug_selector(move || selector)
                            .gap_3()
                            .pt_3()
                            .when(focus_active, |row| row.opacity(0.38))
                            .child(small_label(title.to_uppercase(), colors.fg_muted))
                            .child(div().flex_1().border_t_1().border_color(colors.border))
                            .into_any_element();
                    }
                    ManuscriptItem::Planned(planned) => {
                        let book = book.to_owned();
                        let title = planned.title.clone();
                        let row = column()
                            .gap_2()
                            .pt_3()
                            .child(div().text_color(colors.fg_muted).child(title.clone()));
                        let has_draft = planned.attachment.as_ref().is_some_and(|path| {
                            let entry = &vault.entries[path];
                            let text = templates::without_binding(&entry.text);
                            !body_without_title(text, &[&entry.title, &file_title(path)])
                                .trim()
                                .is_empty()
                        });
                        return row
                            .child(self.manuscript_placeholder(
                                (slot, position),
                                &title,
                                if has_draft {
                                    "Draft available"
                                } else {
                                    "Not written yet"
                                },
                                if has_draft {
                                    "Add draft"
                                } else {
                                    "Start writing"
                                },
                                move |view, window, cx| {
                                    view.start_outline_chapter(slot, &book, &planned, window, cx);
                                },
                                cx,
                            ))
                            .into_any_element();
                    }
                    ManuscriptItem::Chapter(index) => index,
                };
                let chapter = &chapters[index];
                let Some(path) = &chapter.path else {
                    return div()
                        .text_color(colors.danger)
                        .child(format!("Missing chapter: {}", chapter.title))
                        .into_any_element();
                };
                let first = shown.insert(path.clone());
                let editor = pane.editors.get(path);
                let shared = self.other_editor(slot, path);
                let entry = &vault.entries[path];
                let saved = &entry.text;
                let style = self.templates.renderer(entry).1.markdown(manuscript_style);
                let text = editor.or(shared).map_or_else(
                    || templates::without_binding(saved),
                    |editor| editor.input.read(cx).text(),
                );
                let body = body_without_title(text, &[&chapter.title, &file_title(path)]);
                let start = text.len() - body.len();
                let active_chapter = editor.filter(|editor| {
                    first
                        && (self.mobile.is_some()
                            || editor.input.read(cx).focus().is_focused(window))
                });
                let child = column()
                    .id(("chapter", index))
                    .gap_3()
                    .pt_3()
                    .when(focus_active && active_chapter.is_none(), |col| {
                        col.opacity(0.38)
                    })
                    .child(
                        div()
                            .when(focus_active && active_chapter.is_some(), |el| {
                                el.opacity(0.55)
                            })
                            .child(self.editable_document_title(
                                slot,
                                path,
                                &chapter.title,
                                false,
                                cx,
                            )),
                    )
                    .child(if let Some(editor) = active_chapter {
                        with_manuscript_shortcuts(
                            self.live_editor(slot, editor, start, style, cx),
                            slot,
                            cx,
                        )
                        .into_any_element()
                    } else if body.trim().is_empty() {
                            let path = path.clone();
                            self.manuscript_placeholder(
                                (slot, position),
                                &chapter.title,
                                "Not written yet",
                                "Start writing",
                                move |view, window, cx| {
                                    view.start_editor(slot, path.clone(), Some(start), window, cx);
                                },
                                cx,
                            )
                            .into_any_element()
                        } else {
                            let visual = editor
                                .filter(|_| first)
                                .map(|e| e.visual.clone())
                                .unwrap_or_default();
                            let body = self.reading_view(
                                slot,
                                path,
                                body,
                                ReadingMode::ClickToEdit {
                                    start,
                                    chapter: true,
                                    visual: visual.clone(),
                                },
                                style,
                                cx,
                            );
                            self.click_to_edit(slot, path, Some((start, visual)), body, cx)
                        },
                    )
                    .into_any_element();
                VisibleBlock {
                    child,
                    selected: first && pane.selected_editor.as_ref() == Some(path),
                }
                .into_any_element()
            }))
    }

    fn manuscript_placeholder(
        &self,
        (slot, position): (usize, usize),
        title: &str,
        message: &'static str,
        label: &'static str,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Div {
        let colors = &cx.theme().colors;
        let selector = format!("manuscript-start-{title}");
        row()
            .gap_2()
            .flex_wrap()
            .child(div().italic().text_color(colors.fg_muted).child(message))
            .child(
                div()
                    .id(SharedString::from(format!(
                        "manuscript-start-{slot}-{position}"
                    )))
                    .debug_selector(move || selector)
                    .role(gpui::Role::Button)
                    .tab_index(0)
                    .cursor_pointer()
                    .text_color(colors.accent)
                    .underline()
                    .child(label)
                    .on_click(cx.listener(move |view, _, window, cx| on_click(view, window, cx))),
            )
    }

    fn click_to_edit(
        &self,
        slot: usize,
        path: &Path,
        visual: Option<(usize, Rc<super::visual_text::VisualText>)>,
        body: AnyElement,
        cx: &Context<Self>,
    ) -> AnyElement {
        let path = path.to_owned();
        let clear = visual.as_ref().map(|(_, visual)| visual.clone());
        let container = div()
            .id(SharedString::from(format!(
                "{slot}/edit/{}",
                path.display()
            )))
            .debug_selector(|| "click-to-edit".to_owned())
            .relative()
            .cursor_text()
            .children(clear.map(|clear| {
                canvas(move |_, _, _| clear.clear(), |_, _, _, _| {})
                    .absolute()
                    .inset_0()
            }))
            .child(body);
        if self.mobile.is_none() {
            container
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                        if event.modifiers.modified() {
                            return;
                        }
                        window.prevent_default();
                        let caret = visual.as_ref().map(|(start, visual)| {
                            visual
                                .offset(event.position)
                                .map_or(*start, |offset| offset.max(*start))
                        });
                        view.start_editor(slot, path.clone(), caret, window, cx);
                        if event.click_count >= 2
                            && let Some(offset) = caret
                            && let Some(editor) = view.panes[slot].editor()
                        {
                            editor.input.update(cx, |input, cx| {
                                let range = super::markdown_view::click_selection(
                                    input.text(),
                                    offset,
                                    event.click_count,
                                );
                                input.select(range, cx);
                            });
                        }
                    }),
                )
                .into_any_element()
        } else {
            container
                .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                    if !event.modifiers().modified() {
                        let caret = visual.as_ref().map(|(start, visual)| {
                            visual
                                .offset(event.position())
                                .map_or(*start, |offset| offset.max(*start))
                        });
                        view.start_editor(slot, path.clone(), caret, window, cx);
                    }
                }))
                .into_any_element()
        }
    }

    pub(super) fn editable_document_title(
        &self,
        slot: usize,
        path: &Path,
        title: &str,
        centered_header: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let target = path.to_owned();
        let title = title.to_owned();
        let editing = self.form == Some((slot, Form::RenameDocument))
            && self.pending_document.as_deref() == Some(path);
        div()
            .id(("document-title", slot))
            .debug_selector(|| "document-title".to_owned())
            .min_w_0()
            .when(!centered_header, |heading| {
                let writing = &self.appearance.typography;
                heading
                    .text_size(px(writing.writing_size * 1.25))
                    .line_height(gpui::relative(1.25))
            })
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .when_else(
                editing,
                |heading| {
                    let heading = if centered_header {
                        // Size the centered heading to the draft, with room for its caret.
                        let draft = self.form_input.read(cx).text().to_owned();
                        heading
                            .relative()
                            .max_w_full()
                            .child(
                                div()
                                    .truncate()
                                    .pr(px(2.))
                                    .opacity(0.)
                                    .child(if draft.is_empty() { " ".into() } else { draft }),
                            )
                            .child(div().absolute().inset_0().child(self.form_input.clone()))
                    } else {
                        heading
                            .w(px(360.))
                            .max_w_full()
                            .child(self.form_input.clone())
                    };
                    heading.on_mouse_down_out(cx.listener(|view, _, window, cx| {
                        if matches!(view.form, Some((_, Form::RenameDocument))) {
                            view.close_form(window, cx);
                        }
                    }))
                },
                |heading| {
                    if self.mobile.is_some() {
                        return heading.cursor_pointer().child(title).on_click(cx.listener(
                            move |view, _, window, cx| {
                                view.open_document(slot, target.clone(), window, cx)
                            },
                        ));
                    }
                    heading
                        .truncate()
                        .cursor_text()
                        .tooltip(Tooltip::text("Double-click to rename"))
                        .child(title.clone())
                        .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                            if event.click_count() == 2 {
                                view.show_document_rename(slot, target.clone(), &title, window, cx);
                            }
                        }))
                },
            )
    }

    fn ref_row(
        &self,
        slot: usize,
        source: &crate::vault::RefSource,
        group: &str,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let vault = self.vault.as_ref().unwrap();
        match source {
            crate::vault::RefSource::Moodboard(path) => {
                let title = vault
                    .moodboards
                    .get(path)
                    .map(|(b, _)| b.title.clone())
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| {
                        crate::workspace::view::display_name(path.parent().unwrap_or(path))
                    });
                let parent = path
                    .parent()
                    .filter(|folder| !folder.as_os_str().is_empty())
                    .map(|folder| folder.to_string_lossy().into_owned());
                let page = Page::Moodboard(path.clone());
                self.pick_row(
                    format!("{group}/{}", crate::vault::portable_path(path)),
                    title,
                    IconName::LayoutGrid,
                    parent,
                    cx,
                )
                .on_click(cx.listener(move |view, event: &gpui::ClickEvent, window, cx| {
                    view.open_project_page(
                        slot,
                        page.clone(),
                        event.modifiers().secondary(cx),
                        window,
                        cx,
                    );
                }))
            }
            crate::vault::RefSource::KanbanCard(path) => {
                let colors = &cx.theme().colors;
                let entry = &vault.entries[path];
                let card_id = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default();
                let card = crate::kanban::KanbanCard::parse(&entry.text, card_id).ok();
                let board_path = path
                    .parent()
                    .and_then(Path::parent)
                    .map(|dir| dir.join(crate::kanban::KANBAN_FILE))
                    .filter(|p| vault.kanbans.contains_key(p));
                let board_ref = board_path.as_ref().and_then(|p| vault.kanbans.get(p));
                let col_label = card.as_ref().and_then(|c| {
                    board_ref.and_then(|(b, _)| {
                        b.columns
                            .iter()
                            .find(|col| col.id == c.meta.column)
                            .map(|col| col.title.clone())
                    })
                });
                let subtitle = board_path
                    .as_ref()
                    .zip(board_ref)
                    .map(|(p, (b, _))| board_title(p, b));
                let progress = card
                    .as_ref()
                    .map(|c| c.checklist_progress())
                    .filter(|(_, total)| *total > 0);
                let dot_color = card
                    .as_ref()
                    .map(|c| priority_color(c.meta.priority, colors))
                    .unwrap_or(colors.fg_muted);
                let title = card
                    .as_ref()
                    .map(|c| c.meta.title.clone())
                    .unwrap_or_else(|| entry.title.clone());
                let open_path = path.clone();
                row()
                    .id(SharedString::from(format!(
                        "{group}/{}",
                        crate::vault::portable_path(path)
                    )))
                    .w_full()
                    .min_w_0()
                    .gap_2()
                    .px_2()
                    .py_1p5()
                    .rounded(corner_radius(cx))
                    .cursor_pointer()
                    .hover(|s| s.bg(colors.hover))
                    .child(div().size(px(8.)).flex_shrink_0().rounded_full().bg(dot_color))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().text_size(px(13.)).child(title))
                            .when_some(subtitle, |col, board_name| {
                                col.child(
                                    div()
                                        .truncate()
                                        .text_size(px(11.))
                                        .text_color(colors.fg_muted)
                                        .child(board_name),
                                )
                            }),
                    )
                    .when_some(progress, |r, (done, total)| {
                        r.child(
                            div()
                                .px_1p5()
                                .rounded(corner_radius(cx))
                                .bg(colors.sunken)
                                .text_size(px(10.))
                                .text_color(colors.fg_muted)
                                .child(format!("{done}/{total}")),
                        )
                    })
                    .when_some(col_label, |r, col_title| {
                        r.child(
                            div()
                                .px_1p5()
                                .rounded(corner_radius(cx))
                                .bg(colors.sunken)
                                .text_size(px(10.))
                                .text_color(colors.fg_muted)
                                .child(col_title),
                        )
                    })
                    .when_some(board_path, |r, bp| {
                        r.child(
                            icon_button(
                                SharedString::from(format!(
                                    "{group}-open-board-{}",
                                    crate::vault::portable_path(path)
                                )),
                                "Open kanban board",
                                IconName::Columns2,
                                cx,
                                move |view, window, cx| {
                                    cx.stop_propagation();
                                    view.open_project_page(
                                        slot,
                                        Page::Kanban(bp.clone()),
                                        window.modifiers().secondary(cx),
                                        window,
                                        cx,
                                    );
                                },
                            )
                            .size(ControlSize::Sm),
                        )
                    })
                    .on_click(cx.listener(move |view, event: &gpui::ClickEvent, window, cx| {
                        view.open_link(
                            slot,
                            open_path.clone(),
                            event.modifiers().secondary(cx),
                            window,
                            cx,
                        );
                    }))
            }
            crate::vault::RefSource::Document(path)
            | crate::vault::RefSource::WikiEntry(path) => {
                self.document_row(slot, path, group, cx)
            }
        }
    }

    fn wiki_relations(&self, slot: usize, path: &Path, vault: &Vault, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let production: Vec<_> = vault
            .incoming_refs(path)
            .into_iter()
            .filter(|source| {
                matches!(
                    source,
                    crate::vault::RefSource::Moodboard(_) | crate::vault::RefSource::KanbanCard(_)
                )
            })
            .collect();
        column()
            .gap_2()
            .pt_4()
            .border_t_1()
            .border_color(colors.border)
            .children(
                ["Linked from", "Mentions", "Links to"]
                    .into_iter()
                    .enumerate()
                    .map(|(index, label)| {
                        let paths = vault.relations(path, index);
                        let open = self.panes[slot].relation_open[index];
                        column()
                            .rounded(corner_radius(cx))
                            .bg(colors.surface)
                            .child(button(
                                ("wiki-relation", index),
                                format!("{label} · {}", paths.len()),
                                if open {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                },
                                cx,
                                move |view, _, cx| {
                                    view.panes[slot].relation_open[index] = !open;
                                    cx.notify();
                                },
                            ))
                            .when(open, |body| {
                                body.when(paths.is_empty(), |body| {
                                    body.child(
                                        div()
                                            .px_3()
                                            .pb_2()
                                            .text_color(colors.fg_muted)
                                            .child("No results."),
                                    )
                                })
                                .children(
                                    paths
                                        .iter()
                                        .map(|target| self.document_row(slot, target, label, cx)),
                                )
                            })
                    }),
            )
            .when(!production.is_empty(), |body| {
                body.child(
                    column()
                        .rounded(corner_radius(cx))
                        .bg(colors.surface)
                        .p_2()
                        .gap_1()
                        .child(small_label("Boards & cards", colors.fg_muted))
                        .children(
                            production
                                .iter()
                                .map(|source| self.ref_row(slot, source, "wiki-production", cx)),
                        ),
                )
            })
    }

    fn connections(
        &self,
        slot: usize,
        path: &Path,
        vault: &Vault,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let colors = &cx.theme().colors;
        column()
            .id(("connections", slot))
            .min_h_0()
            .overflow_y_scroll()
            .p_4()
            .child(
                row()
                    .gap_3()
                    .child(small_label("Connections", colors.fg_muted))
                    .when(self.panes[slot].writing_input().is_some(), |bar| {
                        bar.child(icon_button(
                            ("insert-link", slot),
                            self.action_hint(&crate::actions::Action::Link, "Insert link"),
                            IconName::Link,
                            cx,
                            move |view, window, cx| {
                                view.show_form(slot, Form::InsertLink, window, cx)
                            },
                        ))
                    }),
            )
            .when_else(
                vault.entries[path].kind == Kind::Wiki,
                |body| body.child(self.wiki_relations(slot, path, vault, cx)),
                |body| body.child(self.backlinks(slot, path, vault, cx)),
            )
    }

    fn backlinks(&self, slot: usize, path: &Path, vault: &Vault, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let refs = vault.incoming_refs(path);
        column()
            .gap_1()
            .py_2()
            .child(small_label("Referenced in", colors.fg_muted))
            .when(refs.is_empty(), |body| {
                body.child(
                    div()
                        .text_color(colors.fg_muted)
                        .child("Nothing links here yet."),
                )
            })
            .children(
                refs.iter()
                    .map(|source| self.ref_row(slot, source, "backlink", cx)),
            )
    }
    pub(super) fn reference_input(
        &self,
        slot: usize,
        path: &Path,
        source: &gpui::Entity<TextInput>,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let text = source.read(cx).text();
        let ranges = self.vault.as_ref().unwrap().editor_references(path, text);
        let hit_ranges = ranges.clone();
        let hover_ranges = ranges.clone();
        let editor_id = source.entity_id();
        let hover_id = ElementId::View(editor_id);
        let leave_id = hover_id.clone();
        let geometry = source.clone();
        let hover_geometry = source.clone();
        let entity = source.clone();
        let scroll = self.panes[slot].scroll.clone();
        let reference_color = cx.theme().colors.fg_muted;
        let link_color = cx.theme().colors.link.opacity(0.4);
        let rule = cx.theme().underline_thickness();

        div()
            .id(("editor-input", editor_id))
            .relative()
            .on_mouse_move(
                cx.listener(move |view, event: &gpui::MouseMoveEvent, _, cx| {
                    let input = hover_geometry.read(cx);
                    let target = hover_ranges.iter().find(|mention| {
                        input
                            .bounds_for_range(mention.span.clone(), cx)
                            .iter()
                            .any(|bounds| bounds.contains(&event.position))
                    });
                    if let Some(mention) = target {
                        view.show_link_hover(
                            slot,
                            LinkHover {
                                source: hover_id.clone(),
                                target: HoverTarget::Document(mention.target.clone()),
                                range: mention.span.clone(),
                                location: event.position,
                                on_card: false,
                            },
                            cx,
                        );
                    } else {
                        view.leave_link_hover(slot, &hover_id, cx);
                    }
                }),
            )
            .on_hover(cx.listener(move |view, hovered: &bool, _, cx| {
                if !hovered {
                    view.leave_link_hover(slot, &leave_id, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    view.panes[slot].enter = None;
                    if event.modifiers.secondary(cx) {
                        let source = geometry.read(cx);
                        if let Some(mention) = hit_ranges.iter().find(|mention| {
                            source
                                .bounds_for_range(mention.span.clone(), cx)
                                .iter()
                                .any(|bounds| bounds.contains(&event.position))
                        }) {
                            cx.stop_propagation();
                            view.open_link(slot, mention.target.clone(), true, window, cx);
                        }
                    }
                }),
            )
            .child(source.clone())
            .when(!ranges.is_empty(), |field| {
                field.child(
                    canvas(
                        |_, _, _| (),
                        move |_, _, window, cx| {
                            let input = entity.read(cx);
                            let viewport = scroll.bounds();
                            let Some(field) = input.bounds(cx) else { return };
                            if field.bottom() < viewport.top() || field.top() > viewport.bottom() {
                                return;
                            }
                            let visible = (ranges.len() > 8)
                                .then(|| visible_text_range(input, field, viewport, cx));
                            for mention in ranges.iter().filter(|mention| {
                                visible.as_ref().is_none_or(|visible| {
                                    mention.span.end >= visible.start
                                        && mention.span.start <= visible.end
                                })
                            }) {
                                for bounds in input.bounds_for_range(mention.span.clone(), cx) {
                                    if bounds.bottom() >= viewport.top()
                                        && bounds.top() <= viewport.bottom()
                                    {
                                        if mention.automatic {
                                            references::paint_reference(
                                                bounds,
                                                reference_color,
                                                window,
                                            );
                                        } else {
                                            let origin = gpui::point(
                                                bounds.left(),
                                                (bounds.bottom() - px(4.)).round(),
                                            );
                                            let line = Bounds::new(
                                                origin,
                                                gpui::size(bounds.size.width, rule),
                                            );
                                            window.paint_quad(gpui::fill(line, link_color));
                                        }
                                    }
                                }
                            }
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            })
    }
}
