use contwr::surfaces::{Reveal, scroll_edges};
use contwr::overlays::Tooltip;
use contwr::layout::column;
use contwr::layout::icon;
use contwr::layout::row;
use contwr::controls::ScrollArea;
use contwr::icons::IconName;
use contwr::theme::ActiveTheme;
use gpui::{
    App, ClickEvent, Context, Div, Entity, FontWeight, MouseButton, ScrollHandle, SharedString,
    Window, div, prelude::*, px,
};

use std::path::{Path, PathBuf};

use super::{
    Form, Page, Workspace,
    home::{Catalog, Collection, CollectionId},
    view::{display_name, icon_button},
};
use crate::vault::Vault;
use contwr::theme::{Elevation, corner_radius};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum VaultDragKind {
    Document,
    Image,
    WikiFolder,
    Moodboard,
    Kanban,
}

#[derive(Clone, Debug)]
pub(super) struct VaultItemDrag {
    pub path: PathBuf,
    pub title: String,
    pub kind: VaultDragKind,
    pub glyph: IconName,
}

pub(super) struct VaultItemDragView {
    title: String,
    glyph: IconName,
    bg: gpui::Hsla,
    border: gpui::Hsla,
    fg: gpui::Hsla,
    accent: gpui::Hsla,
    radius: gpui::Rems,
}

impl gpui::Render for VaultItemDragView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        row()
            .gap_1p5()
            .px_2p5()
            .py_1()
            .rounded(self.radius)
            .bg(self.bg)
            .border_1()
            .border_color(self.border)
            .text_color(self.fg)
            .text_size(px(12.))
            .shadow(cx.theme().elevation(Elevation::Floating))
            .child(icon(self.glyph, self.accent))
            .child(self.title.clone())
    }
}

pub(super) fn vault_drag_preview(drag: &VaultItemDrag, cx: &mut App) -> Entity<VaultItemDragView> {
    let title = drag.title.clone();
    let glyph = drag.glyph;
    cx.new(move |cx| VaultItemDragView {
        title,
        glyph,
        bg: cx.theme().colors.surface,
        border: cx.theme().colors.accent,
        fg: cx.theme().colors.fg,
        accent: cx.theme().colors.accent,
        radius: corner_radius(cx),
    })
}

#[derive(Default)]
pub(super) struct Sidebar {
    hidden: bool,
    pub drawer: bool,
    pub reveal: Reveal,
    scroll: ScrollHandle,
    collapsed: Vec<CollectionId>,
    tools_collapsed: bool,
}

impl Sidebar {
    pub fn reset(&mut self) {
        self.drawer = false;
        self.reveal = Default::default();
        self.scroll = ScrollHandle::new();
        self.collapsed.clear();
        self.tools_collapsed = false;
    }

    pub fn visible(&self, compact: bool) -> bool {
        if compact { self.drawer } else { !self.hidden }
    }
}

impl Workspace {
    pub(super) fn compact_sidebar(&self, width: f32) -> bool {
        self.tools.writing
            || self
                .visible_slots()
                .any(|slot| self.wiki_context(slot).is_some())
            || width - self.appearance.layout.sidebar_width
                < if self.show_split() { 1040. } else { 620. }
    }

    pub(super) fn toggle_sidebar(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.compact_sidebar(window.viewport_size().width.into()) {
            self.sidebar.drawer = !self.sidebar.drawer;
            if self.sidebar.drawer {
                for pane in &mut self.panes {
                    pane.panel = None;
                    pane.manuscript_panel = Default::default();
                }
            }
        } else {
            self.sidebar.hidden = !self.sidebar.hidden;
        }
        cx.notify();
    }

