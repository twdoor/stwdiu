use contwr::theme::corner_radius;
use contwr::controls::Field;
use contwr::layout::column;
use contwr::layout::icon;
use contwr::layout::panel_message;
use contwr::layout::row;
use contwr::layout::small_label;
use super::{
    Form, Workspace,
    view::{button, icon_button},
};
use crate::{
    actions::Action,
    config::keybinds::{Keybinds, shortcut,
    },
};
use anyhow::Result;
use contwr::controls::{Button, ButtonVariant, ScrollArea};
use contwr::icons::IconName;
use contwr::theme::{ActiveTheme, ControlSize};
use gpui::{Context, Div, Keystroke, MouseButton, ScrollHandle, SharedString, Window, div, prelude::*, px};

#[derive(Default)]
pub(super) struct ShortcutSettings {
    pub scroll: ScrollHandle,
    edit: Option<Edit>,
    error: Option<String>,
}

enum Edit {
    Record {
        action: Action,
        old: Option<String>,
        candidate: Option<String>,
    },
    Reset,
}

impl Workspace {
    pub(super) fn update_keybinds(&mut self, result: Result<Keybinds>, cx: &mut Context<Self>) {
        let error = match result {
            Ok(keys) => {
                if keys != self.keybinds {
                    self.keybinds = keys;
                    if self.shortcuts.edit.take().is_some() {
                        self.shortcuts.error =
                            Some("Shortcuts changed on disk. Choose the action again.".into());
                    }
                    cx.notify();
                }
                None
            }
            Err(error) => Some(format!("{error:#}")),
        };
        if error != self.binding_error {
            self.binding_error = error;
            cx.notify();
        }
    }

    fn set_shortcut_edit(
        &mut self,
        edit: Option<Edit>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shortcuts.edit = edit;
        self.shortcuts.error = None;
        let focus = if self.shortcuts.edit.is_some() {
            &self.focus
        } else {
            self.form_input.read(cx).focus()
        };
        window.focus(&focus.clone(), cx);
        cx.notify();
    }

