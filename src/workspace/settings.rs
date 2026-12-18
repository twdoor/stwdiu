use super::{
    DictionaryTarget, Form, Workspace, responsive,
    tooltip::IconButton,
    view::{Field, column, icon, row, small_label},
};
use crate::{
    config::{self, Preference, corner_radius},
    plugins::{PluginSource, SettingKind, SettingValue, ViewPlacement, ui::resolve_icon},
};
use ely_core::{
    buttons::{Button, ButtonVariant},
    forms::{Slider, Switch, TextInput, hex},
    layout::ScrollArea,
    primitives::IconName,
    theme::{ActiveTheme, ControlSize, IconSize, TextSize},
};
use gpui::{
    ClickEvent, Context, Div, FontWeight, SharedString, Window, div, prelude::*, px, relative, rems,
};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    #[default]
    Writing,
    Appearance,
    Shortcuts,
    Plugins,
    #[cfg(any(target_os = "linux", target_os = "android"))]
    Updates,
}

fn setting_row(preference: Preference, control: impl IntoElement) -> Div {
    row()
        .gap_2()
        .child(div().flex_1().min_w_0().child(preference.label()))
        .child(
            div()
                .w(relative(0.6))
                .max_w(rems(17.))
                .min_w_0()
                .child(control),
        )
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
        if tab == Tab::Plugins {
            self.prepare_plugin_setting_inputs(window, cx);
            self.ensure_plugin_catalog_loaded(cx);
        }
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

    pub(super) fn settings_tabs(&self, cx: &Context<Self>) -> Div {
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
        tabs.push((
            "settings-plugins",
            "Plugins",
            IconName::Puzzle,
            Tab::Plugins,
        ));
        #[cfg(any(target_os = "linux", target_os = "android"))]
        tabs.push((
            "settings-updates",
            "Updates",
            IconName::Download,
            Tab::Updates,
        ));
        let workspace = cx.weak_entity();
        div().flex_1().min_w_0().child(responsive::with_width(
            "settings-tabs",
            move |available, window, cx| {
                let theme = cx.theme();
                let rem = window.rem_size();
                let text_size = theme.text_size(TextSize::Base).to_pixels(rem);
                let padding = (theme.control_padding(ControlSize::Md).to_pixels(rem) + px(1.)) * 2.;
                let icon =
                    theme.icon_size(IconSize::Sm).to_pixels(rem) + rems(0.375).to_pixels(rem);
                let gap = rems(0.25).to_pixels(rem);
                let labels = tabs.iter().fold(-gap, |width, &(_, label, _, _)| {
                    let mut run = window.text_style().to_run(label.len());
                    run.font.weight = FontWeight::MEDIUM;
                    let line =
                        window
                            .text_system()
                            .shape_line(label.into(), text_size, &[run], None);
                    width + gap + padding + line.width.ceil()
                });
                let show_icons = available >= labels + icon * tabs.len() as f32;
                row().gap_1().flex_wrap().children(tabs.into_iter().map(
                    |(id, label, glyph, tab)| {
                        let selected = active_tab == tab;
                        let workspace = workspace.clone();
                        let select =
                            move |_: &ClickEvent, window: &mut Window, cx: &mut gpui::App| {
                                let _ = workspace
                                    .update(cx, |view, cx| view.open_settings_tab(tab, window, cx));
                            };
                        let root = div().debug_selector(move || id.into());
                        if available < labels {
                            root.child(
                                IconButton::new(id, glyph)
                                    .tooltip(label)
                                    .size(ControlSize::Md)
                                    .selected(selected)
                                    .on_click(select),
                            )
                        } else {
                            let mut button = Button::new(id, label).size(ControlSize::Md);
                            if show_icons {
                                button = button.icon(glyph);
                            }
                            root.child(
                                button
                                    .variant(if selected {
                                        ButtonVariant::Subtle
                                    } else {
                                        ButtonVariant::Ghost
                                    })
                                    .on_click(select),
                            )
                        }
                    },
                ))
            },
        ))
    }

    pub(super) fn settings_view(&self, cx: &Context<Self>) -> Div {
        let tab = if self.settings_tab == Tab::Shortcuts && !self.platform().hardware_keyboard {
            Tab::Writing
        } else {
            self.settings_tab
        };
        let (id, settings) = match tab {
            Tab::Writing => ("writing-settings", self.writing_settings(cx)),
            Tab::Appearance => ("appearance-settings", self.appearance_settings(cx)),
            Tab::Shortcuts => return self.shortcuts_view(cx),
            Tab::Plugins => ("plugin-settings", self.plugins_settings(cx)),
            #[cfg(any(target_os = "linux", target_os = "android"))]
            Tab::Updates => ("update-settings", self.update_settings(cx)),
        };
        column()
            .min_w_0()
            .min_h_0()
            .w_full()
            .debug_selector(|| "settings-body".into())
            .child(
                ScrollArea::new(id)
                    .vertical()
                    .shadows()
                    .min_h_0()
                    .child(settings.min_w_0().w_full().pr_3().pb_2()),
            )
    }

    fn setting_picker(&self, preference: Preference, cx: &Context<Self>) -> Div {
        setting_row(preference, self.settings_trigger(preference, cx))
    }

    fn extra_languages_row(
        &self,
        label: &'static str,
        codes: &[String],
        add_preference: Preference,
        for_vault: bool,
        cx: &Context<Self>,
    ) -> Div {
        let colors = &cx.theme().colors;
        let chips = row()
            .flex_wrap()
            .gap_1p5()
            .min_w_0()
            .children(codes.iter().enumerate().map(|(index, code)| {
                let display = self.spellcheck_language_label(code);
                let remove_code = code.clone();
                let chip_selector = if for_vault {
                    format!("vault-extra-lang-{code}")
                } else {
                    format!("global-extra-lang-{code}")
                };
                let remove_selector = if for_vault {
                    format!("remove-vault-lang-{code}")
                } else {
                    format!("remove-global-lang-{code}")
                };
                let remove_label = format!("Remove {display}");
                row()
                    .debug_selector(move || chip_selector.clone())
                    .h(px(26.))
                    .max_w_full()
                    .min_w_0()
                    .pl_2p5()
                    .pr_1()
                    .gap_1()
                    .rounded(corner_radius(cx))
                    .bg(colors.surface)
                    .text_size(px(12.))
                    .child(div().min_w_0().truncate().child(display))
                    .child(
                        div()
                            .id((
                                if for_vault {
                                    "remove-vault-lang"
                                } else {
                                    "remove-global-lang"
                                },
                                index,
                            ))
                            .debug_selector(move || remove_selector.clone())
                            .flex_shrink_0()
                            .role(gpui::Role::Button)
                            .aria_label(remove_label)
                            .cursor_pointer()
                            .rounded_sm()
                            .p_0p5()
                            .hover(|style| style.bg(colors.hover))
                            .child(icon(IconName::X, colors.fg_muted).size(IconSize::Xs))
                            .on_click(cx.listener(move |view, _, _, cx| {
                                if for_vault {
                                    view.remove_vault_spellcheck_language(&remove_code, cx);
                                } else {
                                    view.remove_global_spellcheck_language(&remove_code, cx);
                                }
                            })),
                    )
            }))
            .child(self.settings_trigger(add_preference, cx));

        row()
            .items_start()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pt_1()
                    .text_color(colors.fg_muted)
                    .text_size(px(13.))
                    .child(label),
            )
            .child(
                div()
                    .w(relative(0.6))
                    .max_w(rems(17.))
                    .min_w_0()
                    .child(chips),
            )
    }

    fn writing_settings(&self, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let typography = &self.appearance.typography;
        let layout = &self.appearance.layout;
        column()
            .gap_4()
            .child(self.setting_picker(Preference::Font, cx))
            .child(
                column()
                    .debug_selector(|| "writing-sample".into())
                    .rounded(corner_radius(cx))
                    .bg(colors.sunken)
                    .px_4()
                    .py_3()
                    .min_h(px(92.))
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
                        let missing = self.missing_spellcheck_downloads();
                        let downloading = self.spellcheck_downloading.clone();
                        let download_error = self.spellcheck_download_error.clone();
                        group
                            .child(self.setting_picker(Preference::SpellcheckLanguage, cx))
                            .child(self.extra_languages_row(
                                "Additional languages",
                                &layout.spellcheck_extra_languages,
                                Preference::SpellcheckAddLanguage,
                                false,
                                cx,
                            ))
                            .when(self.vault.is_some(), |group| {
                                group
                                    .child(self.setting_picker(
                                        Preference::VaultSpellcheckLanguage,
                                        cx,
                                    ))
                                    .child(self.extra_languages_row(
                                        "Also check in this vault",
                                        &self.vault_spellcheck.extra_languages,
                                        Preference::VaultSpellcheckAddLanguage,
                                        true,
                                        cx,
                                    ))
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
                                if !missing.is_empty() {
                                    group.child(
                                        row().flex_wrap().gap_2().min_w_0().children(
                                            missing.into_iter().enumerate().map(|(index, entry)| {
                                                let code = entry.code;
                                                let label = format!(
                                                    "Download {} dictionary",
                                                    crate::spellcheck::language_label(code)
                                                );
                                                Button::new(
                                                    ("download-missing-dictionary", index),
                                                    label,
                                                )
                                                .icon(IconName::Download)
                                                .size(ControlSize::Sm)
                                                .variant(ButtonVariant::Subtle)
                                                .on_click(cx.listener(move |view, _, _, cx| {
                                                    view.download_and_select_dictionary(
                                                        code,
                                                        DictionaryTarget::InstallOnly,
                                                        cx,
                                                    );
                                                }))
                                            }),
                                        ),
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
        let active_theme_id = self.appearance.active_theme_id(&self.config_dir);
        let palette_hint = if active_theme_id == "external" {
            format!(
                "Following {} (theme.toml) — updates automatically.",
                config::external_theme_label(&self.config_dir)
                    .unwrap_or_else(|| "external theme".into())
            )
        } else {
            "Edit any color below to switch to a custom palette.".into()
        };
        column()
            .gap_4()
            .child(self.setting_picker(Preference::Theme, cx))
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
                    .child(responsive::grid(
                        "settings-palette",
                        2,
                        px(224.),
                        px(20.),
                        div().gap_y_1().children(
                            Preference::PALETTE
                                .map(|preference| self.palette_setting(preference, cx)),
                        ),
                    ))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.fg_muted)
                            .child(palette_hint),
                    ),
            )
    }

    pub(super) fn prepare_plugin_setting_inputs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut wanted = Vec::new();
        for plugin in &self.plugins.plugins {
            let effective = self.plugins.effective_settings(plugin);
            for schema in &plugin.settings_schema {
                if matches!(schema.kind, SettingKind::String | SettingKind::Number { .. }) {
                    let val = effective
                        .get(&schema.key)
                        .map(SettingValue::display_string)
                        .unwrap_or_else(|| schema.default.display_string());
                    wanted.push((plugin.id.clone(), schema.key.clone(), schema.label.clone(), val));
                }
            }
        }
        for (pid, key, label, val) in wanted {
            let map_key = (pid, key);
            if !self.plugin_setting_inputs.contains_key(&map_key) {
                let input = cx.new(|cx| {
                    let mut field = TextInput::new(window, cx).label(label);
                    field.set_text(&val, cx);
                    field
                });
                self.plugin_setting_inputs.insert(map_key, input);
            }
        }
    }

    fn plugins_settings(&self, cx: &Context<Self>) -> Div {
        let colors = cx.theme().colors.clone();
        let plugins_dir = self.config_dir.join("plugins");
        let vault_plugins = self
            .vault
            .as_ref()
            .map(|v| v.root.join(".twome").join("plugins"));
        let mut root = column()
            .min_w_0()
            .w_full()
            .gap_4()
            .debug_selector(|| "plugins-settings".into());

        // Toolbar row
        let mut controls = row().flex_wrap().gap_2().child(
            Button::new("reload-plugins", "Reload plugins")
                .icon(IconName::RefreshCw)
                .size(ControlSize::Sm)
                .variant(ButtonVariant::Subtle)
                .on_click(cx.listener(|view, _, window, cx| {
                    view.reload_plugins(cx);
                    view.prepare_plugin_setting_inputs(window, cx);
                    view.set_notice("Reloaded plugins", cx);
                })),
        );
        if self.platform().import_templates {
            controls = controls.child(
                Button::new("import-plugin-folder", "Import plugin folder")
                    .icon(IconName::FolderOpen)
                    .size(ControlSize::Sm)
                    .variant(ButtonVariant::Subtle)
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.import_mobile_template(window, cx);
                    })),
            );
        } else {
            let open_dir = plugins_dir.clone();
            controls = controls.child(
                Button::new("open-plugins-folder", "Open plugins folder")
                    .icon(IconName::FolderOpen)
                    .size(ControlSize::Sm)
                    .variant(ButtonVariant::Ghost)
                    .on_click(move |_, _, cx| {
                        let _ = std::fs::create_dir_all(&open_dir);
                        cx.reveal_path(&open_dir);
                    }),
            );
            if let Some(vdir) = vault_plugins.clone() {
                controls = controls.child(
                    Button::new("open-vault-plugins-folder", "Vault plugins")
                        .icon(IconName::Folder)
                        .size(ControlSize::Sm)
                        .variant(ButtonVariant::Ghost)
                        .on_click(move |_, _, cx| {
                            let _ = std::fs::create_dir_all(&vdir);
                            cx.reveal_path(&vdir);
                        }),
                );
            }
        }
        root = root.child(
            column()
                .gap_1p5()
                .child(controls)
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.fg_muted)
                        .child(if vault_plugins.is_some() {
                            "Loads global plugins from your config directory and vault-local plugins from .twome/plugins/."
                        } else {
                            "Loads global plugins from your config directory. Open a vault to also load .twome/plugins/."
                        }),
                ),
        );

        // Load errors
        if !self.plugins.errors.is_empty() {
            root = root.child(
                column()
                    .gap_1()
                    .px_3()
                    .py_2p5()
                    .rounded(corner_radius(cx))
                    .bg(colors.danger.opacity(0.08))
                    .child(small_label("Plugin load errors", colors.danger))
                    .children(self.plugins.errors.iter().map(|err| {
                        div()
                            .text_size(px(12.))
                            .text_color(colors.danger)
                            .child(format!("{}: {}", err.folder.display(), err.message))
                    })),
            );
        }

        // Installed plugins
        if !self.plugins.plugins.is_empty() {
            let mut list = column()
                .min_w_0()
                .w_full()
                .gap_2()
                .child(small_label("Installed", colors.fg_muted));
            for plugin in &self.plugins.plugins {
                let pid = plugin.id.clone();
                let enabled = plugin.enabled;
                let glyph = resolve_icon(plugin.icon.as_deref(), IconName::Puzzle);
                let caps = plugin.capability_summary();
                let runtime_err = plugin.last_error.borrow().clone();
                let expanded = self.plugin_settings_expanded.contains(&plugin.id);

                let mut meta_parts: Vec<String> = Vec::new();
                if let Some(author) = &plugin.author {
                    meta_parts.push(format!("by {author}"));
                }
                meta_parts.extend(caps);
                let meta_line = if meta_parts.is_empty() {
                    plugin.id.clone()
                } else {
                    meta_parts.join(" · ")
                };

                let mut header_meta = row()
                    .gap_1p5()
                    .items_baseline()
                    .flex_wrap()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(14.))
                            .child(plugin.name.clone()),
                    );
                if let Some(ver) = &plugin.plugin_version {
                    header_meta = header_meta.child(
                        div()
                            .text_size(px(11.5))
                            .text_color(colors.fg_muted)
                            .child(format!("v{ver}")),
                    );
                }
                if plugin.source == PluginSource::Vault {
                    header_meta = header_meta.child(
                        div()
                            .text_size(px(11.5))
                            .text_color(colors.accent)
                            .child("· Vault"),
                    );
                }

                let pid_toggle = pid.clone();
                let ws_toggle = cx.weak_entity();
                let mut card = column()
                    .debug_selector({
                        let id = pid.clone();
                        move || format!("plugin-card/{id}")
                    })
                    .min_w_0()
                    .w_full()
                    .gap_2()
                    .p_3()
                    .rounded(corner_radius(cx))
                    .bg(colors.surface)
                    .when(!enabled, |c| c.opacity(0.68))
                    .child(
                        row()
                            .justify_between()
                            .items_start()
                            .gap_3()
                            .child(
                                row()
                                    .flex_1()
                                    .min_w_0()
                                    .items_start()
                                    .gap_2p5()
                                    .child(
                                        row()
                                            .size(px(32.))
                                            .flex_none()
                                            .justify_center()
                                            .rounded(corner_radius(cx))
                                            .bg(if enabled {
                                                colors.accent.opacity(0.14)
                                            } else {
                                                colors.sunken
                                            })
                                            .child(icon(
                                                glyph,
                                                if enabled {
                                                    colors.accent
                                                } else {
                                                    colors.fg_muted
                                                },
                                            )),
                                    )
                                    .child(
                                        column()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_0p5()
                                            .child(header_meta)
                                            .when(!plugin.description.is_empty(), |col| {
                                                col.child(
                                                    div()
                                                        .text_size(px(12.5))
                                                        .text_color(colors.fg_muted)
                                                        .child(plugin.description.clone()),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .text_color(colors.fg_muted.opacity(0.85))
                                                    .child(meta_line),
                                            )
                                            .when(!plugin.permissions.is_empty(), |col| {
                                                let perms = plugin
                                                    .permissions
                                                    .iter()
                                                    .map(|p| p.label())
                                                    .collect::<Vec<_>>()
                                                    .join(", ");
                                                col.child(
                                                    div()
                                                        .text_size(px(11.))
                                                        .text_color(colors.fg_muted.opacity(0.75))
                                                        .child(format!("Access: {perms}")),
                                                )
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .pt_0p5()
                                    .debug_selector({
                                        let id = pid.clone();
                                        move || format!("plugin-toggle/{id}")
                                    })
                                    .child(
                                        Switch::new(
                                            SharedString::from(format!("plugin-enabled-{pid}")),
                                            enabled,
                                        )
                                        .on_change(move |next, _, cx| {
                                            let _ = ws_toggle.update(cx, |view, cx| {
                                                let vault_root =
                                                    view.vault.as_ref().map(|v| v.root.clone());
                                                match view.plugins.set_enabled(
                                                    &view.config_dir,
                                                    vault_root.as_deref(),
                                                    &pid_toggle,
                                                    next,
                                                ) {
                                                    Ok(()) => {
                                                        view.templates =
                                                            view.plugins.template_registry();
                                                        view.plugin_block_cache.borrow_mut().clear();
                                                        for pane in &mut view.panes {
                                                            pane.markdown = Default::default();
                                                        }
                                                        view.refresh_export_templates();
                                                        cx.notify();
                                                    }
                                                    Err(err) => view.set_status(err, cx),
                                                }
                                            });
                                        }),
                                    ),
                            ),
                    );

                if let Some(err) = runtime_err {
                    card = card.child(small_label(format!("Runtime error: {err}"), colors.danger));
                }

                // Quick actions row (open page views, apply themes, configure settings, uninstall)
                let mut actions_row = row().flex_wrap().gap_1p5();
                let mut has_actions = false;
                if enabled {
                    for v in plugin
                        .views
                        .iter()
                        .filter(|v| v.placement == ViewPlacement::Page)
                    {
                        if self.vault.is_some() && self.mobile.is_none() {
                            has_actions = true;
                            let full_id = v.full_id.clone();
                            let vname = format!("Open {}", v.name);
                            actions_row = actions_row.child(
                                Button::new(
                                    SharedString::from(format!("plugin-open-view-{full_id}")),
                                    vname,
                                )
                                .icon(resolve_icon(v.icon.as_deref(), IconName::Puzzle))
                                .size(ControlSize::Sm)
                                .variant(ButtonVariant::Subtle)
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    let slot = view.active;
                                    view.close_form(window, cx);
                                    view.open_plugin_view(slot, &full_id, false, window, cx);
                                })),
                            );
                        }
                    }
                    if plugin.themes.len() > 2 {
                        has_actions = true;
                        let pid_themes = pid.clone();
                        actions_row = actions_row.child(
                            Button::new(
                                SharedString::from(format!("plugin-themes-open-{pid_themes}")),
                                format!("Choose theme ({})", plugin.themes.len()),
                            )
                            .icon(IconName::Palette)
                            .size(ControlSize::Sm)
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.settings_tab = Tab::Appearance;
                                cx.notify();
                            })),
                        );
                    } else {
                        for theme in &plugin.themes {
                            has_actions = true;
                            let tid = theme.full_id.clone();
                            let tid_apply = tid.clone();
                            let tname = format!("Apply {}", theme.name);
                            let toml = theme.toml_source.clone();
                            actions_row = actions_row.child(
                                Button::new(SharedString::from(format!("plugin-theme-{tid}")), tname)
                                    .icon(IconName::Palette)
                                    .size(ControlSize::Sm)
                                    .variant(ButtonVariant::Ghost)
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        match config::apply_plugin_theme(
                                            &view.config_dir,
                                            &tid_apply,
                                            &toml,
                                        ) {
                                            Ok(appearance) => {
                                                view.form_error = None;
                                                view.update_theme(Ok(appearance), cx);
                                                cx.notify();
                                            }
                                            Err(err) => view.set_status(err, cx),
                                        }
                                    })),
                            );
                        }
                    }
                }
                if !plugin.settings_schema.is_empty() {
                    has_actions = true;
                    let pid_cfg = pid.clone();
                    actions_row = actions_row.child(
                        Button::new(
                            SharedString::from(format!("plugin-configure-{pid}")),
                            if expanded { "Hide settings" } else { "Configure" },
                        )
                        .icon(if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::Settings
                        })
                        .size(ControlSize::Sm)
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(move |view, _, window, cx| {
                            if !view.plugin_settings_expanded.remove(&pid_cfg) {
                                view.plugin_settings_expanded.insert(pid_cfg.clone());
                                view.prepare_plugin_setting_inputs(window, cx);
                            }
                            cx.notify();
                        })),
                    );
                }
                if plugin.source == PluginSource::Global {
                    has_actions = true;
                    let pid_remove = pid.clone();
                    actions_row = actions_row.child(
                        div()
                            .debug_selector({
                                let id = pid.clone();
                                move || format!("plugin-uninstall/{id}")
                            })
                            .child(
                                Button::new(
                                    SharedString::from(format!("plugin-uninstall-{pid}")),
                                    "Uninstall",
                                )
                                .icon(IconName::Trash2)
                                .size(ControlSize::Sm)
                                .variant(ButtonVariant::Ghost)
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.uninstall_global_plugin(&pid_remove, cx);
                                })),
                            ),
                    );
                }
                if has_actions {
                    card = card.child(actions_row);
                }

                // Expandable per-plugin settings editor
                if expanded && !plugin.settings_schema.is_empty() {
                    let effective = self.plugins.effective_settings(plugin);
                    let mut settings_box = column()
                        .gap_2p5()
                        .pt_2p5()
                        .mt_0p5()
                        .border_t_1()
                        .border_color(colors.border.opacity(0.6));
                for schema in &plugin.settings_schema {
                    let current = effective
                        .get(&schema.key)
                        .cloned()
                        .unwrap_or_else(|| schema.default.clone());
                    let key_name = schema.key.clone();
                    let pid_set = pid.clone();
                    let mut item = column().gap_1();
                    if !schema.description.is_empty() {
                        item = item.child(
                            div()
                                .text_size(px(11.5))
                                .text_color(colors.fg_muted)
                                .child(schema.description.clone()),
                        );
                    }
                    match &schema.kind {
                        SettingKind::Boolean => {
                            let val = current.as_bool().unwrap_or(false);
                            let ws_setting = cx.weak_entity();
                            settings_box = settings_box.child(
                                column()
                                    .gap_0p5()
                                    .child(
                                        row()
                                            .justify_between()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_size(px(13.))
                                                    .child(schema.label.clone()),
                                            )
                                            .child(
                                                div().flex_shrink_0().child(
                                                    Switch::new(
                                                        SharedString::from(format!(
                                                            "pset-{pid}-{key_name}"
                                                        )),
                                                        val,
                                                    )
                                                    .on_change(move |next, _, cx| {
                                                        let _ = ws_setting.update(cx, |view, cx| {
                                                            let vr = view
                                                                .vault
                                                                .as_ref()
                                                                .map(|v| v.root.clone());
                                                            if let Err(err) = view.plugins.set_setting(
                                                                &view.config_dir,
                                                                vr.as_deref(),
                                                                &pid_set,
                                                                &key_name,
                                                                SettingValue::Bool(next),
                                                            ) {
                                                                view.set_status(err, cx);
                                                            } else {
                                                                cx.notify();
                                                            }
                                                        });
                                                    }),
                                                ),
                                            ),
                                    )
                                    .children((!schema.description.is_empty()).then(|| {
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(colors.fg_muted)
                                            .child(schema.description.clone())
                                    })),
                            );
                        }
                        SettingKind::Select(options) => {
                            let current_str = current.display_string();
                            settings_box = settings_box.child(
                                column()
                                    .gap_1()
                                    .child(small_label(schema.label.clone(), colors.fg))
                                    .children((!schema.description.is_empty()).then(|| {
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(colors.fg_muted)
                                            .child(schema.description.clone())
                                    }))
                                    .child(row().flex_wrap().gap_1().children(
                                        options.iter().enumerate().map(|(i, opt)| {
                                            let selected = *opt == current_str;
                                            let pid_opt = pid_set.clone();
                                            let key_opt = key_name.clone();
                                            let chosen = opt.clone();
                                            Button::new(
                                                SharedString::from(format!(
                                                    "pset-opt-{pid}-{key_name}-{i}"
                                                )),
                                                opt.clone(),
                                            )
                                            .size(ControlSize::Sm)
                                            .variant(if selected {
                                                ButtonVariant::Subtle
                                            } else {
                                                ButtonVariant::Ghost
                                            })
                                            .on_click(cx.listener(move |view, _, _, cx| {
                                                let vr =
                                                    view.vault.as_ref().map(|v| v.root.clone());
                                                if let Err(err) = view.plugins.set_setting(
                                                    &view.config_dir,
                                                    vr.as_deref(),
                                                    &pid_opt,
                                                    &key_opt,
                                                    SettingValue::String(chosen.clone()),
                                                ) {
                                                    view.set_status(err, cx);
                                                } else {
                                                    cx.notify();
                                                }
                                            }))
                                        }),
                                    )),
                            );
                        }
                        SettingKind::String | SettingKind::Number { .. } => {
                            let num_bounds = match schema.kind {
                                SettingKind::Number { min, max } => Some((min, max)),
                                _ => None,
                            };
                            let map_key = (pid.clone(), schema.key.clone());
                            if let Some(input) = self.plugin_setting_inputs.get(&map_key).cloned() {
                                let input_read = input.clone();
                                settings_box = settings_box.child(
                                    column()
                                        .gap_1()
                                        .child(small_label(schema.label.clone(), colors.fg))
                                        .children((!schema.description.is_empty()).then(|| {
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(colors.fg_muted)
                                                .child(schema.description.clone())
                                        }))
                                        .child(
                                            row()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .child(Field::new(&input).compact()),
                                                )
                                                .child(
                                                    Button::new(
                                                        SharedString::from(format!(
                                                            "pset-save-{pid}-{key_name}"
                                                        )),
                                                        "Apply",
                                                    )
                                                    .size(ControlSize::Sm)
                                                    .variant(ButtonVariant::Subtle)
                                                    .on_click(cx.listener(
                                                        move |view, _, _, cx| {
                                                            let raw = input_read
                                                                .read(cx)
                                                                .text()
                                                                .trim()
                                                                .to_owned();
                                                            let parsed = if let Some((min, max)) =
                                                                num_bounds
                                                            {
                                                                match raw.parse::<f64>() {
                                                                    Ok(n) if n.is_finite() => {
                                                                        if let Some(lo) = min
                                                                            && n < lo
                                                                        {
                                                                            view.set_status(
                                                                                anyhow::anyhow!("Value must be at least {lo}"),
                                                                                cx,
                                                                            );
                                                                            return;
                                                                        }
                                                                        if let Some(hi) = max
                                                                            && n > hi
                                                                        {
                                                                            view.set_status(
                                                                                anyhow::anyhow!("Value must be at most {hi}"),
                                                                                cx,
                                                                            );
                                                                            return;
                                                                        }
                                                                        SettingValue::Number(n)
                                                                    }
                                                                    _ => {
                                                                        view.set_status(
                                                                            anyhow::anyhow!("Enter a valid number"),
                                                                            cx,
                                                                        );
                                                                        return;
                                                                    }
                                                                }
                                                            } else {
                                                                SettingValue::String(raw)
                                                            };
                                                            let vr = view
                                                                .vault
                                                                .as_ref()
                                                                .map(|v| v.root.clone());
                                                            if let Err(err) =
                                                                view.plugins.set_setting(
                                                                    &view.config_dir,
                                                                    vr.as_deref(),
                                                                    &pid_set,
                                                                    &key_name,
                                                                    parsed,
                                                                )
                                                            {
                                                                view.set_status(err, cx);
                                                            } else {
                                                                view.set_notice(
                                                                    "Saved plugin setting",
                                                                    cx,
                                                                );
                                                            }
                                                        },
                                                    )),
                                                ),
                                        ),
                                );
                            }
                        }
                    }
                    let _ = item;
                }
                card = card.child(settings_box);
            }

            list = list.child(card);
            }
            root = root.child(list);
        }

        root = root.child(self.official_plugins_section(cx));

        if self.plugins.plugins.is_empty() && !self.official_plugins_enabled {
            root = root.child(
                div()
                    .text_size(px(12.5))
                    .text_color(colors.fg_muted)
                    .child(if self.platform().import_templates {
                        "No plugins installed yet. Turn on Official plugins above to browse and install directly, or use Import plugin folder."
                    } else {
                        "No plugins installed yet. Turn on Official plugins above to browse and install directly, or drop a plugin folder into your plugins directory."
                    }),
            );
        }

        root
    }

    fn official_plugins_section(&self, cx: &Context<Self>) -> Div {
        let colors = cx.theme().colors.clone();
        let workspace = cx.weak_entity();
        let repo_display = crate::plugins::catalog::OFFICIAL_REPO_URL.trim_start_matches("https://");

        let mut section = column()
            .min_w_0()
            .w_full()
            .gap_2()
            .debug_selector(|| "official-plugins-section".into())
            .child(
                row()
                    .justify_between()
                    .items_center()
                    .gap_3()
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(small_label("Official plugins", colors.fg_muted))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(colors.fg_muted)
                                    .child(format!(
                                        "Browse and install official addons from {repo_display}."
                                    )),
                            ),
                    )
                    .child(
                        row()
                            .flex_shrink_0()
                            .gap_2()
                            .items_center()
                            .when(self.official_plugins_enabled, |actions| {
                                actions.child(
                                    Button::new("refresh-official-plugins", "Refresh")
                                        .icon(IconName::RefreshCw)
                                        .size(ControlSize::Sm)
                                        .variant(ButtonVariant::Ghost)
                                        .disabled(self.plugin_catalog_loading)
                                        .on_click(cx.listener(|view, _, _, cx| {
                                            view.refresh_plugin_catalog(cx);
                                        })),
                                )
                            })
                            .child(
                                div()
                                    .debug_selector(|| "official-plugins-toggle".into())
                                    .child(
                                        Switch::new(
                                            "official-plugins-enabled",
                                            self.official_plugins_enabled,
                                        )
                                        .on_change(move |next, _, cx| {
                                            let _ = workspace.update(cx, |view, cx| {
                                                view.set_official_plugins_enabled(next, cx);
                                            });
                                        }),
                                    ),
                            ),
                    ),
            );

        if !self.official_plugins_enabled {
            return section;
        }

        if self.plugin_catalog_loading {
            section = section.child(small_label(
                "Loading official plugin list…",
                colors.fg_muted,
            ));
        }

        if let Some(error) = &self.plugin_catalog_error {
            section = section.child(
                row()
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(colors.danger)
                            .child(error.clone()),
                    )
                    .child(
                        Button::new("retry-official-plugins", "Retry")
                            .icon(IconName::RefreshCw)
                            .size(ControlSize::Sm)
                            .variant(ButtonVariant::Subtle)
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.refresh_plugin_catalog(cx);
                            })),
                    ),
            );
        }

        let Some(catalog) = &self.plugin_catalog else {
            return section;
        };

        if catalog.plugins.is_empty() {
            return section.child(small_label(
                "No plugins listed in the official registry yet.",
                colors.fg_muted,
            ));
        }

        let mut list = column().min_w_0().w_full().gap_2();
        for entry in &catalog.plugins {
            let installed = self.plugins.plugin(&entry.id);
            let installed_global =
                installed.filter(|plugin| plugin.source == PluginSource::Global);
            let installed_vault = installed.is_some_and(|plugin| plugin.source == PluginSource::Vault);
            let update_available = installed_global.is_some_and(|plugin| {
                crate::plugins::catalog::has_update(
                    plugin.plugin_version.as_deref(),
                    entry.plugin_version.as_deref(),
                )
            });
            let is_installing = self.plugin_installing.as_deref() == Some(entry.id.as_str());
            let busy = self.plugin_installing.is_some();
            let glyph = resolve_icon(entry.icon.as_deref(), IconName::Puzzle);

            let mut header_meta = row()
                .gap_1p5()
                .items_baseline()
                .flex_wrap()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(14.))
                        .child(entry.name.clone()),
                );
            if let Some(ver) = &entry.plugin_version {
                header_meta = header_meta.child(
                    div()
                        .text_size(px(11.5))
                        .text_color(colors.fg_muted)
                        .child(format!("v{ver}")),
                );
            }
            if update_available {
                header_meta = header_meta.child(
                    div()
                        .text_size(px(11.5))
                        .text_color(colors.accent)
                        .child("· Update available"),
                );
            } else if installed_global.is_some() {
                header_meta = header_meta.child(
                    div()
                        .text_size(px(11.5))
                        .text_color(colors.fg_muted)
                        .child("· Installed"),
                );
            } else if installed_vault {
                header_meta = header_meta.child(
                    div()
                        .text_size(px(11.5))
                        .text_color(colors.accent)
                        .child("· Active in vault"),
                );
            }

            let mut meta_parts: Vec<String> = Vec::new();
            if let Some(author) = &entry.author {
                meta_parts.push(format!("by {author}"));
            }
            meta_parts.extend(entry.capabilities.iter().cloned());
            let meta_line = if meta_parts.is_empty() {
                entry.id.clone()
            } else {
                meta_parts.join(" · ")
            };

            let primary_action = if is_installing {
                div()
                    .flex_shrink_0()
                    .text_size(px(12.))
                    .text_color(colors.fg_muted)
                    .child("Installing…")
            } else if update_available {
                let install_entry = entry.clone();
                let label = match &entry.plugin_version {
                    Some(ver) => format!("Update v{ver}"),
                    None => "Update".into(),
                };
                div()
                    .flex_shrink_0()
                    .debug_selector({
                        let id = entry.id.clone();
                        move || format!("catalog-install/{id}")
                    })
                    .child(
                        Button::new(
                            SharedString::from(format!("catalog-install-{}", entry.id)),
                            label,
                        )
                        .icon(IconName::Download)
                        .size(ControlSize::Sm)
                        .variant(ButtonVariant::Subtle)
                        .disabled(busy)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.install_catalog_plugin(install_entry.clone(), cx);
                        })),
                    )
            } else if installed_global.is_some() {
                let remove_id = entry.id.clone();
                div()
                    .flex_shrink_0()
                    .debug_selector({
                        let id = entry.id.clone();
                        move || format!("catalog-uninstall/{id}")
                    })
                    .child(
                        Button::new(
                            SharedString::from(format!("catalog-uninstall-{}", entry.id)),
                            "Uninstall",
                        )
                        .icon(IconName::Trash2)
                        .size(ControlSize::Sm)
                        .variant(ButtonVariant::Ghost)
                        .disabled(busy)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.uninstall_global_plugin(&remove_id, cx);
                        })),
                    )
            } else {
                let install_entry = entry.clone();
                let label = if installed_vault {
                    "Install globally"
                } else {
                    "Install"
                };
                div()
                    .flex_shrink_0()
                    .debug_selector({
                        let id = entry.id.clone();
                        move || format!("catalog-install/{id}")
                    })
                    .child(
                        Button::new(
                            SharedString::from(format!("catalog-install-{}", entry.id)),
                            label,
                        )
                        .icon(IconName::Download)
                        .size(ControlSize::Sm)
                        .variant(ButtonVariant::Subtle)
                        .disabled(busy)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.install_catalog_plugin(install_entry.clone(), cx);
                        })),
                    )
            };

            let card = column()
                .debug_selector({
                    let id = entry.id.clone();
                    move || format!("catalog-plugin/{id}")
                })
                .min_w_0()
                .w_full()
                .gap_1p5()
                .p_3()
                .rounded(corner_radius(cx))
                .bg(colors.surface)
                .child(
                    row()
                        .justify_between()
                        .items_start()
                        .gap_3()
                        .child(
                            row()
                                .flex_1()
                                .min_w_0()
                                .items_start()
                                .gap_2p5()
                                .child(
                                    row()
                                        .size(px(32.))
                                        .flex_none()
                                        .justify_center()
                                        .rounded(corner_radius(cx))
                                        .bg(colors.accent.opacity(0.14))
                                        .child(icon(glyph, colors.accent)),
                                )
                                .child(
                                    column()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_0p5()
                                        .child(header_meta)
                                        .when(!entry.description.is_empty(), |col| {
                                            col.child(
                                                div()
                                                    .text_size(px(12.5))
                                                    .text_color(colors.fg_muted)
                                                    .child(entry.description.clone()),
                                            )
                                        })
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(colors.fg_muted.opacity(0.85))
                                                .child(meta_line),
                                        )
                                        .when(!entry.permissions.is_empty(), |col| {
                                            col.child(
                                                div()
                                                    .text_size(px(11.))
                                                    .text_color(colors.fg_muted.opacity(0.75))
                                                    .child(format!(
                                                        "Access: {}",
                                                        entry.permissions.join(", ")
                                                    )),
                                            )
                                        }),
                                ),
                        )
                        .child(primary_action),
                );

            list = list.child(card);
        }

        section.child(list)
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
        setting_row(
            preference,
            row()
                .gap_2()
                .child(
                    div()
                        .debug_selector(move || format!("settings-slider-{label}"))
                        .flex_1()
                        .min_w_0()
                        .child(slider),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .min_w(rems(3.5))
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
                    .flex_shrink_0()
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
            Ok(mut appearance) => {
                if preference == Preference::SpellcheckLanguage {
                    let filtered: Vec<String> = appearance
                        .layout
                        .spellcheck_extra_languages
                        .iter()
                        .filter(|lang| !lang.eq_ignore_ascii_case(value))
                        .cloned()
                        .collect();
                    if filtered.len() != appearance.layout.spellcheck_extra_languages.len()
                        && let Ok(cleaned) =
                            config::write_spellcheck_extra_languages(&self.config_dir, &filtered)
                    {
                        appearance = cleaned;
                    }
                }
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
