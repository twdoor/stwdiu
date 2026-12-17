use super::{
    Form, Workspace,
    tooltip::IconButton,
    view::{column, row, small_label},
};
use crate::config::{self, Preference, corner_radius};
use ely_core::{
    buttons::{Button, ButtonVariant},
    forms::{Slider, Switch, hex},
    layout::ScrollArea,
    primitives::IconName,
    theme::{ActiveTheme, ControlSize},
};
use gpui::{Context, Div, Window, div, prelude::*, px};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    #[default]
    Writing,
    Appearance,
    Shortcuts,
    #[cfg(any(target_os = "linux", target_os = "android"))]
    Updates,
}

impl Workspace {
    pub(super) fn open_settings_tab(
        &mut self,
        tab: Tab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = if tab == Tab::Shortcuts && !self.platform().hardware_keyboard {
            Tab::Writing
        } else {
            tab
        };
        if !matches!(self.form, Some((_, Form::Settings))) {
            self.show_form(self.active, Form::Settings, window, cx);
        }
        if !matches!(self.form, Some((_, Form::Settings))) || self.settings_tab == tab {
            return;
        }
        self.settings_tab = tab;
        self.settings_picker = None;
        self.shortcuts = Default::default();
        self.form_error = None;
        let search = tab == Tab::Shortcuts;
        self.form_input.update(cx, |field, cx| {
            field.set_text("", cx);
            field.set_placeholder(
                if search {
                    "Search actions or shortcuts"
                } else {
                    "Search fonts"
                },
                cx,
            );
        });
        let focus = if search {
            self.form_input.read(cx).focus().clone()
        } else {
            self.focus.clone()
        };
        window.focus(&focus, cx);
        cx.notify();
    }