    pub(super) fn project_sidebar(
        &self,
        vault: &Vault,
        catalog: &Catalog,
        drawer: bool,
        cx: &Context<Self>,
    ) -> Div {
        let colors = &cx.theme().colors;
        let slot = self.active;
        let home = self.panes[slot].page == Page::Home && self.panes[slot].picker.is_none();
        column()
            .debug_selector(|| "project-sidebar".into())
            .w(px(self.appearance.layout.sidebar_width))
            .max_w_full()
            .when(!drawer, |sidebar| sidebar.flex_shrink_0())
            .when(drawer, |sidebar| sidebar.pb_2())
            .min_h_0()
            .pr_3()
            .pt_2()
            .gap_1()
            .children(
                [
                    ("project-home", "Overview", IconName::House, home),
                    ("project-files", "Files", IconName::FolderOpen, false),
                ]
                .map(|(id, label, glyph, active)| {
                    row()
                        .id(id)
                        .debug_selector(move || id.into())
                        .role(gpui::Role::Button)
                        .tab_index(0)
                        .h(px(34.))
                        .flex_shrink_0()
                        .gap_3()
                        .px_3()
                        .rounded(corner_radius(cx))
                        .cursor_pointer()
                        .when(active, |r| r.bg(colors.active).text_color(colors.accent))
                        .hover(|style| style.bg(colors.hover))
                        .focus_visible(|style| style.bg(colors.active))
                        .child(icon(
                            glyph,
                            if active {
                                colors.accent
                            } else {
                                colors.fg_muted
                            },
                        ))
                        .child(label)
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.sidebar.drawer = false;
                            if id == "project-files" {
                                view.show_form(slot, Form::Files, window, cx);
                            } else {
                                view.navigate(slot, Page::Home, window, cx);
                            }
                        }))
                }),
            )
            .child(
                column()
                    .relative()
                    .mt_3()
                    .when(!drawer, |area| area.flex_1())
                    .min_h_0()
                    .child(
                        ScrollArea::new("project-scroll")
                            .vertical()
                            .track_scroll(&self.sidebar.scroll)
                            .when(!drawer, |scroll| scroll.flex_1())
                            .min_h_0()
                            .child(
                                column()
                                    .gap_3()
                                    .pb_4()
                                    .children(catalog.collections.iter().enumerate().map(
                                        |(i, collection)| {
                                            self.project_group(i, vault, collection, cx)
                                        },
                                    ))
                                    .children(self.plugin_views_sidebar_group(cx)),
                            ),
                    )
                    .child(scroll_edges(&self.sidebar.scroll, colors.bg).right(px(8.))),
            )
    }

    fn project_group(
        &self,
        index: usize,
        vault: &Vault,
        group: &Collection,
        cx: &Context<Self>,
    ) -> Div {
        const LIMIT: usize = 10;
        let colors = &cx.theme().colors;
        let slot = self.active;
        let id = group.id.clone();
        let collapsed = self.sidebar.collapsed.contains(&id);
        let form = group.form;
        let new_label = match form {
            Form::New(key) => self.templates.get(key).action_label("New"),
            Form::NewMoodboard => "New moodboard".to_owned(),
            Form::NewKanban => "New kanban".to_owned(),
            _ => "New wiki".to_owned(),
        };
        let wiki = self.wiki_context(slot).map(|(_, root)| root);
        let active = &self.panes[slot].page;
        let count = group.paths.len();
        let mut section = column().gap_0p5().child(
            row()
                .gap_1()
                .child(
                    row()
                        .id(("project-group", index))
                        .role(gpui::Role::Button)
                        .tab_index(0)
                        .min_w_0()
                        .flex_1()
                        .gap_1()
                        .h(px(28.))
                        .px_1()
                        .cursor_pointer()
                        .rounded(corner_radius(cx))
                        .text_color(colors.fg_muted)
                        .text_size(px(12.))
                        .hover(|style| style.bg(colors.hover).text_color(colors.fg))
                        .focus_visible(|style| style.bg(colors.active))
                        .child(icon(
                            if collapsed {
                                IconName::ChevronRight
                            } else {
                                IconName::ChevronDown
                            },
                            colors.fg_muted,
                        ))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(group.label.to_owned()),
                        )
                        .child(div().pl_1().child(count.to_string()))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if collapsed {
                                view.sidebar.collapsed.retain(|other| other != &id);
                            } else {
                                view.sidebar.collapsed.push(id.clone());
                            }
                            cx.notify();
                        })),
                )
                .child(icon_button(
                    ("project-add", index),
                    new_label,
                    IconName::Plus,
                    cx,
                    move |view, window, cx| {
                        view.sidebar.drawer = false;
                        view.show_form(slot, form, window, cx);
                    },
                )),
        );
        if collapsed {
            return section;
        }
        for path in group.paths.iter().take(LIMIT) {
            let page = group.page(path);
            let (label, selected) = match &page {
                Page::Wiki(root) => (display_name(root), wiki.as_ref() == Some(root)),
                Page::Moodboard(manifest) => {
                    let title = vault.moodboards.get(manifest).map_or_else(
                        || display_name(manifest.parent().unwrap_or(manifest)),
                        |(board, _)| {
                            if board.title.trim().is_empty() {
                                display_name(manifest.parent().unwrap_or(manifest))
                            } else {
                                board.title.clone()
                            }
                        },
                    );
                    (title, active == &page)
                }
                Page::Kanban(manifest) => {
                    let title = vault.kanbans.get(manifest).map_or_else(
                        || display_name(manifest.parent().unwrap_or(manifest)),
                        |(board, _)| {
                            if board.title.trim().is_empty() {
                                display_name(manifest.parent().unwrap_or(manifest))
                            } else {
                                board.title.clone()
                            }
                        },
                    );
                    (title, active == &page)
                }
                _ => (vault.entries[*path].title.clone(), active == &page),
            };
            let context = page.clone();
            let selector = format!("project-item/{}", crate::vault::portable_path(path));
            let drag_kind = match &page {
                Page::Wiki(_) => Some(VaultDragKind::WikiFolder),
                Page::Moodboard(_) => Some(VaultDragKind::Moodboard),
                Page::Kanban(_) => Some(VaultDragKind::Kanban),
                Page::Document(_) => Some(VaultDragKind::Document),
                _ => None,
            };
            let drag_payload = drag_kind.map(|kind| VaultItemDrag {
                path: (*path).clone(),
                title: label.clone(),
                kind,
                glyph: group.glyph(),
            });
            section = section.child(
                row()
                    .id(SharedString::from(selector.clone()))
                    .debug_selector(move || selector)
                    .role(gpui::Role::Button)
                    .tab_index(0)
                    .tooltip(Tooltip::text(path.display().to_string()))
                    .gap_2()
                    .h(px(32.))
                    .pl_5()
                    .pr_2()
                    .rounded(corner_radius(cx))
                    .cursor_pointer()
                    .when(selected, |r| r.bg(colors.active).text_color(colors.accent))
                    .hover(|style| style.bg(colors.hover))
                    .focus_visible(|style| style.bg(colors.active))
                    .when_some(drag_payload, |r, payload| {
                        r.on_drag(payload, |drag, _, _, cx| vault_drag_preview(drag, cx))
                    })
                    .child(icon(
                        group.glyph(),
                        if selected {
                            colors.accent
                        } else {
                            colors.fg_muted
                        },
                    ))
                    .child(div().min_w_0().truncate().child(label))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |view, event, window, cx| {
                            let actions = match &context {
                                Page::Wiki(root) => Self::wiki_context_actions(slot, root),
                                Page::Document(path) => view.document_context_actions(slot, path),
                                Page::Moodboard(path) | Page::Kanban(path) => {
                                    let folder = path.parent().unwrap_or(Path::new(""));
                                    vec![Self::delete_folder_action(slot, folder)]
                                }
                                Page::Home | Page::Export(_) | Page::PluginView { .. } => return,
                            };
                            view.show_context_actions(event, window, actions, cx);
                        }),
                    )
                    .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                        view.sidebar.drawer = false;
                        view.open_project_page(
                            slot,
                            page.clone(),
                            event.modifiers().secondary(cx),
                            window,
                            cx,
                        );
                    })),
            );
        }
        if count > LIMIT {
            let id = group.id.clone();
            section = section.child(
                div()
                    .id(("project-all", index))
                    .role(gpui::Role::Button)
                    .tab_index(0)
                    .cursor_pointer()
                    .pl_5()
                    .py_1()
                    .text_size(px(12.))
                    .text_color(colors.accent)
                    .hover(|style| style.underline())
                    .focus_visible(|style| style.underline())
                    .child(format!("View all {count}"))
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.sidebar.drawer = false;
                        view.panes[slot].home_category = Some(id.clone());
                        view.navigate(slot, Page::Home, window, cx);
                        view.panes[slot].scroll.set_offset(Default::default());
                    })),
            );
        }
        section
    }

    fn plugin_views_sidebar_group(&self, cx: &Context<Self>) -> Option<Div> {
        let views: Vec<_> = self.plugins.page_views().collect();
        if views.is_empty() {
            return None;
        }
        let colors = &cx.theme().colors;
        let slot = self.active;
        let active = &self.panes[slot].page;
        let active_doc_view = self.panes[slot]
            .document()
            .and_then(|path| self.document_plugin_view(path))
            .map(|view| view.full_id.as_str());
        let collapsed = self.sidebar.tools_collapsed;
        let mut section = column().gap_0p5().child(
            row()
                .id("project-tools-toggle")
                .debug_selector(|| "project-tools-toggle".into())
                .role(gpui::Role::Button)
                .tab_index(0)
                .h(px(28.))
                .px_1()
                .gap_1()
                .cursor_pointer()
                .rounded(corner_radius(cx))
                .text_color(colors.fg_muted)
                .text_size(px(12.))
                .hover(|style| style.bg(colors.hover).text_color(colors.fg))
                .focus_visible(|style| style.bg(colors.active))
                .child(icon(
                    if collapsed {
                        IconName::ChevronRight
                    } else {
                        IconName::ChevronDown
                    },
                    colors.fg_muted,
                ))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Tools"),
                )
                .child(div().pl_1().child(views.len().to_string()))
                .on_click(cx.listener(|view, _, _, cx| {
                    view.sidebar.tools_collapsed = !view.sidebar.tools_collapsed;
                    cx.notify();
                })),
        );
        if collapsed {
            return Some(section);
        }
        for view_def in views {
            let page = Page::PluginView {
                plugin_id: view_def.plugin_id.clone(),
                view_id: view_def.id.clone(),
            };
            let selected = active == &page || active_doc_view == Some(view_def.full_id.as_str());
            let glyph = contwr::icons::resolve_icon(view_def.icon.as_deref(), IconName::Puzzle);
            let selector = format!("project-plugin-view/{}", view_def.full_id);
            let full_id = view_def.full_id.clone();
            let tip = if view_def.description.is_empty() {
                view_def.plugin_name.clone()
            } else {
                format!("{} — {}", view_def.plugin_name, view_def.description)
            };
            section = section.child(
                row()
                    .id(SharedString::from(selector.clone()))
                    .debug_selector(move || selector)
                    .role(gpui::Role::Button)
                    .tab_index(0)
                    .tooltip(Tooltip::text(tip))
                    .gap_2()
                    .h(px(32.))
                    .pl_5()
                    .pr_2()
                    .rounded(corner_radius(cx))
                    .cursor_pointer()
                    .when(selected, |r| r.bg(colors.active).text_color(colors.accent))
                    .hover(|style| style.bg(colors.hover))
                    .focus_visible(|style| style.bg(colors.active))
                    .child(icon(
                        glyph,
                        if selected {
                            colors.accent
                        } else {
                            colors.fg_muted
                        },
                    ))
                    .child(div().min_w_0().truncate().child(view_def.name.clone()))
                    .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                        view.sidebar.drawer = false;
                        view.open_plugin_view(
                            slot,
                            &full_id,
                            event.modifiers().secondary(cx),
                            window,
                            cx,
                        );
                    })),
            );
        }
        Some(section)
    }

    pub(super) fn open_project_page(
        &mut self,
        slot: usize,
        page: Page,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let beside = beside && self.can_split;
        if let Page::Document(path) = page {
            self.open_link(slot, path, beside, window, cx);
        } else if self.mobile.is_some() {
            self.navigate_mobile(page, window, cx);
        } else if beside && self.flush_inline(cx) {
            self.split = true;
            self.navigate(1 - slot, page, window, cx);
        } else if !beside {
            self.navigate(slot, page, window, cx);
        }
    }
}
