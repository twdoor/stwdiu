use ely_core::{
    buttons::{Button, ButtonVariant},
    primitives::IconName,
    theme::{ActiveTheme, ControlSize},
};
use gpui::{Context, Div, KeyDownEvent, Window, div, prelude::*, px};

use super::{Destination, Form, Location, Workspace};
use crate::{
    actions::Action,
    workspace::{
        documents::SidePanel,
        markdown_view::CaretReveal,
        tooltip::IconButton,
        view::{column, icon_button, row},
    },
};

impl Workspace {
    pub(in crate::workspace) fn mobile_view(&mut self, window: &Window, cx: &Context<Self>) -> Div {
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
            gpui::size(viewport.width / 2., viewport.height)
        } else {
            viewport
        };
        let resized = self.phone().viewport != pane_size;
        self.phone_mut().viewport = pane_size;
        let mut root = column()
            .key_context("Twome")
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
        if phone.loading && (!self.is_manuscript(0) || phone.cancel_scan.is_some()) {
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
        root = if self.panes[0].panel == Some(SidePanel::Chapters)
            && (self.form.is_none() || self.chapter_form().is_some())
            && self.is_manuscript(0)
        {
            let vault = self.vault.as_ref().unwrap();
            let book = self.panes[0].document().unwrap();
            root.child(self.chapter_navigator(
                0,
                &vault.chapters(book),
                vault.outlines(book),
                viewport.width.into(),
                self.can_reorder_chapters(0),
                cx,
            ))
        } else if let Some((_, form)) = self.form {
            root.child(self.mobile_form(form, window, cx))
        } else if let Some(picker) = &self.panes[1].picker {
            root.child(self.mobile_header("Split view".into(), "Open another document", cx))
                .child(self.split_picker(1, picker, self.vault.as_ref().unwrap(), cx))
        } else if self.sidebar.drawer
            && let Some(vault) = self.vault.as_ref()
        {
            root.child(self.mobile_header(
                "Project".into(),
                self.mobile_vault_name().unwrap_or_default(),
                cx,
            ))
            .child(
                self.project_sidebar(vault, &self.catalog(vault, false), false, cx)
                    .flex_1()
                    .w_full(),
            )
        } else if let Some(id) = phone.forgetting {
            let name = &phone.library.folder(id).unwrap().name;
            root.child(column().p_5().flex_1()
                .gap_4()
                .justify_center()
                .child(div().text_size(px(20.)).child(format!("Forget {name}?")))
                .child(
                    "Twome will release access to this folder. Its files will stay where they are.",
                )
                .child(
                    row()
                        .gap_3()
                        .child(Button::new("cancel", "Cancel").on_click(
                            cx.listener(|view, _, window, cx| view.mobile_back(window, cx)),
                        ))
                        .child(
                            Button::new("forget", "Forget folder")
                                .variant(ButtonVariant::Danger)
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.forget_mobile(id, window, cx)
                                })),
                        ),
                ))
        } else if let Some(path) = reference {
            let vault = self.vault.as_ref().unwrap();
            let title = vault.entries[&path].title.clone();
            let pane = || {
                column()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
            };
            let active = match &phone.library.current {
                Location::Overview { path, .. } => pane().child(self.mobile_overview(path, cx)),
                _ => self.mobile_editor(pane(), resized, window, cx),
            };
            let inactive = pane()
                .child(
                    row()
                        .h(px(64.))
                        .px_3()
                        .gap_1()
                        .flex_shrink_0()
                        .child(div().truncate().flex_1().child(title))
                        .child(
                            icon_button(
                                "close-split",
                                "Close pane",
                                IconName::X,
                                cx,
                                |view, window, cx| view.go_mobile(Destination::Split, window, cx),
                            )
                            .size(ControlSize::Lg),
                        ),
                )
                .child(
                    column()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .child(self.document(1, &path, vault, pane_size.width.into(), cx))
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
                    .gap_px()
                    .bg(colors.border)
                    .children(panes.map(|pane| pane.bg(colors.bg))),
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
                Location::Editor { .. } => self.mobile_editor(root, resized, window, cx),
            }
        };
        root.when(phone.loading, |page| {
            page.child(div().absolute().inset_0().occlude())
        })
        .children(phone.sync_error.as_ref().map(|message| {
            column()
                .px_4()
                .py_2()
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
        .children(self.link_completion_view(window, cx))
        .children(self.context_menu_view(window, cx))
        .children(self.image_preview.clone())
        .children(self.creation_picker_view(window, cx))
        .children(self.settings_picker_view(window, cx))
        .children(self.status.as_ref().map(|message| {
            div()
                .px_4()
                .py_2()
                .text_size(px(13.))
                .text_color(colors.danger)
                .child(message.clone())
        }))
    }

    fn mobile_form(&self, form: Form, window: &Window, cx: &Context<Self>) -> Div {
        if form == Form::Commands {
            return self.command_panel_view(0, window, cx);
        }
        let colors = &cx.theme().colors;
        let input = div()
            .p_3()
            .bg(colors.sunken)
            .rounded_lg()
            .border_1()
            .border_color(colors.border)
            .child(self.form_input.clone());
        let error = self
            .form_error
            .as_ref()
            .map(|message| div().text_color(colors.danger).child(message.clone()));
        if form == Form::Settings {
            let height = (f32::from(self.phone().viewport.height) - 78.).max(60.);
            return column()
                .flex_1()
                .min_h_0()
                .p_3()
                .gap_3()
                .child(
                    row()
                        .gap_2()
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
                        .child(self.settings_tabs(window, cx)),
                )
                .children(error)
                .child(self.settings_view(height, cx));
        }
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
                div().child(match form {
                    Form::NewWiki => "New wiki",
                    Form::NewCategory => "New wiki category",
                    _ => "New chapter",
                })
            };
            return column().flex_1().min_h_0().child(
                column()
                    .id("mobile-create")
                    .overflow_y_scroll()
                    .p_4()
                    .gap_3()
                    .child(
                        row()
                            .gap_2()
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
                            .child(heading),
                    )
                    .child(self.creation_body(form, true, cx)),
            );
        }
        if form.picks_document() {
            return column()
                .flex_1()
                .min_h_0()
                .p_2()
                .gap_2()
                .child(
                    row()
                        .gap_2()
                        .flex_shrink_0()
                        .child(
                            icon_button("back", "Back", IconName::ArrowLeft, cx, Self::mobile_back)
                                .size(ControlSize::Lg),
                        )
                        .child(input.flex_1().min_w_0()),
                )
                .children(error)
                .child(self.picker_results(0, form, window, cx));
        }
        let remove = matches!(form, Form::OutlineDelete(_) | Form::DeleteVaultItem { .. });
        let title: String = match form {
            Form::DeleteVaultItem { .. } => format!(
                "Move {} to trash?",
                self.pending_document
                    .as_deref()
                    .unwrap_or(std::path::Path::new(""))
                    .display()
            ),
            Form::RenameShelf(_) => "Rename shelf".into(),
            Form::CategoryDescription => "Category description".into(),
            Form::CategoryFact => "Add a default fact".into(),
            Form::ConvertExport => "Convert exported manuscript".into(),
            Form::NewFolder => "New folder".into(),
            Form::DuplicateManuscript => "Duplicate manuscript with chapters".into(),
            Form::ImageAlt => "Image description".into(),
            Form::RenameDocument => "Rename document".into(),
            Form::MoveFiles => "Move to folder".into(),
            Form::DailyGoal => "Daily word goal".into(),
            Form::OutlineAdd(None) => "Add section".into(),
            Form::OutlineAdd(Some(_)) => "Add subsection".into(),
            Form::OutlineDelete(_) => "Remove outline section?".into(),
            Form::OutlineTitle(_) => "Rename section".into(),
            Form::OutlineNote(_) => "Section note".into(),
            Form::WikiTags => "Tags".into(),
            Form::WikiAlias(None) => "Add alias".into(),
            Form::WikiAlias(Some(_)) => "Edit alias".into(),
            Form::WikiFact(None) => "Add fact".into(),
            Form::WikiFact(Some(_)) => "Edit fact".into(),
            _ => unreachable!("unsupported mobile form {form:?}"),
        };
        column().flex_1().min_h_0().child(
            column()
                .id("mobile-form")
                .overflow_y_scroll()
                .p_5()
                .gap_4()
                .child(div().text_size(px(20.)).child(title))
                .when_else(
                    remove || form == Form::ConvertExport,
                    |page| page.child(if form == Form::ConvertExport {
                        "Replace the compiled export with links to the original chapters. The numbered export files stay on disk."
                    } else if matches!(form, Form::DeleteVaultItem {..}) {
                        "Twome will move this item and its contents into the vault’s .twome/trash folder."
                    } else { crate::workspace::outline_view::REMOVE_SECTION }),
                    |page| page.child(input),
                )
                .when(form == Form::MoveFiles, |page| page.child(self.folder_choices(cx)))
                .when(form == Form::DailyGoal, |page| {
                    page.child(
                        div()
                            .text_color(colors.fg_muted)
                            .child("Leave blank to clear the goal."),
                    )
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
                            Button::new(
                                "save-field",
                                if remove {
                                    "Remove"
                                } else if form == Form::ConvertExport {
                                    "Convert"
                                } else if form.creation() {
                                    "Create"
                                } else {
                                    "Save"
                                },
                            )
                            .size(ControlSize::Lg)
                            .variant(if remove {
                                ButtonVariant::Danger
                            } else {
                                ButtonVariant::Primary
                            })
                            .on_click(
                                cx.listener(|view, _, window, cx| view.submit_form(window, cx)),
                            ),
                        ),
                ),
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
        } else {
            self.panes[0].writing_input()
        };
        let focused = input.filter(|field| field.read(cx).focus().is_focused(window));
        if key.key == "escape" {
            if self.form.is_some() {
                self.mobile_back(window, cx);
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
            input.update(cx, |input, cx| input.insert(text, cx));
            cx.stop_propagation();
        }
    }

    pub(super) fn mobile_header(
        &self,
        title: String,
        subtitle: impl Into<gpui::SharedString>,
        cx: &Context<Self>,
    ) -> Div {
        let back = if self.phone().library.current.id() == Some(0) {
            IconName::Library
        } else {
            IconName::ArrowLeft
        };
        row()
            .h(px(64.))
            .flex_shrink_0()
            .px_2()
            .gap_1()
            .child(icon_button("back", "Back", back, cx, Self::mobile_back).size(ControlSize::Lg))
            .when(self.mobile_split(), |bar| {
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
                    .child(div().truncate().child(title))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(cx.theme().colors.fg_muted)
                            .child(subtitle.into()),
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

    fn mobile_editor(&self, root: Div, resized: bool, window: &Window, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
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
        let status = if self.status.is_some() || phone.sync_error.is_some() {
            "Check storage"
        } else if self.dirty(0, cx) || phone.saving {
            "Saving…"
        } else if phone.working.is_some() {
            "Saved to vault"
        } else {
            "Saved on this device"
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
            .child(Self::mobile_search_button(cx))
            .when(phone.working.is_some(), |bar| {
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
        // A landscape keyboard can leave as little as 130 dp for the app.
        // Share one row so the writer can still see the caret and nearby lines.
        let (root, tools) = if compact {
            let bar = row()
                .bg(colors.surface)
                .border_t_1()
                .border_color(colors.border)
                .flex_shrink_0()
                .pr_2()
                .child(self.writing_bar(true, cx).flex_1().min_w_0())
                .child(controls);
            (root, Some(bar))
        } else {
            (
                root.child(header.child(controls)),
                focused.then(|| self.writing_bar(false, cx)),
            )
        };
        root.child(
            column()
                .id("document")
                .relative()
                .flex_1()
                .min_h_0()
                .bg(colors.sunken)
                .on_click(cx.listener(|view, event: &gpui::ClickEvent, window, cx| {
                    if event.click_count() >= 2 {
                        view.phone_mut().edit_tools = true;
                    }
                    view.focus_pane(0, window, cx);
                }))
                .child(self.document(0, document, vault, phone.viewport.width.into(), cx))
                .child(self.selection_layer(editor, cx)),
        )
        .when(!focused || !compact && !phone.edit_tools, |page| {
            page.children(self.chapter_navigation(cx))
        })
        .children(tools)
    }
}