    pub(super) fn cancel_shortcut_edit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !matches!(self.form, Some((_, Form::Settings))) || self.shortcuts.edit.is_none() {
            return false;
        }
        self.set_shortcut_edit(None, window, cx);
        true
    }

    fn save_shortcut(&mut self, remove: bool, window: &mut Window, cx: &mut Context<Self>) {
        let updated = match &self.shortcuts.edit {
            Some(Edit::Reset) => Keybinds::default(),
            Some(Edit::Record {
                action,
                old,
                candidate,
            }) => {
                let new = if remove {
                    None
                } else {
                    let Some(key) = candidate else {
                        return;
                    };
                    if self.keybinds.get(key) == Some(action) {
                        return;
                    }
                    Some((key.clone(), action.clone()))
                };
                self.keybinds.edit(old.as_deref(), new)
            }
            None => return,
        };
        match self.keybinds.save(&self.config_dir, &updated) {
            Ok(()) => {
                self.keybinds = updated;
                self.binding_error = None;
                self.set_shortcut_edit(None, window, cx);
            }
            Err(error) => {
                self.shortcuts.error = Some(format!("{error:#}"));
                cx.notify();
            }
        }
    }

    // Recording must run before the palette, application shortcuts, and input bindings.
    pub(super) fn record_shortcut(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !matches!(self.form, Some((_, Form::Settings))) || self.shortcuts.edit.is_none() {
            return false;
        }
        let m = key.modifiers;
        if !m.control && !m.alt && !m.platform && !m.function {
            match key.key.as_str() {
                "escape" | "tab" => return false,
                "enter" if !m.shift && self.focus.is_focused(window) => {
                    self.save_shortcut(false, window, cx);
                    return true;
                }
                "enter" | "space" if !self.focus.is_focused(window) => return false,
                _ => {}
            }
        }
        if let Some(Edit::Record { candidate, .. }) = &mut self.shortcuts.edit {
            match shortcut(key) {
                Ok(key) => {
                    *candidate = Some(key);
                    self.shortcuts.error = None;
                }
                Err(error) => {
                    *candidate = None;
                    self.shortcuts.error = Some(error.to_string());
                }
            }
            cx.notify();
        }
        true
    }

    fn shortcut_controls(&self, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let Some(edit) = &self.shortcuts.edit else {
            return row()
                .gap_2()
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .debug_selector(|| "shortcut-search".into())
                        .child(Field::new(&self.form_input).clearable()),
                )
                .child(
                    div()
                        .debug_selector(|| "reset-shortcuts".into())
                        .child(button(
                            "reset-shortcuts",
                            "Reset all",
                            IconName::RotateCcw,
                            cx,
                            |view, window, cx| {
                                view.set_shortcut_edit(Some(Edit::Reset), window, cx);
                            },
                        )),
                );
        };
        let (title, subtitle, button_label, remove, enabled) = match edit {
            Edit::Reset => (
                "Reset all shortcuts?".into(),
                "Your custom shortcuts will be removed.".into(),
                "Reset all",
                false,
                true,
            ),
            Edit::Record {
                action,
                old,
                candidate,
            } => {
                let owner = candidate.as_deref().and_then(|key| self.keybinds.get(key));
                let title = self.action_label(action);
                let subtitle = match (candidate, owner) {
                    (Some(key), Some(current)) if current == action => {
                        format!("{key} is already assigned here")
                    }
                    (Some(key), Some(current)) => {
                        format!("{key} is assigned to {}", self.action_label(current))
                    }
                    (Some(key), None) => key.clone(),
                    (None, _) => old.as_ref().map_or_else(
                        || "Press a shortcut".into(),
                        |key| format!("Press a shortcut to replace {key}"),
                    ),
                };
                (
                    title,
                    subtitle,
                    if owner.is_some() && owner != Some(action) {
                        "Reassign"
                    } else {
                        "Save"
                    },
                    old.is_some(),
                    candidate.is_some() && owner != Some(action),
                )
            }
        };
        row()
            .flex_wrap()
            .gap_1()
            .p_2()
            .bg(colors.surface)
            .rounded(corner_radius(cx))
            .child(
                column()
                    .flex_1()
                    .flex_basis(px(160.))
                    .min_w_0()
                    .gap_1()
                    .child(small_label(title, colors.fg))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.fg_muted)
                            .child(subtitle),
                    ),
            )
            .when(remove, |bar| {
                bar.child(
                    div()
                        .debug_selector(|| "remove-shortcut".into())
                        .child(button(
                            "remove-shortcut",
                            "Remove",
                            IconName::Trash,
                            cx,
                            |view, window, cx| view.save_shortcut(true, window, cx),
                        )),
                )
            })
            .child(
                Button::new("cancel-shortcut", "Cancel")
                    .size(ControlSize::Sm)
                    .variant(ButtonVariant::Ghost)
                    .on_click(
                        cx.listener(|view, _, window, cx| view.set_shortcut_edit(None, window, cx)),
                    ),
            )
            .child(
                div().debug_selector(|| "save-shortcut".into()).child(
                    Button::new("save-shortcut", button_label)
                        .variant(ButtonVariant::Primary)
                        .size(ControlSize::Sm)
                        .disabled(!enabled)
                        .on_click(
                            cx.listener(|view, _, window, cx| {
                                view.save_shortcut(false, window, cx)
                            }),
                        ),
                ),
            )
    }

    pub(super) fn shortcuts_view(&self, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let query = self.form_input.read(cx).text().trim().to_lowercase();
        let mut group = None;
        let mut rows = column().pr_3().pb_2().gap_1();
        for action in self.actions() {
            let label = self.action_label(&action);
            let owner = match &action {
                Action::PluginCommand(id) => self
                    .plugins
                    .command(id)
                    .map(|(p, _)| p.name.as_str()),
                Action::PluginView(id) => self
                    .plugins
                    .view(id)
                    .map(|(p, _)| p.name.as_str()),
                _ => None,
            };
            let name = action.name();
            let keys = self.keybinds.for_action(&action);
            if !action.matches_topic(&query)
                && !label.to_lowercase().contains(&query)
                && !name.contains(&query)
                && !owner.is_some_and(|o| o.to_lowercase().contains(&query))
                && !action.group().to_lowercase().contains(&query)
                && !self
                    .keybinds
                    .for_action(&action)
                    .any(|key| key.to_lowercase().contains(&query))
            {
                continue;
            }
            if group != Some(action.group()) {
                rows = rows.child(
                    div()
                        .pt_2()
                        .pb_1()
                        .child(small_label(action.group(), colors.accent)),
                );
                group = Some(action.group());
            }
            let mut bindings = row().flex_wrap().justify_end().gap_1().min_w_0().flex_1();
            for key in keys {
                let key = key.to_owned();
                let id = format!("shortcut/{key}");
                let target = action.clone();
                bindings = bindings.child(
                    div()
                        .debug_selector(move || id.clone())
                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                        })
                        .child(
                            Button::new(format!("shortcut/{key}"), key.clone())
                                .variant(ButtonVariant::Subtle)
                                .size(ControlSize::Sm)
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    cx.stop_propagation();
                                    view.set_shortcut_edit(
                                        Some(Edit::Record {
                                            action: target.clone(),
                                            old: Some(key.clone()),
                                            candidate: None,
                                        }),
                                        window,
                                        cx,
                                    )
                                })),
                        ),
                );
            }
            let id = format!("add-shortcut/{name}");
            let selected = matches!(
                &self.shortcuts.edit,
                Some(Edit::Record { action: editing, .. }) if *editing == action
            );
            let title_col = column()
                .max_w(px(185.))
                .min_w_0()
                .child(div().text_size(px(13.)).truncate().child(label.clone()))
                .when_some(owner, |col, plugin_name| {
                    col.child(
                        div()
                            .text_size(px(11.5))
                            .text_color(colors.fg_muted)
                            .truncate()
                            .child(plugin_name.to_owned()),
                    )
                });
            let row_id = SharedString::from(format!("shortcut-row/{name}"));
            let row_selector = row_id.clone();
            let row_action = action.clone();
            rows = rows.child(
                row()
                    .id(row_id)
                    .debug_selector(move || row_selector.to_string())
                    .cursor_pointer()
                    .gap_2()
                    .py_1()
                    .px_1()
                    .rounded(corner_radius(cx))
                    .when(selected, |row| row.bg(colors.active))
                    .when(!selected, |row| row.hover(|style| style.bg(colors.hover)))
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.set_shortcut_edit(
                            Some(Edit::Record {
                                action: row_action.clone(),
                                old: None,
                                candidate: None,
                            }),
                            window,
                            cx,
                        );
                    }))
                    .child(icon(action.icon(), colors.fg_muted))
                    .child(title_col)
                    .child(bindings)
                    .child(
                        div()
                            .debug_selector(move || id.clone())
                            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                            })
                            .child(icon_button(
                                format!("add-shortcut/{name}"),
                                format!("Add shortcut for {label}"),
                                IconName::Plus,
                                cx,
                                move |view, window, cx| {
                                    cx.stop_propagation();
                                    view.set_shortcut_edit(
                                        Some(Edit::Record {
                                            action: action.clone(),
                                            old: None,
                                            candidate: None,
                                        }),
                                        window,
                                        cx,
                                    )
                                },
                            )),
                    ),
            );
        }
        if group.is_none() {
            rows = rows.child(
                div()
                    .py_4()
                    .text_color(colors.fg_muted)
                    .child("No matching actions or shortcuts"),
            );
        }
        let error = self
            .shortcuts
            .error
            .as_ref()
            .or(self.binding_error.as_ref());
        column()
            .min_h_0()
            .gap_2()
            .child(self.shortcut_controls(cx).flex_shrink_0())
            .when_some(error, |body, message| {
                body.child(panel_message(
                    "shortcut-error",
                    div()
                        .text_size(px(12.))
                        .text_color(colors.danger)
                        .child(message.clone()),
                ))
            })
            .child(
                ScrollArea::new("shortcut-actions")
                    .track_scroll(&self.shortcuts.scroll)
                    .vertical()
                    .shadows()
                    .min_h_0()
                    .child(rows),
            )
    }
}
