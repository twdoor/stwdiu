use ely_core::{
    forms::{Choice, ColorPicker, ColorSwatch, hex, marked_row},
    primitives::{FocusRing, FocusScope, IconName},
    theme::{ActiveTheme, ControlSize},
};
use gpui::{
    AnyElement, App, ClickEvent, Context, FocusHandle, IntoElement, Keystroke, Pixels, Point, Role,
    ScrollHandle, Window, div, point, prelude::*, px,
};

use super::{
    Workspace,
    edge_surface::Cutout,
    tooltip::Tooltip,
    view::{Field, column, icon, row, small_label},
};
use crate::config::{Preference, corner_radius};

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
                if matches!(
                    preference,
                    Preference::Font
                        | Preference::SpellcheckLanguage
                        | Preference::VaultSpellcheckLanguage
                ) {
                    view.form_input.update(cx, |input, cx| {
                        input.set_text("", cx);
                        input.set_placeholder(
                            if preference == Preference::Font {
                                "Search fonts"
                            } else {
                                "Search or download language"
                            },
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
        if preference == Preference::Font {
            button
                .debug_selector(|| "writing-font".into())
                .bg(colors.surface)
                .hover(|style| style.bg(colors.hover))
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
                .bg(colors.surface)
                .hover(|style| style.bg(colors.hover))
                .child(
                    row()
                        .h(theme.control_height(ControlSize::Md))
                        .px_3()
                        .gap_2()
                        .child(div().flex_1().min_w_0().truncate().child(current))
                        .child(icon(IconName::ChevronDown, colors.fg_muted)),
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

    fn matching_fonts(&self, cx: &App) -> Vec<&Choice> {
        let query = self.form_input.read(cx).text().trim().to_lowercase();
        self.font_choices
            .iter()
            .filter(|font| query.is_empty() || font.label.to_lowercase().contains(&query))
            .collect()
    }

    fn matching_dictionaries(&self, for_vault: bool, cx: &App) -> Vec<(Choice, bool)> {
        let query = self.form_input.read(cx).text().trim().to_lowercase();
        let mut items: Vec<(Choice, bool)> = Vec::new();
        if for_vault {
            items.push((Choice::new("default", "Use default"), false));
        } else {
            items.push((Choice::new("auto", "Auto"), false));
        }
        for dict in &self.dictionaries {
            items.push((
                Choice::new(dict.code.clone(), format!("{} ({})", dict.label, dict.code)),
                false,
            ));
        }
        for entry in crate::spellcheck::DOWNLOADABLE_DICTIONARIES {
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
        let for_vault = preference == Preference::VaultSpellcheckLanguage;
        if needs_download {
            self.download_and_select_dictionary(code, for_vault, cx);
        } else if for_vault {
            let next = (!code.eq_ignore_ascii_case("default")).then_some(code);
            self.set_vault_spellcheck_language(next, cx);
        } else {
            self.save_preference(Preference::SpellcheckLanguage, code, cx);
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
        let is_dict = matches!(
            preference,
            Preference::SpellcheckLanguage | Preference::VaultSpellcheckLanguage
        );
        let for_vault = preference == Preference::VaultSpellcheckLanguage;
        match key.key.as_str() {
            "up" | "down" => {
                let count = if is_dict {
                    self.matching_dictionaries(for_vault, cx).len()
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
                    if is_dict {
                        if let Some((choice, needs_download)) =
                            self.matching_dictionaries(for_vault, cx).get(picker.selected)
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
        let body = column().w(px(260.)).gap_2();
        let body = if preference == Preference::Font {
            let fonts = self.matching_fonts(cx);
            let results = column()
                .id("font-results")
                .role(Role::ListBox)
                .aria_label(preference.label())
                .max_h(px(240.).min(window.viewport_size().height * 0.45))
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
                .child(Field::new(&self.form_input).clearable())
                .child(results)
        } else if matches!(
            preference,
            Preference::SpellcheckLanguage | Preference::VaultSpellcheckLanguage
        ) {
            let for_vault = preference == Preference::VaultSpellcheckLanguage;
            let dicts = self.matching_dictionaries(for_vault, cx);
            let active_code = if for_vault {
                self.vault_spellcheck_language
                    .as_deref()
                    .unwrap_or("default")
            } else {
                self.appearance.layout.spellcheck_language.as_str()
            };
            let results = column()
                .id("dictionary-results")
                .role(Role::ListBox)
                .aria_label(preference.label())
                .max_h(px(260.).min(window.viewport_size().height * 0.45))
                .overflow_y_scroll()
                .track_scroll(&picker.scroll)
                .when(dicts.is_empty(), |list| {
                    list.child(small_label("No matching languages", colors.fg_muted))
                })
                .children(dicts.into_iter().enumerate().map(|(index, (choice, needs_download))| {
                    let selected = !needs_download && choice.value.eq_ignore_ascii_case(active_code);
                    let code = choice.value.clone();
                    let glyph = needs_download
                        .then(|| icon(IconName::Download, colors.fg_muted).into_any_element());
                    marked_row(
                        ("dictionary", index),
                        &choice,
                        glyph,
                        picker.selected == index,
                        Some(selected),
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
                .child(Field::new(&self.form_input).clearable())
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
                .p_3()
                .occlude()
                .child(FocusScope::new(&picker.focus).trap().child(body)),
            cx.listener(|view, _, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                view.close_settings_picker(window, cx);
            }),
        ))
    }
}