    pub(super) fn settings_tabs(&self, window: &Window, cx: &Context<Self>) -> Div {
        let width = f32::from(window.viewport_size().width);
        let has_keyboard = self.platform().hardware_keyboard;
        let active_tab = if self.settings_tab == Tab::Shortcuts && !has_keyboard {
            Tab::Writing
        } else {
            self.settings_tab
        };
        let mut tabs = vec![
            (
                "settings-writing",
                "Writing",
                IconName::PenLine,
                Tab::Writing,
            ),
            (
                "settings-appearance",
                "Appearance",
                IconName::Palette,
                Tab::Appearance,
            ),
        ];
        if has_keyboard {
            tabs.push((
                "settings-shortcuts",
                "Shortcuts",
                IconName::Keyboard,
                Tab::Shortcuts,
            ));
        }
        #[cfg(any(target_os = "linux", target_os = "android"))]
        tabs.push((
            "settings-updates",
            "Updates",
            IconName::Download,
            Tab::Updates,
        ));
        row().gap_1().children(tabs.into_iter().map(|(id, label, glyph, tab)| {
            let selected = active_tab == tab;
            let root = div().debug_selector(move || id.into());
            if width < 490. || (label == "Updates" && width < 630.) {
                root.child(
                    IconButton::new(id, glyph)
                        .tooltip(label)
                        .size(ControlSize::Md)
                        .selected(selected)
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.open_settings_tab(tab, window, cx)
                        })),
                )
            } else {
                let mut button = Button::new(id, label).size(ControlSize::Md);
                if width >= 570. {
                    button = button.icon(glyph);
                }
                root.child(
                    button
                        .variant(if selected {
                            ButtonVariant::Subtle
                        } else {
                            ButtonVariant::Ghost
                        })
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.open_settings_tab(tab, window, cx)
                        })),
                )
            }
        }))
    }

    pub(super) fn settings_view(&self, max_height: f32, cx: &Context<Self>) -> Div {
        let tab = if self.settings_tab == Tab::Shortcuts && !self.platform().hardware_keyboard {
            Tab::Writing
        } else {
            self.settings_tab
        };
        let (id, settings) = match tab {
            Tab::Writing => ("writing-settings", self.writing_settings(cx)),
            Tab::Appearance => ("appearance-settings", self.appearance_settings(cx)),
            Tab::Shortcuts => return self.shortcuts_view(max_height, cx),
            #[cfg(any(target_os = "linux", target_os = "android"))]
            Tab::Updates => ("update-settings", self.update_settings(cx)),
        };
        column().child(
            ScrollArea::new(id)
                .vertical()
                .shadows()
                .max_h(px(max_height))
                .child(settings.pr_3().pb_2()),
        )
    }

    fn writing_settings(&self, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let typography = &self.appearance.typography;
        let layout = &self.appearance.layout;
        column()
            .gap_4()
            .child(
                row()
                    .justify_between()
                    .gap_2()
                    .child(Preference::Font.label())
                    .child(
                        div()
                            .w(px(224.))
                            .min_w_0()
                            .child(self.settings_trigger(Preference::Font, cx)),
                    ),
            )
            .child(
                column()
                    .debug_selector(|| "writing-sample".into())
                    .rounded(corner_radius(cx))
                    .bg(colors.sunken)
                    .px_4()
                    .h(px((typography.line_height * 2. + 24.).max(92.)))
                    .flex_none()
                    .justify_center()
                    .overflow_hidden()
                    .font_family(cx.theme().font_family.clone())
                    .text_size(px(typography.writing_size))
                    .line_height(px(typography.line_height))
                    .child(div().truncate().child("The last train came at dusk."))
                    .child(div().truncate().child("Its windows held the sky.")),
            )
            .child(
                column()
                    .gap_2()
                    .child(self.setting_slider(
                        Preference::Size,
                        typography.writing_size,
                        12.,
                        32.,
                        1.,
                        cx,
                    ))
                    .child(self.setting_slider(
                        Preference::Leading,
                        typography.line_height,
                        typography.writing_size,
                        56.,
                        1.,
                        cx,
                    ))
                    .child(self.setting_slider(
                        Preference::Measure,
                        layout.writing_width,
                        340.,
                        1100.,
                        10.,
                        cx,
                    )),
            )
            .child(
                column()
                    .gap_3()
                    .child(small_label("While writing", colors.accent))
                    .child(self.setting_switch(
                        "auto-pairs",
                        Preference::AutoPairs,
                        layout.auto_pairs,
                        cx,
                    ))
                    .child(self.setting_switch(
                        "smart-typography",
                        Preference::SmartTypography,
                        layout.smart_typography,
                        cx,
                    ))
                    .child(self.setting_switch(
                        "typewriter-mode",
                        Preference::TypewriterMode,
                        layout.typewriter_mode,
                        cx,
                    ))
                    .child(self.setting_switch(
                        "focus-mode",
                        Preference::FocusMode,
                        layout.focus_mode,
                        cx,
                    ))
                    .child(self.setting_switch(
                        "writing-hints",
                        Preference::WritingHints,
                        layout.writing_hints,
                        cx,
                    ))
                    .child(self.setting_switch(
                        "spellcheck",
                        Preference::Spellcheck,
                        layout.spellcheck,
                        cx,
                    ))
                    .when(layout.spellcheck, |group| {
                        let missing = self.missing_spellcheck_download();
                        let downloading = self.spellcheck_downloading.clone();
                        let download_error = self.spellcheck_download_error.clone();
                        let for_vault = self.vault_spellcheck_language.is_some();
                        group
                            .child(
                                row()
                                    .justify_between()
                                    .gap_2()
                                    .child(Preference::SpellcheckLanguage.label())
                                    .child(
                                        div()
                                            .w(px(224.))
                                            .min_w_0()
                                            .child(self.settings_trigger(
                                                Preference::SpellcheckLanguage,
                                                cx,
                                            )),
                                    ),
                            )
                            .when(self.vault.is_some(), |group| {
                                group.child(
                                    row()
                                        .justify_between()
                                        .gap_2()
                                        .child(Preference::VaultSpellcheckLanguage.label())
                                        .child(
                                            div()
                                                .w(px(224.))
                                                .min_w_0()
                                                .child(self.settings_trigger(
                                                    Preference::VaultSpellcheckLanguage,
                                                    cx,
                                                )),
                                        ),
                                )
                            })
                            .when_some(downloading, |group, code| {
                                group.child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(colors.fg_muted)
                                        .child(format!(
                                            "Downloading {} dictionary…",
                                            crate::spellcheck::language_label(&code)
                                        )),
                                )
                            })
                            .when_some(download_error, |group, error| {
                                group.child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(colors.danger)
                                        .child(error),
                                )
                            })
                            .when(self.spellcheck_downloading.is_none(), |group| {
                                if let Some(entry) = missing {
                                    let code = entry.code;
                                    let label = format!(
                                        "Download {} dictionary",
                                        crate::spellcheck::language_label(code)
                                    );
                                    group.child(
                                        Button::new("download-missing-dictionary", label)
                                            .icon(IconName::Download)
                                            .size(ControlSize::Sm)
                                            .variant(ButtonVariant::Subtle)
                                            .on_click(cx.listener(move |view, _, _, cx| {
                                                view.download_and_select_dictionary(
                                                    code, for_vault, cx,
                                                );
                                            })),
                                    )
                                } else if self.dictionaries.is_empty() {
                                    group.child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(colors.fg_muted)
                                            .child(
                                                "Pick a language above to download a Hunspell dictionary, or drop .aff and .dic files into your dictionaries folder.",
                                            ),
                                    )
                                } else {
                                    group
                                }
                            })
                    }),
            )
            .when(self.platform().import_templates, |settings| {
                settings.child(column().gap_2()
                    .child(small_label("Local templates", colors.accent))
                    .children(self.templates.local().map(|(_, template)| {
                        div().child(template.name().to_owned())
                    }))
                    .child(div().text_color(colors.fg_muted)
                        .child("Choose a folder with plugin.toml and starter.md. Importing the same ID again updates the local copy."))
                    .child(Button::new("import-template", "Import template folder")
                        .icon(IconName::FolderOpen)
                        .on_click(cx.listener(|view, _, window, cx| view.import_mobile_template(window, cx)))))
            })
    }

    fn appearance_settings(&self, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let layout = &self.appearance.layout;
        column()
            .gap_4()
            .child(
                row()
                    .justify_between()
                    .child(small_label("Base theme", colors.fg))
                    .child(
                        row()
                            .gap_1()
                            .children([("Dark", true), ("Light", false)].map(|(label, dark)| {
                                Button::new(label, label)
                                    .icon(if dark { IconName::Moon } else { IconName::Sun })
                                    .size(ControlSize::Md)
                                    .variant(if self.appearance.is_dark() == dark {
                                        ButtonVariant::Subtle
                                    } else {
                                        ButtonVariant::Ghost
                                    })
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        match config::write_preset(&view.config_dir, dark) {
                                            Ok(appearance) => {
                                                view.form_error = None;
                                                view.update_theme(Ok(appearance), cx);
                                                cx.notify();
                                            }
                                            Err(error) => view.set_status(error, cx),
                                        }
                                    }))
                            })),
                    ),
            )
            .child(
                column()
                    .gap_2()
                    .child(self.setting_slider(
                        Preference::Sidebar,
                        layout.sidebar_width,
                        160.,
                        350.,
                        5.,
                        cx,
                    ))
                    .child(self.setting_slider(
                        Preference::CornerRadius,
                        layout.corner_radius,
                        0.,
                        config::MAX_CORNER_RADIUS,
                        1.,
                        cx,
                    ))
                    .child(self.setting_switch(
                        "reduce-motion",
                        Preference::ReduceMotion,
                        layout.reduce_motion,
                        cx,
                    )),
            )
            .child(
                column()
                    .gap_2()
                    .child(small_label("Palette", colors.accent))
                    .child(div().grid().grid_cols(2).gap_x_5().gap_y_1().children(
                        Preference::PALETTE.map(|preference| self.palette_setting(preference, cx)),
                    ))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.fg_muted)
                            .child("Included theme files can override these preferences."),
                    ),
            )
    }

    fn setting_switch(
        &self,
        id: &'static str,
        preference: Preference,
        on: bool,
        cx: &Context<Self>,
    ) -> Div {
        let workspace = cx.weak_entity();
        div()
            .debug_selector(move || format!("settings-{id}"))
            .child(
                Switch::new(id, on)
                    .label(preference.label())
                    .on_change(move |on, _, cx| {
                        let _ = workspace.update(cx, |view, cx| {
                            view.save_preference(preference, &on.to_string(), cx)
                        });
                    }),
            )
    }

    fn setting_slider(
        &self,
        preference: Preference,
        value: f32,
        min: f32,
        max: f32,
        step: f64,
        cx: &Context<Self>,
    ) -> Div {
        let colors = &cx.theme().colors;
        let workspace = cx.weak_entity();
        let label = preference.label();
        let slider = Slider::new(label, f64::from(value))
            .label(label)
            .range(f64::from(min), f64::from(max))
            .step(step)
            .on_change(move |value, _, cx| {
                let _ = workspace.update(cx, |view, cx| {
                    view.save_preference(preference, &value.to_string(), cx);
                });
            });
        row().justify_between().gap_2().child(label).child(
            row()
                .gap_3()
                .child(
                    div()
                        .debug_selector(move || format!("settings-slider-{label}"))
                        .w(px(175.))
                        .child(slider),
                )
                .child(
                    div()
                        .w(px(66.))
                        .text_right()
                        .text_color(colors.fg_muted)
                        .child(format!("{value} px")),
                ),
        )
    }
    fn palette_setting(&self, preference: Preference, cx: &Context<Self>) -> Div {
        let color = self.appearance.palette_color(preference);
        row()
            .justify_between()
            .gap_1()
            .min_w_0()
            .text_size(px(13.))
            .debug_selector(move || format!("settings-color-{}", preference.label()))
            .child(div().min_w_0().truncate().child(preference.label()))
            .child(
                row()
                    .gap_2()
                    .child(
                        div()
                            .text_color(cx.theme().colors.fg_muted)
                            .text_size(px(12.))
                            .child(hex(color.to_rgb())),
                    )
                    .child(self.settings_trigger(preference, cx)),
            )
    }

    pub(super) fn save_preference(
        &mut self,
        preference: Preference,
        value: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        match config::write_preference(&self.config_dir, preference, value) {
            Ok(appearance) => {
                self.form_error = None;
                self.update_theme(Ok(appearance), cx);
                cx.notify();
                true
            }
            Err(error) => {
                self.set_status(error, cx);
                false
            }
        }
    }
}
