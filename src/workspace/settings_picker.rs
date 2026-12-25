use contwr::surfaces::Cutout;
use contwr::theme::corner_radius;
use contwr::overlays::Tooltip;
use contwr::controls::Field;
use contwr::layout::column;
use contwr::layout::icon;
use contwr::layout::row;
use contwr::layout::small_label;
use contwr::controls::{Choice, ColorPicker, ColorSwatch, marked_row};
use contwr::icons::IconName;
use contwr::primitives::{FocusRing, FocusScope};
use contwr::theme::{ActiveTheme, ControlSize, IconSize, hex};
use gpui::{
    AnyElement, App, ClickEvent, Context, FocusHandle, IntoElement, Keystroke, Pixels, Point, Role,
    ScrollHandle, Window, div, point, prelude::*, px,
};

use super::{
    DictionaryTarget, Workspace,
};
use crate::config::Preference;

fn is_dictionary_preference(preference: Preference) -> bool {
    matches!(
        preference,
        Preference::SpellcheckLanguage
            | Preference::SpellcheckAddLanguage
            | Preference::VaultSpellcheckLanguage
            | Preference::VaultSpellcheckAddLanguage
    )
}

fn is_searchable_picker(preference: Preference) -> bool {
    preference == Preference::Theme
        || preference == Preference::Font
        || is_dictionary_preference(preference)
}

pub(super) struct SettingsPicker {
    preference: Preference,
    position: Point<Pixels>,
    focus: FocusHandle,
    previous: FocusHandle,
    selected: usize,
    scroll: ScrollHandle,
}

impl SettingsPicker {
    pub(super) fn reset_search(&mut self) {
        self.selected = 0;
        self.scroll.set_offset(Default::default());
    }
}

