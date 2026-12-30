use contwr::surfaces::page_radius;
use contwr::controls::IconButton;
use contwr::controls::Field;
use contwr::layout::column;
use contwr::surfaces::pane_surface;
use contwr::layout::panel_message;
use contwr::surfaces::paper;
use contwr::layout::row;
use contwr::controls::{Button, ButtonVariant};
use contwr::icons::IconName;
use contwr::theme::{ActiveTheme, ControlSize};
use gpui::{App, Context, Div, KeyDownEvent, Window, div, prelude::*, px};

use super::{Destination, Form, Location, Workspace};
use crate::{
    actions::Action,
    workspace::{
        documents::SidePanel,
        markdown_view::CaretReveal,
        view::icon_button,
    },
};

pub(super) const MOBILE_INSET: f32 = 10.;

pub(super) fn mobile_sheet(content: impl IntoElement, cx: &App) -> Div {
    pane_surface(
        paper(cx),
        column()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .rounded(page_radius(cx))
            .overflow_hidden()
            .child(content),
        0.,
        cx,
    )
    .w_full()
}

pub(in crate::workspace) const MOBILE_HEADER_HEIGHT: f32 = 54.;

pub(super) fn mobile_dock() -> Div {
    column().flex_shrink_0().w_full()
}

/// Frames a mobile reading/writing page whose top and optional bottom bars
/// retract smoothly without moving or reflowing the document underneath.
pub(super) fn mobile_auto_hide_page(
    header: Div,
    content: impl IntoElement,
    footer: Option<(f32, Div)>,
    amount: f32,
    cx: &App,
) -> Div {
    let top_inset = px(MOBILE_HEADER_HEIGHT) * amount;
    let footer_height = footer.as_ref().map_or(0., |(h, _)| *h);
    let bottom_inset = px(footer_height) * amount;
    let sheet = div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(paper(cx).top(top_inset).bottom(bottom_inset))
        .child(
            div()
                .absolute()
                .top(top_inset)
                .bottom(bottom_inset)
                .left_0()
                .right_0()
                .rounded(page_radius(cx))
                .overflow_hidden()
                .child(
                    column()
                        .absolute()
                        .top(-top_inset)
                        .bottom(-bottom_inset)
                        .left_0()
                        .right_0()
                        .child(content),
                ),
        );
    sheet.when(amount > 0.01, |page| {
        page.child(
            column()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(top_inset)
                .overflow_hidden()
                .opacity(amount)
                .child(header),
        )
        .children(footer.map(|(_, bar)| {
            column()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .h(bottom_inset)
                .overflow_hidden()
                .opacity(amount)
                .child(bar)
        }))
    })
}