impl Workspace {
    pub(super) fn settings_trigger(
        &self,
        preference: Preference,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let colors = &theme.colors;
        let label = format!("Pick {}", preference.label().to_lowercase());
        let button = div()
            .id(("settings-picker", preference as usize))
            .role(Role::Button)
            .aria_label(label.clone())
            .tab_index(0)
            .focus_ring(cx)
            .cursor_pointer()
            .rounded(corner_radius(cx))
            .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                let focus = cx.focus_handle();
                let previous = window.focused(cx).unwrap_or_else(|| view.focus.clone());
                if is_searchable_picker(preference) {
                    view.form_input.update(cx, |input, cx| {
                        input.set_text("", window, cx);
                        input.set_placeholder(
                            if preference == Preference::Theme {
                                "Search themes"
                            } else if preference == Preference::Font {
                                "Search fonts"
                            } else {
                                "Search or download language"
                            },
                            window,
                            cx,
                        );
                    });
                    window.focus(&view.form_input.read(cx).focus().clone(), cx);
                } else {
                    window.focus(&focus, cx);
                }
                view.settings_picker = Some(SettingsPicker {
                    preference,
                    position: event.position() + point(px(4.), px(8.)),
                    focus,
                    previous,
                    selected: 0,
                    scroll: ScrollHandle::new(),
                });
                cx.notify();
            }));
        if preference == Preference::Theme {
            let current = self.active_theme_display();
            button
                .debug_selector(|| "appearance-theme".into())
                .bg(colors.control_bg())
                .hover(|style| style.bg(colors.control_hover()))
                .child(
                    row()
                        .h(theme.control_height(ControlSize::Md))
                        .px_3()
                        .gap_2()
                        .child(div().flex_1().min_w_0().truncate().child(current))
                        .child(icon(IconName::ChevronDown, colors.fg_muted)),
                )
        } else if preference == Preference::Font {
            button
                .debug_selector(|| "writing-font".into())
                .bg(colors.control_bg())
                .hover(|style| style.bg(colors.control_hover()))
                .child(
                    row()
                        .h(theme.control_height(ControlSize::Md))
                        .px_3()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(self.appearance.typography.writing_font.clone()),
                        )
                        .child(icon(IconName::ChevronDown, colors.fg_muted)),
                )
        } else if matches!(
            preference,
            Preference::SpellcheckLanguage | Preference::VaultSpellcheckLanguage
        ) {
            let is_vault = preference == Preference::VaultSpellcheckLanguage;
            let current = if is_vault {
                self.vault_spellcheck_language_display()
            } else {
                self.spellcheck_language_display()
            };
            let selector = if is_vault {
                "vault-spellcheck-language"
            } else {
                "spellcheck-language"
            };
            button
                .debug_selector(move || selector.into())
                .bg(colors.control_bg())
                .hover(|style| style.bg(colors.control_hover()))
                .child(
                    row()
                        .h(theme.control_height(ControlSize::Md))
                        .px_3()
                        .gap_2()
                        .child(div().flex_1().min_w_0().truncate().child(current))
                        .child(icon(IconName::ChevronDown, colors.fg_muted)),
                )
        } else if matches!(
            preference,
            Preference::SpellcheckAddLanguage | Preference::VaultSpellcheckAddLanguage
        ) {
            let is_vault = preference == Preference::VaultSpellcheckAddLanguage;
            let selector = if is_vault {
                "vault-spellcheck-add-language"
            } else {
                "spellcheck-add-language"
            };
            button
                .debug_selector(move || selector.into())
                .bg(colors.control_bg())
                .hover(|style| style.bg(colors.control_hover()))
                .child(
                    row()
                        .h(px(26.))
                        .px_2p5()
                        .gap_1()
                        .text_size(px(12.))
                        .text_color(colors.fg_muted)
                        .child(icon(IconName::Plus, colors.fg_muted).size(IconSize::Xs))
                        .child("Add language"),
                )
        } else {
            button
                .debug_selector(move || format!("settings-swatch-{}", preference.label()))
                .tooltip(Tooltip::text(label))
                .child(ColorSwatch::new(
                    "swatch",
                    self.appearance.palette_color(preference),
                ))
        }
    }

    pub(super) fn close_settings_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(picker) = self.settings_picker.take() {
            window.focus(&picker.previous, cx);
            cx.notify();
        }
    }

    pub(super) fn active_theme_display(&self) -> String {
        let active = self.appearance.active_theme_id(&self.config_dir);
        match active.as_str() {
            "dark" => "Dark".into(),
            "light" => "Light".into(),
            "custom" => "Custom".into(),
            "external" => crate::config::external_theme_label(&self.config_dir)
                .unwrap_or_else(|| "Generated (theme.toml)".into()),
            other => {
                if let Some(full_id) = other.strip_prefix("plugin:") {
                    if let Some(theme) = self.plugins.theme(full_id) {
                        return theme.name.clone();
                    }
                    return full_id
                        .rsplit(':')
                        .next()
                        .unwrap_or(full_id)
                        .to_owned();
                }
                if self.appearance.is_dark() {
                    "Dark".into()
                } else {
                    "Light".into()
                }
            }
        }
    }

    fn matching_themes(&self, cx: &App) -> Vec<(Choice, IconName)> {
        let query = self.form_input.read(cx).text().trim().to_lowercase();
        let mut items = vec![
            (Choice::new("dark", "Dark"), IconName::Moon),
            (Choice::new("light", "Light"), IconName::Sun),
        ];
        if let Some(label) = crate::config::external_theme_label(&self.config_dir) {
            items.push((Choice::new("external", label), IconName::Sparkles));
        }
        for theme in self.plugins.themes() {
            let label = format!("{} · {}", theme.name, theme.plugin_name);
            items.push((
                Choice::new(format!("plugin:{}", theme.full_id), label),
                IconName::Palette,
            ));
        }
        items
            .into_iter()
            .filter(|(choice, _)| {
                query.is_empty()
                    || choice.label.to_lowercase().contains(&query)
                    || choice.value.to_lowercase().contains(&query)
            })
            .collect()
    }

    fn apply_theme_choice(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = match id {
            "dark" => crate::config::write_preset(&self.config_dir, true),
            "light" => crate::config::write_preset(&self.config_dir, false),
            "external" => crate::config::select_external_theme(&self.config_dir),
            other => {
                if let Some(full_id) = other.strip_prefix("plugin:") {
                    if let Some(theme) = self.plugins.theme(full_id) {
                        let toml = theme.toml_source.clone();
                        crate::config::apply_plugin_theme(&self.config_dir, full_id, &toml)
                    } else {
                        Err(anyhow::anyhow!("Theme '{full_id}' is no longer available"))
                    }
                } else {
                    Err(anyhow::anyhow!("Unknown theme '{other}'"))
                }
            }
        };
        match result {
            Ok(appearance) => {
                self.form_error = None;
                self.update_theme(Ok(appearance), cx);
                cx.notify();
            }
            Err(error) => self.set_status(error, cx),
        }
        self.close_settings_picker(window, cx);
    }

    fn matching_fonts(&self, cx: &App) -> Vec<&Choice> {
        let query = self.form_input.read(cx).text().trim().to_lowercase();
        self.font_choices
            .iter()
            .filter(|font| query.is_empty() || font.label.to_lowercase().contains(&query))
            .collect()
    }

    fn matching_dictionaries(
        &self,
        preference: Preference,
        cx: &App,
    ) -> Vec<(Choice, bool)> {
        let query = self.form_input.read(cx).text().trim().to_lowercase();
        let mut items: Vec<(Choice, bool)> = Vec::new();
        let mut excluded: Vec<String> = Vec::new();
        match preference {
            Preference::VaultSpellcheckLanguage => {
                items.push((Choice::new("default", "Use default"), false));
            }
            Preference::SpellcheckLanguage => {
                items.push((Choice::new("auto", "Auto"), false));
            }
            Preference::SpellcheckAddLanguage => {
                if let Some(primary) = crate::spellcheck::normalize_language_code(
                    &self.appearance.layout.spellcheck_language,
                ) {
                    excluded.push(primary);
                }
                excluded.extend(self.appearance.layout.spellcheck_extra_languages.iter().cloned());
            }
            Preference::VaultSpellcheckAddLanguage => {
                if let Some(primary) =
                    crate::spellcheck::normalize_language_code(self.effective_spellcheck_language())
                {
                    excluded.push(primary);
                }
                excluded.extend(self.effective_spellcheck_extra_languages());
            }
            _ => {}
        }
        let is_excluded = |code: &str| {
            excluded
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(code))
        };
        for dict in &self.dictionaries {
            if is_excluded(&dict.code) {
                continue;
            }
            items.push((
                Choice::new(dict.code.clone(), format!("{} ({})", dict.label, dict.code)),
                false,
            ));
        }
        for entry in crate::spellcheck::DOWNLOADABLE_DICTIONARIES {
            if is_excluded(entry.code) {
                continue;
            }
            let installed = self
                .dictionaries
                .iter()
                .any(|dict| dict.code.eq_ignore_ascii_case(entry.code));
            if !installed {
                let label = crate::spellcheck::language_label(entry.code);
                items.push((
                    Choice::new(entry.code, format!("{label} ({}) · Download", entry.code)),
                    true,
                ));
            }
        }
        items
            .into_iter()
            .filter(|(choice, _)| {
                query.is_empty()
                    || choice.label.to_lowercase().contains(&query)
                    || choice.value.to_lowercase().contains(&query)
            })
            .collect()
    }

    fn apply_dictionary_choice(
        &mut self,
        preference: Preference,
        code: &str,
        needs_download: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match preference {
            Preference::SpellcheckLanguage => {
                if needs_download {
                    self.download_and_select_dictionary(code, DictionaryTarget::GlobalPrimary, cx);
                } else {
                    self.save_preference(Preference::SpellcheckLanguage, code, cx);
                }
            }
            Preference::VaultSpellcheckLanguage => {
                if needs_download {
                    self.download_and_select_dictionary(code, DictionaryTarget::VaultPrimary, cx);
                } else {
                    let next = (!code.eq_ignore_ascii_case("default")).then_some(code);
                    self.set_vault_spellcheck_language(next, cx);
                }
            }
            Preference::SpellcheckAddLanguage => {
                if needs_download {
                    self.download_and_select_dictionary(code, DictionaryTarget::GlobalExtra, cx);
                } else {
                    self.add_global_spellcheck_language(code, cx);
                }
            }
            Preference::VaultSpellcheckAddLanguage => {
                if needs_download {
                    self.download_and_select_dictionary(code, DictionaryTarget::VaultExtra, cx);
                } else {
                    self.add_vault_spellcheck_language(code, cx);
                }
            }
            _ => {}
        }
        self.close_settings_picker(window, cx);
    }

    pub(super) fn settings_picker_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if key.modifiers.modified() || !self.form_input.read(cx).focus().is_focused(window) {
            return false;
        }
        let Some(preference) = self.settings_picker.as_ref().map(|p| p.preference) else {
            return false;
        };
        let is_dict = is_dictionary_preference(preference);
        match key.key.as_str() {
            "up" | "down" => {
                let count = if preference == Preference::Theme {
                    self.matching_themes(cx).len()
                } else if is_dict {
                    self.matching_dictionaries(preference, cx).len()
                } else {
                    self.matching_fonts(cx).len()
                };
                if count > 0
                    && let Some(picker) = self.settings_picker.as_mut()
                {
                    let step = if key.key == "up" { count - 1 } else { 1 };
                    picker.selected = (picker.selected + step) % count;
                    picker.scroll.scroll_to_item(picker.selected);
                    cx.notify();
                }
            }
            "enter" => {
                if let Some(picker) = &self.settings_picker {
                    if preference == Preference::Theme {
                        if let Some((choice, _)) = self.matching_themes(cx).get(picker.selected) {
                            let id = choice.value.clone();
                            self.apply_theme_choice(&id, window, cx);
                        }
                    } else if is_dict {
                        if let Some((choice, needs_download)) =
                            self.matching_dictionaries(preference, cx).get(picker.selected)
                        {
                            let code = choice.value.clone();
                            let needs_download = *needs_download;
                            self.apply_dictionary_choice(
                                preference,
                                &code,
                                needs_download,
                                window,
                                cx,
                            );
                        }
                    } else if let Some(font) = self.matching_fonts(cx).get(picker.selected) {
                        let name = font.value.clone();
                        self.save_preference(Preference::Font, &name, cx);
                        self.close_settings_picker(window, cx);
                    }
                }
            }
            _ => return false,
        }
        true
    }

    pub(super) fn settings_picker_view(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let picker = self.settings_picker.as_ref()?;
        let preference = picker.preference;
        let colors = &cx.theme().colors;
        let color_picker = !is_searchable_picker(preference);
        let body = column().min_h_0().gap_2();
        let body = if preference == Preference::Theme {
            let themes = self.matching_themes(cx);
            let active_id = self.appearance.active_theme_id(&self.config_dir);
            let results = column()
                .id("theme-results")
                .role(Role::ListBox)
                .aria_label(preference.label())
                .min_h_0()
                .max_h(px(260.))
                .overflow_y_scroll()
                .track_scroll(&picker.scroll)
                .when(themes.is_empty(), |list| {
                    list.child(small_label("No matching themes", colors.fg_muted))
                })
                .children(themes.into_iter().enumerate().map(|(index, (choice, glyph_icon))| {
                    let selected = choice.value.as_ref() == active_id;
                    let id = choice.value.clone();
                    marked_row(
                        ("theme", index),
                        &choice,
                        Some(icon(glyph_icon, colors.fg_muted).into_any_element()),
                        picker.selected == index,
                        Some(selected),
                        cx,
                    )
                    .flex_none()
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.apply_theme_choice(&id, window, cx);
                    }))
                }));
            body.debug_selector(|| "settings-theme-popover".into())
                .child(
                    div()
                        .flex_shrink_0()
                        .child(Field::new(&self.form_input).clearable()),
                )
                .child(results)
        } else if preference == Preference::Font {
            let fonts = self.matching_fonts(cx);
            let results = column()
                .id("font-results")
                .role(Role::ListBox)
                .aria_label(preference.label())
                .min_h_0()
                .max_h(px(240.))
                .overflow_y_scroll()
                .track_scroll(&picker.scroll)
                .when(fonts.is_empty(), |list| {
                    list.child(small_label("No matching fonts", colors.fg_muted))
                })
                .children(fonts.into_iter().enumerate().map(|(index, font)| {
                    let selected = font.value.as_ref() == self.appearance.typography.writing_font;
                    let name = font.value.clone();
                    marked_row(
                        ("font", index),
                        font,
                        None,
                        picker.selected == index,
                        Some(selected),
                        cx,
                    )
                    .flex_none()
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.save_preference(Preference::Font, &name, cx);
                        view.close_settings_picker(window, cx);
                    }))
                }));
            body.debug_selector(|| "settings-font-popover".into())
                .child(
                    div()
                        .flex_shrink_0()
                        .child(Field::new(&self.form_input).clearable()),
                )
                .child(results)
        } else if !color_picker {
            let dicts = self.matching_dictionaries(preference, cx);
            let active_code = match preference {
                Preference::VaultSpellcheckLanguage => Some(
                    self.vault_spellcheck
                        .language
                        .as_deref()
                        .unwrap_or("default"),
                ),
                Preference::SpellcheckLanguage => {
                    Some(self.appearance.layout.spellcheck_language.as_str())
                }
                _ => None,
            };
            let results = column()
                .id("dictionary-results")
                .role(Role::ListBox)
                .aria_label(preference.label())
                .min_h_0()
                .max_h(px(260.))
                .overflow_y_scroll()
                .track_scroll(&picker.scroll)
                .when(dicts.is_empty(), |list| {
                    list.child(small_label("No matching languages", colors.fg_muted))
                })
                .children(dicts.into_iter().enumerate().map(|(index, (choice, needs_download))| {
                    let selected = !needs_download
                        && active_code
                            .is_some_and(|active| choice.value.eq_ignore_ascii_case(active));
                    let code = choice.value.clone();
                    let glyph = needs_download
                        .then(|| icon(IconName::Download, colors.fg_muted).into_any_element());
                    marked_row(
                        ("dictionary", index),
                        &choice,
                        glyph,
                        picker.selected == index,
                        active_code.map(|_| selected),
                        cx,
                    )
                    .flex_none()
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.apply_dictionary_choice(
                            preference,
                            &code,
                            needs_download,
                            window,
                            cx,
                        );
                    }))
                }));
            body.debug_selector(|| "settings-dictionary-popover".into())
                .child(
                    div()
                        .flex_shrink_0()
                        .child(Field::new(&self.form_input).clearable()),
                )
                .child(results)
        } else {
            let color = self.appearance.palette_color(preference);
            let workspace = cx.weak_entity();
            body.debug_selector(|| "settings-color-popover".into())
                .gap_3()
                .child(small_label(preference.label(), colors.fg))
                .child(
                    ColorPicker::new("picker", color)
                        .opaque()
                        .on_change(move |color, _, cx| {
                            let value = hex(color.to_rgb());
                            let _ = workspace.update(cx, |view, cx| {
                                if value != hex(view.appearance.palette_color(preference).to_rgb())
                                {
                                    view.save_preference(preference, &value, cx);
                                }
                            });
                        }),
                )
        };
        Some(Cutout::popup(
            window,
            "settings-picker-cutout",
            picker.position,
            column()
                .id("settings-picker-panel")
                .debug_selector(|| "settings-picker-panel".into())
                .w(px(284.))
                .p_3()
                .occlude()
                .overflow_y_scroll()
                .child(
                    FocusScope::new(&picker.focus)
                        .trap()
                        .flex()
                        .flex_col()
                        .when_else(
                            color_picker,
                            |scope| scope.flex_none(),
                            |scope| scope.min_h_0(),
                        )
                        .child(body),
                ),
            cx.listener(|view, _, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                view.close_settings_picker(window, cx);
            }),
        ))
    }
}