impl Workspace {
    pub(in crate::workspace) fn mobile_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        self.phone().touch_drag.begin_frame();
        self.prepare_mobile_tools(window, cx);
        if self.phone().export_open
            && let Some(state) = &mut self.panes[0].export
        {
            let catalog = self.export_fonts.clone();
            state.ensure_layout(catalog.as_deref(), cx);
        }
        let colors = &cx.theme().colors;
        let insets = window.insets().effective();
        let viewport = gpui::size(
            window.viewport_size().width - insets.left - insets.right,
            window.viewport_size().height - insets.top - insets.bottom,
        );
        let reference = self.panes[1]
            .document()
            .filter(|path| {
                self.mobile_split()
                    && crate::workspace::view::split_fits(window)
                    && self.form.is_none()
                    && !self.sidebar.drawer
                    && !self.phone().links_open
                    && self.panes[0].panel.is_none()
                    && self.panes[1].picker.is_none()
                    && self
                        .vault
                        .as_ref()
                        .is_some_and(|vault| vault.entries.contains_key(*path))
            })
            .map(std::path::Path::to_owned);
        let pane_size = if reference.is_some() {
            gpui::size(
                (viewport.width - px(MOBILE_INSET)).max(px(120.)) / 2.,
                viewport.height,
            )
        } else {
            viewport
        };
        let resized = self.phone().viewport != pane_size;
        self.phone_mut().viewport = pane_size;
        let mut root = column()
            .key_context("Stwdiu")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::dispatch_shortcut))
            .on_key_down(cx.listener(Self::mobile_key))
            .size_full()
            .pt(insets.top)
            .pb(insets.bottom)
            .pl(insets.left)
            .pr(insets.right)
            .bg(colors.bg)
            .font_family(self.interface_font.clone())
            .text_color(colors.fg)
            .text_size(px(15.));
        self.can_split = self.phone().indexed && self.panes[0].document().is_some();
        let phone = self.phone();
        let keep_visible = self.is_manuscript(0)
            || matches!(
                phone.library.current,
                Location::Moodboard { .. } | Location::Kanban { .. }
            );
        if phone.loading && (!keep_visible || phone.cancel_scan.is_some()) {
            return root
                .justify_center()
                .items_center()
                .text_color(colors.fg_muted)
                .gap_3()
                .child("Opening…")
                .when(phone.cancel_scan.is_some(), |page| {
                    page.child(
                        Button::new("cancel-links", "Stop loading")
                            .size(ControlSize::Lg)
                            .on_click(
                                cx.listener(|view, _, window, cx| view.mobile_back(window, cx)),
                            ),
                    )
                });
        }
        if self.form.is_none()
            && !phone.export_open
            && !self.panes[0]
                .editor()
                .is_some_and(|editor| editor.input.read(cx).focus().is_focused(window))
        {
            #[cfg(any(target_os = "linux", target_os = "android"))]
            {
                root = root.children(self.mobile_update_banner(cx));
            }
            root = root.children(self.vault_trust_banner(true, cx));
        }
        root = if self.panes[0].panel == Some(SidePanel::Chapters)
            && (self.form.is_none() || self.chapter_form().is_some())
            && self.is_manuscript(0)
        {
            let vault = self.vault.as_ref().unwrap();
            let book = self.panes[0].document().unwrap();
            root.child(mobile_sheet(
                self.chapter_navigator(
                    0,
                    &vault.chapters(book),
                    vault.outlines(book),
                    pane_size.width.into(),
                    self.can_reorder_chapters(0),
                    cx,
                ),
                cx,
            ))
        } else if phone.export_open && self.panes[0].export.is_some() {
            let title = self.panes[0]
                .export
                .as_ref()
                .map(|s| format!("Export · {}", s.document.title))
                .unwrap_or_else(|| "Export".into());
            let header = self
                .mobile_header(title, "Print preview & export", cx)
                .children(self.export_header_controls(0, cx));
            root.child(header).child(mobile_sheet(
                self.export_page(0, f32::from(pane_size.width), cx),
                cx,
            ))
        } else if let Some((_, form)) = self.form {
            root.child(self.mobile_form(form, cx))
        } else if let Some(picker) = &self.panes[1].picker {
            root.child(self.mobile_header("Split view".into(), "Open another document", cx))
                .child(mobile_sheet(
                    self.split_picker(1, picker, self.vault.as_ref().unwrap(), cx),
                    cx,
                ))
        } else if self.sidebar.drawer
            && let Some(vault) = self.vault.as_ref()
        {
            root.child(self.mobile_header(
                "Project".into(),
                self.mobile_vault_name().unwrap_or_default(),
                cx,
            ))
            .child(mobile_sheet(
                self.project_sidebar(vault, &self.catalog(vault, false), false, cx)
                    .flex_1()
                    .w_full()
                    .pl_3(),
                cx,
            ))
        } else if let Some(id) = phone.forgetting {
            let folder = phone.library.folder(id).unwrap();
            let name = &folder.name;
            let local = folder.is_local();
            let heading = if local {
                format!("Delete {name}?")
            } else {
                format!("Forget {name}?")
            };
            let explanation = if local {
                "Stwdiu will permanently delete this on-device vault and its files."
            } else {
                "Stwdiu will release access to this folder. Its files will stay where they are."
            };
            let confirm_label = if local {
                "Delete vault"
            } else {
                "Forget folder"
            };
            root.child(mobile_sheet(
                column()
                    .p_5()
                    .flex_1()
                    .gap_4()
                    .justify_center()
                    .child(div().text_size(px(20.)).child(heading))
                    .child(explanation)
                    .child(
                        row()
                            .gap_3()
                            .child(Button::new("cancel", "Cancel").on_click(
                                cx.listener(|view, _, window, cx| view.mobile_back(window, cx)),
                            ))
                            .child(
                                Button::new("forget", confirm_label)
                                    .variant(ButtonVariant::Danger)
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        view.forget_mobile(id, window, cx)
                                    })),
                            ),
                    ),
                cx,
            ))
        } else if let Some(path) = reference {
            let vault = self.vault.as_ref().unwrap();
            let title = vault.entries[&path].title.clone();
            let split_pane = |content: Div| {
                pane_surface(
                    paper(cx),
                    column()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .h_full()
                        .rounded(page_radius(cx))
                        .overflow_hidden()
                        .child(content),
                    0.,
                    cx,
                )
                .h_full()
            };
            let active = split_pane(match &phone.library.current {
                Location::Overview { path, .. } => self.mobile_overview_inner(path, true, cx),
                _ => self.mobile_editor(column().flex_1().min_h_0(), resized, true, window, cx),
            });
            let inactive = split_pane(
                column()
                    .flex_1()
                    .min_h_0()
                    .child(
                        row()
                            .h(px(52.))
                            .px_3()
                            .gap_1()
                            .flex_shrink_0()
                            .child(
                                div()
                                    .truncate()
                                    .flex_1()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(colors.fg_muted)
                                    .child(title),
                            )
                            .child(
                                icon_button(
                                    "close-split",
                                    "Close pane",
                                    IconName::X,
                                    cx,
                                    |view, window, cx| {
                                        view.go_mobile(Destination::Split, window, cx)
                                    },
                                )
                                .size(ControlSize::Lg),
                            ),
                    )
                    .child(
                        column()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(if let Some(view) = self.document_plugin_view(&path) {
                                self.render_plugin_page(1, &view.plugin_id, &view.id, cx)
                            } else {
                                self.document(1, &path, vault, pane_size.width.into(), cx)
                            })
                            .child(
                                div()
                                    .id("other-pane")
                                    .debug_selector(|| "mobile-other-pane".into())
                                    .absolute()
                                    .inset_0()
                                    .block_mouse_except_scroll()
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.go_mobile(Destination::Swap, window, cx)
                                    })),
                            ),
                    ),
            );
            let panes = if phone.active_right {
                [inactive, active]
            } else {
                [active, inactive]
            };
            root.child(
                row()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .gap(px(MOBILE_INSET))
                    .children(panes),
            )
        } else {
            match &phone.library.current {
                Location::Library => root.child(self.library_page(cx)),
                Location::Home { id } => root.child(self.mobile_home(*id, cx)),
                Location::Folder { id, path } => root.child(self.folder_page(*id, path, cx)),
                Location::Overview { path, .. } => root.child(self.mobile_overview(path, cx)),
                Location::Editor { path, .. } if phone.links_open => {
                    root.child(self.mobile_links(path, cx))
                }
                Location::Editor { .. } => self.mobile_editor(root, resized, false, window, cx),
                Location::Moodboard { path, .. } => {
                    root.child(self.mobile_moodboard_page(path, cx))
                }
                Location::Kanban { path, .. } => root.child(self.mobile_kanban_page(path, cx)),
                Location::PluginView {
                    plugin_id, view_id, ..
                } => {
                    let (title, sub) = self
                        .plugins
                        .view_by_parts(plugin_id, view_id)
                        .map(|(p, v)| (v.name.clone(), p.name.clone()))
                        .unwrap_or_else(|| (view_id.clone(), plugin_id.clone()));
                    let header = self
                        .mobile_header(title, sub, cx)
                        .child(Self::mobile_search_button(cx));
                    let body = self.render_plugin_page(0, plugin_id, view_id, cx);
                    root.child(header).child(mobile_sheet(body, cx))
                }
            }
        };
        root.when(phone.loading, |page| {
            page.child(div().absolute().inset_0().occlude())
        })
        .children(phone.boards.error.as_ref().map(|message| {
            mobile_dock()
                .px_3()
                .py_2()
                .gap_1()
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(colors.danger)
                        .child(format!("Board changes still unsaved. {message}")),
                )
                .child(
                    row()
                        .gap_2()
                        .child(Button::new("retry-board", "Retry").primary().on_click(
                            cx.listener(|view, _, _, cx| view.write_next_board_patch(cx)),
                        ))
                        .child(
                            Button::new("recover-boards", "Keep a private copy").on_click(
                                cx.listener(|view, _, window, cx| view.recover_boards(window, cx)),
                            ),
                        ),
                )
        }))
        .children(phone.sync_error.as_ref().map(|message| {
            mobile_dock()
                .px_4()
                .py_3()
                .gap_2()
                .text_size(px(13.))
                .child(div().text_color(colors.danger).child(message.clone()))
                .child(
                    row()
                        .gap_2()
                        .child(Button::new("retry", "Retry").on_click(cx.listener(
                            |view, _, _, cx| {
                                if view.flush(cx) && !view.phone().saving {
                                    view.sync_mobile(cx);
                                }
                            },
                        )))
                        .child(
                            Button::new("recover", "Keep a private copy")
                                .primary()
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.recover_mobile(window, cx)
                                })),
                        ),
                )
        }))
        .when(self.tools.writing && self.tools.amount < 0.5, |page| {
            page.child(
                div()
                    .id("mobile-reveal-bars")
                    .debug_selector(|| "mobile-reveal-bars".into())
                    .absolute()
                    .top(insets.top)
                    .left(insets.left)
                    .right(insets.right)
                    .h(px(36.))
                    .block_mouse_except_scroll()
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.set_tools_visible(true, cx);
                        cx.stop_propagation();
                    })),
            )
        })
        // Keep the template canvas mounted behind the picker so its zoom,
        // selection and undo history survive while the keyboard is open.
        .when_some(phone.board_picker.as_ref(), |page, picker| {
            if let (Some(vault), Some(path)) = (&self.vault, self.panes[0].document()) {
                page.child(
                    self.board_picker_view(picker, vault, path, cx)
                        .absolute()
                        .inset_0()
                        .pt(insets.top)
                        .pb(insets.bottom)
                        .pl(insets.left)
                        .pr(insets.right)
                        .bg(colors.bg)
                        .occlude(),
                )
            } else {
                page
            }
        })
        .children(self.link_completion_view(window, cx))
        .children(self.hover_preview(window, cx))
        .children(self.context_menu_view(window, cx))
        .children(self.image_preview.clone())
        .children(self.creation_picker_view(window, cx))
        .children(self.settings_picker_view(window, cx))
        .child(self.touch_drag_layer(window, cx))
        .children(self.status.as_ref().map(|message| {
            div()
                .px_4()
                .py_2()
                .text_size(px(13.))
                .text_color(colors.danger)
                .child(message.clone())
        }))
    }

    fn mobile_form(&self, form: Form, cx: &Context<Self>) -> Div {
        if form == Form::Commands {
            return mobile_sheet(self.command_panel_view(0, cx), cx);
        }
        if form == Form::VaultSearch {
            return mobile_sheet(self.vault_search_view(0, cx), cx);
        }
        let colors = &cx.theme().colors;
        let input = div().child(Field::new(&self.form_input).large());
        let error = self
            .form_error
            .as_ref()
            .map(|message| div().text_color(colors.danger).child(message.clone()));
        if form == Form::Settings {
            return column()
                .flex_1()
                .min_h_0()
                .child(
                    row()
                        .min_h(px(MOBILE_HEADER_HEIGHT))
                        .px(px(MOBILE_INSET))
                        .gap_2()
                        .flex_shrink_0()
                        .child(
                            icon_button(
                                "close-settings",
                                "Close settings",
                                IconName::ArrowLeft,
                                cx,
                                Self::mobile_back,
                            )
                            .size(ControlSize::Lg),
                        )
                        .child(self.settings_tabs(cx)),
                )
                .child(mobile_sheet(
                    column()
                        .flex_1()
                        .min_h_0()
                        .p_3()
                        .gap_3()
                        .children(error.map(|message| panel_message("settings-error", message)))
                        .child(self.settings_view(cx)),
                    cx,
                ));
        }
        let spec = self.form_spec(0, form);
        if matches!(
            form,
            Form::New(_)
                | Form::NewChapter
                | Form::NewOutlineChapter(_)
                | Form::NewCategory
                | Form::NewWiki
        ) {
            let heading = if let Form::New(key) = form {
                self.creation_heading(key, cx)
            } else {
                div()
                    .text_size(px(18.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(spec.title)
            };
            return column()
                .flex_1()
                .min_h_0()
                .child(
                    row()
                        .h(px(54.))
                        .px(px(MOBILE_INSET))
                        .gap_2()
                        .flex_shrink_0()
                        .child(
                            icon_button("back", "Back", IconName::ArrowLeft, cx, Self::mobile_back)
                                .size(ControlSize::Lg),
                        )
                        .child(heading),
                )
                .child(mobile_sheet(
                    column()
                        .id("mobile-create")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .p_4()
                        .gap_3()
                        .child(self.creation_body(form, true, cx)),
                    cx,
                ));
        }
        if form.picks_document() {
            return mobile_sheet(
                column()
                    .flex_1()
                    .min_h_0()
                    .p_3()
                    .gap_2()
                    .child(
                        row()
                            .gap_2()
                            .flex_shrink_0()
                            .child(
                                icon_button(
                                    "back",
                                    "Back",
                                    IconName::ArrowLeft,
                                    cx,
                                    Self::mobile_back,
                                )
                                .size(ControlSize::Lg),
                            )
                            .child(input.flex_1().min_w_0()),
                    )
                    .children(error)
                    .child(self.picker_results(0, form, cx)),
                cx,
            );
        }
        mobile_sheet(
            column()
                .id("mobile-form")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_5()
                .gap_4()
                .child(
                    div()
                        .text_size(px(20.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(spec.title),
                )
                .when_else(
                    spec.confirm_only,
                    |page| page.children(spec.description.clone()),
                    |page| {
                        page.child(input).children(
                            spec.description
                                .as_ref()
                                .map(|text| div().text_color(colors.fg_muted).child(text.clone())),
                        )
                    },
                )
                .when(form == Form::MoveFiles, |page| {
                    page.child(self.folder_choices(cx))
                })
                .children(error)
                .child(
                    row()
                        .gap_3()
                        .child(
                            Button::new("cancel", "Cancel")
                                .size(ControlSize::Lg)
                                .on_click(
                                    cx.listener(|view, _, window, cx| view.mobile_back(window, cx)),
                                ),
                        )
                        .child(
                            Button::new("save-field", spec.submit_label)
                                .size(ControlSize::Lg)
                                .variant(if spec.danger {
                                    ButtonVariant::Danger
                                } else {
                                    ButtonVariant::Primary
                                })
                                .on_click(
                                    cx.listener(|view, _, window, cx| view.submit_form(window, cx)),
                                ),
                        ),
                ),
            cx,
        )
    }

    fn mobile_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if self.phone().loading {
            if key.key == "escape" && self.phone().cancel_scan.is_some() {
                self.mobile_back(window, cx);
                cx.stop_propagation();
            }
            return;
        }
        let input = if let Some(picker) = &self.panes[1].picker {
            Some(&picker.input)
        } else if let Some(picker) = &self.phone().board_picker {
            Some(&picker.list.input)
        } else if let Some(picker) = &self.creation_fields.picker {
            Some(&picker.query)
        } else if let Some(initial) = self
            .creation_fields
            .initial
            .as_ref()
            .filter(|input| input.read(cx).focus().is_focused(window))
        {
            Some(initial)
        } else if self.form.is_some() {
            Some(&self.form_input)
        } else if let Some(bar) = &self.find_bar {
            if bar.query_input.read(cx).focus().is_focused(window) {
                Some(&bar.query_input)
            } else if bar.replace_input.read(cx).focus().is_focused(window) {
                Some(&bar.replace_input)
            } else {
                self.panes[0].writing_input()
            }
        } else {
            self.panes[0].writing_input()
        };
        let focused = input
            .filter(|field| field.read(cx).focus().is_focused(window))
            .cloned();
        if key.key == "escape" {
            if self.form.is_some() || self.phone().board_picker.is_some() {
                self.mobile_back(window, cx);
            } else if self.close_find_bar(window, cx) {
                // Closed in-document find bar and returned focus to editor.
            } else if focused.is_some() {
                self.finish_editing(window, cx);
            } else if self.phone().library.current != Location::Library
                || self.phone().forgetting.is_some()
            {
                self.mobile_back(window, cx);
            } else {
                return;
            }
            cx.stop_propagation();
        } else if !key.modifiers.control
            && !key.modifiers.platform
            && !key.modifiers.alt
            && let Some(text) = key.key_char.as_deref()
            && !text.chars().any(|ch| ch.is_control() && ch != '\n')
            && let Some(input) = focused
        {
            // gpui-mobile sends hardware keys as key events only.
            input.update(cx, |input, cx| input.insert(text, window, cx));
            cx.stop_propagation();
        }
    }

    pub(super) fn mobile_header(
        &self,
        title: String,
        subtitle: impl Into<gpui::SharedString>,
        cx: &Context<Self>,
    ) -> Div {
        let colors = &cx.theme().colors;
        let split = self.mobile_split();
        let subtitle = if self.phone().boards.error.is_some() {
            "Unsaved changes".into()
        } else if self.board_save_pending() {
            "Saving…".into()
        } else {
            subtitle.into()
        };
        row()
            .h(px(54.))
            .flex_shrink_0()
            .px(px(MOBILE_INSET))
            .gap_1()
            .child(
                icon_button("back", "Back", IconName::ArrowLeft, cx, Self::mobile_back)
                    .size(ControlSize::Lg),
            )
            .when(split, |bar| {
                bar.child(
                    icon_button(
                        "swap",
                        "Switch panes",
                        IconName::Repeat,
                        cx,
                        |view, window, cx| view.go_mobile(Destination::Swap, window, cx),
                    )
                    .size(ControlSize::Lg),
                )
            })
            .child(
                column()
                    .pl_1()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .when(split, |name| name.text_color(colors.accent))
                            .child(title),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(colors.fg_muted)
                            .child(subtitle),
                    ),
            )
    }

    pub(super) fn mobile_search_button(cx: &Context<Self>) -> IconButton {
        icon_button(
            "commands",
            "Command panel",
            IconName::Search,
            cx,
            Self::find_mobile,
        )
        .size(ControlSize::Lg)
    }

    fn mobile_editor(
        &self,
        root: Div,
        resized: bool,
        in_split: bool,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let phone = self.phone();
        let (Some(vault), Some(editor)) = (&self.vault, self.panes[0].editor()) else {
            return root
                .child(icon_button(
                    "back",
                    "Library",
                    IconName::Library,
                    cx,
                    Self::mobile_back,
                ))
                .child("Unable to open the document");
        };
        let focused = editor.input.read(cx).focus().is_focused(window);
        if resized && focused {
            editor.reveal.set(Some(CaretReveal::KeepVisible));
        }
        let save_label = if self.status.is_some() || phone.sync_error.is_some() {
            "Check storage"
        } else if self.dirty(0, cx) || phone.saving {
            "Saving…"
        } else if phone.working.is_some() {
            "Saved to vault"
        } else {
            "Saved on this device"
        };
        if let Some(view) = self.document_plugin_view(&editor.path) {
            let header = self.mobile_header(vault.entries[&editor.path].title.clone(), save_label, cx);
            let surface = self.render_plugin_page(0, &view.plugin_id, &view.id, cx);
            let body = if in_split {
                surface
            } else {
                mobile_sheet(surface, cx).into_any_element()
            };
            return root.child(header).child(body);
        }
        let status = if save_label == "Check storage" {
            save_label.to_owned()
        } else {
            let body = &editor.input.read(cx).text()[self.mobile_body_start(cx)..];
            let words = crate::workspace::activity::writing_words(body);
            if words > 0 {
                format!(
                    "{save_label} · {words} {}",
                    if words == 1 { "word" } else { "words" }
                )
            } else {
                save_label.to_owned()
            }
        };
        let document = self.panes[0].document().unwrap();
        let title = document
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let compact = self.mobile_compact() && focused;
        let header = self.mobile_header(title, status, cx);
        let controls = row()
            .flex_shrink_0()
            .gap_1()
            .when(!compact, |bar| {
                let panels: Vec<_> = self.plugins.panel_views().collect();
                if panels.is_empty() {
                    return bar;
                }
                if panels.len() == 1 {
                    let panel = panels[0];
                    let id = panel.full_id.clone();
                    let selector = format!("mobile-panel/{id}");
                    let glyph = contwr::icons::resolve_icon(
                        panel.icon.as_deref(),
                        IconName::Puzzle,
                    );
                    let active = matches!(
                        &self.panes[0].panel,
                        Some(SidePanel::Plugin(pid, vid))
                            if *pid == panel.plugin_id && *vid == panel.id
                    );
                    return bar.child(div().flex_none().debug_selector(move || selector).child(
                        icon_button(
                            gpui::SharedString::from(format!("mobile-{id}")),
                            panel.name.clone(),
                            glyph,
                            cx,
                            move |view, window, cx| {
                                view.open_plugin_view(0, &id, false, window, cx)
                            },
                        )
                        .selected(active)
                        .size(ControlSize::Lg),
                    ));
                }
                let max_panel_width = (self.phone().viewport.width - px(240.)).max(px(92.)).min(px(140.));
                bar.child(
                    row()
                        .id("mobile-plugin-panels")
                        .gap_0p5()
                        .max_w(max_panel_width)
                        .overflow_x_scroll()
                        .children(panels.into_iter().map(|panel| {
                            let id = panel.full_id.clone();
                            let selector = format!("mobile-panel/{id}");
                            let glyph = contwr::icons::resolve_icon(
                                panel.icon.as_deref(),
                                IconName::Puzzle,
                            );
                            let active = matches!(
                                &self.panes[0].panel,
                                Some(SidePanel::Plugin(pid, vid))
                                    if *pid == panel.plugin_id && *vid == panel.id
                            );
                            div().flex_none().debug_selector(move || selector).child(
                                icon_button(
                                    gpui::SharedString::from(format!("mobile-{id}")),
                                    panel.name.clone(),
                                    glyph,
                                    cx,
                                    move |view, window, cx| {
                                        view.open_plugin_view(0, &id, false, window, cx)
                                    },
                                )
                                .selected(active)
                                .size(ControlSize::Lg),
                            )
                        })),
                )
            })
            .child(Self::mobile_search_button(cx))
            .when(self.vault.is_some(), |bar| {
                bar.child(
                    icon_button("links", "Links", IconName::Link, cx, |view, window, cx| {
                        view.go_mobile(Destination::Links, window, cx);
                    })
                    .size(ControlSize::Lg),
                )
            })
            .child(
                icon_button("undo", "Undo", IconName::Undo2, cx, |view, window, cx| {
                    view.run_action(0, Action::Undo, window, cx);
                })
                .size(ControlSize::Lg),
            )
            .child(
                icon_button("redo", "Redo", IconName::Redo2, cx, |view, window, cx| {
                    view.run_action(0, Action::Redo, window, cx);
                })
                .size(ControlSize::Lg),
            )
            .child(
                if focused {
                    icon_button(
                        "done",
                        "Save and hide keyboard",
                        IconName::Check,
                        cx,
                        Self::finish_editing,
                    )
                } else {
                    icon_button(
                        "edit",
                        "Edit document",
                        IconName::Pencil,
                        cx,
                        |view, window, cx| {
                            view.focus_pane(0, window, cx);
                        },
                    )
                }
                .size(ControlSize::Lg),
            );
        let document_body = column()
            .id("document")
            .relative()
            .flex_1()
            .min_h_0()
            .on_click(cx.listener(|view, event: &gpui::ClickEvent, window, cx| {
                if event.click_count() >= 2 {
                    view.phone_mut().edit_tools = true;
                }
                view.focus_pane(0, window, cx);
            }))
            .child(self.document(0, document, vault, phone.viewport.width.into(), cx))
            .child(self.selection_layer(editor, cx))
            .children(self.find_bar_view(0, cx));
        // A landscape keyboard can leave as little as 130 dp for the app.
        // Share one row so the writer can still see the caret and nearby lines.
        if compact {
            let bar = row()
                .flex_shrink_0()
                .pr_2()
                .child(self.writing_bar(true, in_split, cx).flex_1().min_w_0())
                .child(controls);
            let panel = if in_split {
                document_body.into_any_element()
            } else {
                mobile_sheet(document_body, cx).into_any_element()
            };
            return root.child(panel).child(bar);
        }
        let header = header.child(controls);
        let spellcheck_bar = focused.then(|| self.mobile_spellcheck_bar(cx)).flatten();
        let tools = focused.then(|| self.writing_bar(false, in_split, cx));
        let chapter_bar = (!focused || !phone.edit_tools)
            .then(|| self.chapter_navigation(in_split, cx))
            .flatten();
        if let Some(SidePanel::Plugin(plugin, panel)) = &self.panes[0].panel {
            let height = (phone.viewport.height * 0.48).min(px(328.));
            return root
                .child(header)
                .child(
                    column()
                        .h(height)
                        .min_h_0()
                        .child(self.render_plugin_side_panel(0, plugin, panel, cx)),
                )
                .child(mobile_sheet(document_body, cx))
                .children(chapter_bar)
                .children(spellcheck_bar)
                .children(tools);
        }
        if in_split {
            return root
                .child(header)
                .child(document_body)
                .children(chapter_bar)
                .children(spellcheck_bar)
                .children(tools);
        }
        root.child(mobile_auto_hide_page(
            header,
            document_body,
            chapter_bar.map(|bar| (48., bar)),
            self.tools.amount,
            cx,
        ))
        .children(spellcheck_bar)
        .children(tools)
    }
}
