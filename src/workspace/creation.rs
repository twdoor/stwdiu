use contwr::theme::corner_radius;
use contwr::overlays::Tooltip;
use contwr::controls::Field;
use contwr::layout::column;
use contwr::layout::icon;
use contwr::layout::row;
use contwr::layout::small_label;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use contwr::controls::{Button, ButtonVariant, Switch, TextInput};
use contwr::icons::IconName;
use contwr::theme::{ActiveTheme, ControlSize};
use gpui::{App, Context, Div, Entity, FocusHandle, Keystroke, Window, div, prelude::*, px};

use super::{
    Form, Workspace,
    view::{button, kind_icon},
};
use crate::{
    templates::{TemplateField, TemplateFieldKind, TemplateKey},
    vault::{Kind, Vault, wiki_root},
};

mod picker;
use picker::{Pick, Picker};

#[derive(Default)]
pub(super) struct CreationFields {
    pub destination: Option<PathBuf>,
    pub outline: Option<PathBuf>,
    pub initial: Option<Entity<TextInput>>,
    pub custom_inputs: BTreeMap<String, Entity<TextInput>>,
    pub custom_values: BTreeMap<String, String>,
    pub picker: Option<Picker>,
    pub from_files: bool,
    pub focus: Option<FocusHandle>,
    pub vault_preset: crate::vault::VaultPreset,
    pub gdd_starter: Option<&'static str>,
    folder_chosen: bool,
    expanded: bool,
}

impl Form {
    pub(super) fn file_creation(self) -> bool {
        matches!(
            self,
            Self::New(_)
                | Self::NewChapter
                | Self::NewOutlineChapter(_)
                | Self::NewWiki
                | Self::NewCategory
        )
    }
}

fn folder_label(path: &Path) -> String {
    if path.as_os_str().is_empty() {
        "Vault root".into()
    } else {
        crate::vault::portable_path(path).into_owned()
    }
}

impl Workspace {
    pub(super) fn creation_fields(
        &self,
        slot: usize,
        form: Form,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> CreationFields {
        if form == Form::NewVault {
            return CreationFields {
                destination: dirs::document_dir()
                    .or_else(|| dirs::home_dir().map(|home| home.join("Documents"))),
                focus: Some(cx.focus_handle()),
                ..Default::default()
            };
        }
        if !form.file_creation() {
            return CreationFields::default();
        }
        let destination = match form {
            Form::New(key) => Some(self.document_folder(slot, key)),
            Form::NewChapter => self.panes[slot].document().map(Vault::chapter_folder),
            Form::NewOutlineChapter(_) => Some(Path::new(Kind::Text.folder())),
            _ => None,
        }
        .map(Path::to_owned);
        let initial = cx.new(|cx| {
            TextInput::new(window, cx)
                .multi_line(3, 5, window, cx)
                .label("Starting text", cx)
                .placeholder(
                    if form == Form::new_document(Kind::Outline) {
                        "- First section"
                    } else {
                        "Write here…"
                    },
                    window,
                    cx,
                )
        });
        let mut fields = CreationFields {
            destination,
            initial: Some(initial),
            focus: Some(cx.focus_handle()),
            ..Default::default()
        };
        if let Form::New(key) = form {
            let defs = self.templates.get(key).fields.clone();
            Self::init_template_fields(&mut fields, &defs, window, cx);
        }
        fields
    }

    pub(super) fn init_template_fields(
        fields: &mut CreationFields,
        defs: &[TemplateField],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        fields.custom_inputs.clear();
        fields.custom_values.clear();
        for def in defs {
            match def.kind {
                TemplateFieldKind::Text | TemplateFieldKind::Multiline => {
                    let placeholder = if def.placeholder.is_empty() {
                        def.label.clone()
                    } else {
                        def.placeholder.clone()
                    };
                    let default = def.default.clone();
                    let label = def.label.clone();
                    let multiline = def.kind == TemplateFieldKind::Multiline;
                    let input = cx.new(|cx| {
                        let mut field = TextInput::new(window, cx)
                            .label(label, cx)
                            .placeholder(placeholder, window, cx);
                        if multiline {
                            field = field.multi_line(2, 4, window, cx);
                        }
                        if !default.is_empty() {
                            field.set_text(&default, window, cx);
                        }
                        field
                    });
                    fields.custom_inputs.insert(def.key.clone(), input);
                }
                TemplateFieldKind::Select => {
                    let initial = if !def.default.is_empty() && def.options.contains(&def.default) {
                        def.default.clone()
                    } else {
                        def.options.first().cloned().unwrap_or_default()
                    };
                    fields.custom_values.insert(def.key.clone(), initial);
                }
                TemplateFieldKind::Checkbox => {
                    let checked = matches!(
                        def.default.trim().to_ascii_lowercase().as_str(),
                        "true" | "yes" | "1" | "on"
                    );
                    fields.custom_values.insert(
                        def.key.clone(),
                        if checked { "true" } else { "false" }.into(),
                    );
                }
            }
        }
    }

    pub(super) fn creation_template_vars(&self, form: Form, cx: &App) -> BTreeMap<String, String> {
        let mut vars = BTreeMap::new();
        let Form::New(key) = form else {
            return vars;
        };
        for def in &self.templates.get(key).fields {
            let value = match def.kind {
                TemplateFieldKind::Text | TemplateFieldKind::Multiline => self
                    .creation_fields
                    .custom_inputs
                    .get(&def.key)
                    .map(|input| input.read(cx).text().trim().to_owned())
                    .unwrap_or_else(|| def.default.clone()),
                TemplateFieldKind::Select | TemplateFieldKind::Checkbox => self
                    .creation_fields
                    .custom_values
                    .get(&def.key)
                    .cloned()
                    .unwrap_or_else(|| def.default.clone()),
            };
            vars.insert(def.key.clone(), value);
        }
        vars
    }

    fn missing_required_field(&self, form: Form, cx: &App) -> Option<String> {
        let Form::New(key) = form else {
            return None;
        };
        let vars = self.creation_template_vars(form, cx);
        for def in &self.templates.get(key).fields {
            if def.required && vars.get(&def.key).is_none_or(|v| v.trim().is_empty()) {
                return Some(format!("Enter {}", def.label));
            }
        }
        None
    }

    pub(super) fn new_vault_fields(&self, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let path = self.creation_fields.destination.as_deref();
        let location = path
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "Choose a folder".into());
        let label = path
            .and_then(|path| {
                let home = dirs::home_dir()?;
                let relative = path.strip_prefix(home).ok()?;
                Some(Path::new("~").join(relative).display().to_string())
            })
            .unwrap_or_else(|| location.clone());
        let preset = self.creation_fields.vault_preset;
        column()
            .gap_2()
            .child(small_label("Name", colors.fg_muted))
            .child(Field::new(&self.form_input).large())
            .child(small_label("Workspace preset", colors.fg_muted).pt_2())
            .child(
                row()
                    .gap_2()
                    .child(
                        div()
                            .debug_selector(|| "vault-preset-writing".into())
                            .flex_1()
                            .child(
                                Button::new("vault-preset-writing-btn", "Writing")
                                    .icon(IconName::BookOpen)
                                    .size(ControlSize::Md)
                                    .variant(if preset == crate::vault::VaultPreset::Writing {
                                        ButtonVariant::Subtle
                                    } else {
                                        ButtonVariant::Ghost
                                    })
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.creation_fields.vault_preset =
                                            crate::vault::VaultPreset::Writing;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .debug_selector(|| "vault-preset-gamedev".into())
                            .flex_1()
                            .child(
                                Button::new("vault-preset-gamedev-btn", "Game dev")
                                    .icon(IconName::LayoutGrid)
                                    .size(ControlSize::Md)
                                    .variant(if preset == crate::vault::VaultPreset::GameDev {
                                        ButtonVariant::Subtle
                                    } else {
                                        ButtonVariant::Ghost
                                    })
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.creation_fields.vault_preset =
                                            crate::vault::VaultPreset::GameDev;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(small_label("Location", colors.fg_muted).pt_2())
            .child(
                row()
                    .id("vault-location")
                    .debug_selector(|| "vault-location".into())
                    .role(gpui::Role::Button)
                    .aria_label(format!("Change vault location from {location}"))
                    .tab_index(0)
                    .cursor_pointer()
                    .tooltip(Tooltip::text(location))
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded(corner_radius(cx))
                    .bg(colors.surface)
                    .hover(|style| style.bg(colors.hover))
                    .focus_visible(|style| style.bg(colors.active))
                    .child(icon(IconName::FolderOpen, colors.fg_muted))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_ellipsis_middle()
                            .child(label),
                    )
                    .child(div().text_color(colors.accent).child("Browse…"))
                    .on_click(cx.listener(|view, _, window, cx| view.browse(window, cx))),
            )
    }

    pub(super) fn creation_options(&self, fallback: &Path, cx: &App) -> (PathBuf, String) {
        let Some((_, form)) = self.form else {
            return (fallback.to_owned(), String::new());
        };
        let fields = &self.creation_fields;
        let folder = fields.destination.as_deref().unwrap_or(fallback);
        // Keep a draft intact while trying different templates. A manuscript
        // stores chapter links, so it never consumes the optional text field.
        let initial = if form == Form::new_document(Kind::Manuscript) {
            String::new()
        } else {
            fields
                .initial
                .as_ref()
                .map(|input| input.read(cx).text().to_owned())
                .unwrap_or_default()
        };
        (folder.to_owned(), initial)
    }

    pub(super) fn new_file_here(
        &mut self,
        slot: usize,
        folder: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let kind = if wiki_root(&folder).is_some() {
            Kind::Wiki
        } else {
            Kind::Text
        };
        self.show_form(slot, Form::new_document(kind), window, cx);
        if self.form == Some((slot, Form::new_document(kind))) {
            self.creation_fields.destination = Some(folder);
            self.creation_fields.folder_chosen = true;
            self.creation_fields.from_files = true;
        }
    }

    pub(super) fn creation_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((_, form)) = self.form else {
            return false;
        };
        if !form.file_creation() {
            return false;
        }
        if self.creation_fields.picker.is_some() {
            return self.creation_picker_key(key, window, cx);
        }
        if key.key == "enter"
            && key.modifiers.secondary(cx)
            && !key.modifiers.shift
            && !key.modifiers.alt
        {
            self.submit_form(window, cx);
            return true;
        }
        false
    }

    pub(super) fn creation_heading(&self, key: TemplateKey, cx: &Context<Self>) -> Div {
        let template = self.templates.get(key);
        let colors = &cx.theme().colors;
        self.creation_trigger(
            Pick::Template,
            template.action_label("New"),
            cx,
            row()
                .min_w_0()
                .gap_2()
                .py_1()
                .child(icon(kind_icon(template.view.kind()), colors.accent))
                .child(
                    div()
                        .truncate()
                        .text_size(px(16.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(template.action_label("New")),
                )
                .child(icon(IconName::ChevronDown, colors.fg_muted)),
        )
        .min_w_0()
    }

    pub(super) fn creation_body(&self, form: Form, compact: bool, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let fields = &self.creation_fields;
        let mut body = column().min_h_0().gap_2().child(
            div()
                .debug_selector(|| "creation-title".into())
                .child(Field::new(&self.form_input).large()),
        );
        if let Some(folder) = &fields.destination {
            body =
                body.child(self.creation_selector(Pick::Folder, folder_label(folder), compact, cx));
        }
        if self.gamedev_active()
            && matches!(
                form,
                Form::New(TemplateKey::Builtin(Kind::Wiki)) | Form::NewCategory
            )
        {
            let selected = fields.gdd_starter;
            body = body.child(
                column()
                    .gap_1()
                    .pt_1()
                    .child(small_label("GDD starter", colors.fg_muted))
                    .child(
                        row()
                            .flex_wrap()
                            .gap_1()
                            .child(
                                Button::new("gdd-starter-blank", "Blank")
                                    .size(ControlSize::Sm)
                                    .variant(if selected.is_none() {
                                        ButtonVariant::Subtle
                                    } else {
                                        ButtonVariant::Ghost
                                    })
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.creation_fields.gdd_starter = None;
                                        cx.notify();
                                    })),
                            )
                            .children(crate::gdd::GDD_STARTERS.iter().map(|starter| {
                                let id = starter.id;
                                let is_selected = selected == Some(id);
                                Button::new(
                                    gpui::SharedString::from(format!("gdd-starter-{id}")),
                                    starter.name,
                                )
                                .size(ControlSize::Sm)
                                .variant(if is_selected {
                                    ButtonVariant::Subtle
                                } else {
                                    ButtonVariant::Ghost
                                })
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.creation_fields.gdd_starter = Some(id);
                                    cx.notify();
                                }))
                            })),
                    ),
            );
        }
        if let Form::New(key) = form {
            let defs = &self.templates.get(key).fields;
            if !defs.is_empty() {
                let mut custom_box = column().gap_2().pt_1();
                for def in defs {
                    let key_name = def.key.clone();
                    let label = if def.required {
                        format!("{} *", def.label)
                    } else {
                        def.label.clone()
                    };
                    match def.kind {
                        TemplateFieldKind::Text | TemplateFieldKind::Multiline => {
                            if let Some(input) = fields.custom_inputs.get(&def.key) {
                                custom_box = custom_box.child(
                                    column()
                                        .gap_1()
                                        .child(small_label(label, colors.fg_muted))
                                        .child(Field::new(input)),
                                );
                            }
                        }
                        TemplateFieldKind::Select => {
                            let current = fields
                                .custom_values
                                .get(&def.key)
                                .cloned()
                                .unwrap_or_else(|| def.default.clone());
                            custom_box = custom_box.child(
                                column()
                                    .gap_1()
                                    .child(small_label(label, colors.fg_muted))
                                    .child(row().flex_wrap().gap_1().children(
                                        def.options.iter().enumerate().map(|(i, option)| {
                                            let selected = *option == current;
                                            let field_key = key_name.clone();
                                            let chosen = option.clone();
                                            Button::new(
                                                gpui::SharedString::from(format!(
                                                    "tpl-select-{key_name}-{i}"
                                                )),
                                                option.clone(),
                                            )
                                            .size(ControlSize::Sm)
                                            .variant(if selected {
                                                ButtonVariant::Subtle
                                            } else {
                                                ButtonVariant::Ghost
                                            })
                                            .on_click(cx.listener(move |view, _, _, cx| {
                                                view.creation_fields
                                                    .custom_values
                                                    .insert(field_key.clone(), chosen.clone());
                                                cx.notify();
                                            }))
                                        }),
                                    )),
                            );
                        }
                        TemplateFieldKind::Checkbox => {
                            let checked = fields
                                .custom_values
                                .get(&def.key)
                                .is_some_and(|v| v == "true");
                            let field_key = key_name.clone();
                            let workspace = cx.weak_entity();
                            custom_box = custom_box.child(
                                row()
                                    .justify_between()
                                    .gap_2()
                                    .child(div().flex_1().min_w_0().text_size(px(13.)).child(label))
                                    .child(
                                        div().flex_shrink_0().child(
                                            Switch::new(
                                                gpui::SharedString::from(format!(
                                                    "tpl-check-{key_name}"
                                                )),
                                                checked,
                                            )
                                            .on_change(move |next, _, cx| {
                                                let _ = workspace.update(cx, |view, cx| {
                                                    view.creation_fields.custom_values.insert(
                                                        field_key.clone(),
                                                        if next { "true" } else { "false" }.into(),
                                                    );
                                                    cx.notify();
                                                });
                                            }),
                                        ),
                                    ),
                            );
                        }
                    }
                }
                body = body.child(custom_box);
            }
        }
        if form == Form::new_document(Kind::Manuscript) {
            let selected = fields
                .outline
                .as_ref()
                .and_then(|path| self.vault.as_ref()?.entries.get(path));
            let label = selected.map_or_else(|| "No outline".into(), |entry| entry.title.clone());
            body = body.child(self.creation_selector(Pick::Outline, label, compact, cx));
            if fields
                .initial
                .as_ref()
                .is_some_and(|field| !field.read(cx).is_empty())
            {
                body = body.child(div().text_size(px(12.)).text_color(colors.fg_muted).child(
                    "Manuscripts only link chapters. Switch back to keep your starting text.",
                ));
            }
        } else if let Some(initial) = &fields.initial {
            let initial_label = match form {
                Form::NewWiki | Form::NewCategory => "Description",
                Form::New(TemplateKey::Builtin(Kind::Outline)) => "Starting sections",
                _ => "Starting text",
            };
            let expanded = fields.expanded;
            let toggle = button(
                "creation-initial",
                initial_label,
                if expanded {
                    IconName::ChevronDown
                } else {
                    IconName::Plus
                },
                cx,
                move |view, window, cx| {
                    view.creation_fields.expanded = !expanded;
                    let field = if expanded {
                        &view.form_input
                    } else {
                        view.creation_fields.initial.as_ref().unwrap()
                    };
                    window.focus(&field.read(cx).focus().clone(), cx);
                    cx.notify();
                },
            );
            body = body
                .child(
                    row().child(
                        div()
                            .debug_selector(|| "creation-initial".into())
                            .child(toggle),
                    ),
                )
                .when(expanded, |body| body.child(Field::new(initial)));
        }
        body.child(self.creation_footer(form, compact, cx))
    }

    fn creation_footer(&self, form: Form, compact: bool, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let fields = &self.creation_fields;
        let title = self.form_input.read(cx).text().trim();
        let kind = match form {
            Form::New(key) => self.templates.get(key).view.kind(),
            _ => Kind::Text,
        };
        let path = fields
            .destination
            .as_ref()
            .zip(self.vault.as_ref())
            .filter(|_| !title.is_empty())
            .map(|(folder, vault)| vault.document_path(kind, folder, title));
        let missing_field = self.missing_required_field(form, cx);
        let error = self
            .form_error
            .clone()
            .or_else(|| path.as_ref()?.as_ref().err().map(ToString::to_string))
            .or(missing_field.clone());
        let disabled = title.is_empty()
            || path.as_ref().is_some_and(Result::is_err)
            || missing_field.is_some();
        row()
            .pt_2()
            .gap_2()
            .justify_end()
            .when(compact, |footer| footer.flex_col().items_end())
            .when_some(error, |footer, message| {
                footer.child(
                    div()
                        .min_w_0()
                        .when_else(compact, |d| d.w_full(), |d| d.flex_1())
                        .text_size(px(12.))
                        .text_color(colors.danger)
                        .child(message),
                )
            })
            .when(self.form_error.is_none(), |footer| {
                footer.when_some(path.and_then(Result::ok), |footer, path| {
                    let label = path.display().to_string();
                    footer.child(
                        row()
                            .min_w_0()
                            .gap_1()
                            .when_else(compact, |r| r.w_full(), |r| r.flex_1())
                            .id("creation-preview")
                            .debug_selector(|| "creation-preview".into())
                            .tooltip(Tooltip::text(label.clone()))
                            .child(icon(IconName::FileText, colors.fg_muted))
                            .child(
                                div()
                                    .truncate()
                                    .min_w_0()
                                    .text_size(px(12.))
                                    .text_color(colors.fg_muted)
                                    .child(label),
                            ),
                    )
                })
            })
            .child(
                div()
                    .flex_none()
                    .debug_selector(|| "creation-submit".into())
                    .child(
                        Button::new(
                            "submit-popup",
                            if compact { "Create chapter" } else { "Create" },
                        )
                        .disabled(disabled)
                        .size(ControlSize::Md)
                        .variant(ButtonVariant::Primary)
                        .on_click(cx.listener(|view, _, window, cx| view.submit_form(window, cx))),
                    ),
            )
    }

    fn creation_selector(
        &self,
        pick: Pick,
        value: String,
        compact: bool,
        cx: &Context<Self>,
    ) -> Div {
        let colors = &cx.theme().colors;
        let label = pick.label();
        let glyph = if pick == Pick::Outline {
            IconName::List
        } else {
            IconName::Folder
        };
        let detail = self
            .creation_fields
            .outline
            .as_ref()
            .filter(|_| pick == Pick::Outline)
            .map(|path| path.display().to_string());
        let tooltip = detail.clone().unwrap_or_else(|| value.clone());
        let control = row()
            .w_full()
            .h(px(if detail.is_some() { 48. } else { 36. }))
            .gap_2()
            .px_2()
            .rounded(corner_radius(cx))
            .child(icon(glyph, colors.fg_muted))
            .when(!compact, |row| {
                row.child(div().w(px(65.)).text_color(colors.fg_muted).child(label))
            })
            .child(
                column()
                    .min_w_0()
                    .flex_1()
                    .when(pick == Pick::Outline && detail.is_none(), |v| {
                        v.text_color(colors.fg_muted)
                    })
                    .child(div().truncate().child(value))
                    .when_some(detail, |c, path| {
                        c.child(
                            div()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(colors.fg_muted)
                                .child(path),
                        )
                    }),
            )
            .child(icon(IconName::ChevronDown, colors.fg_muted));
        self.creation_trigger(pick, format!("{label}  {tooltip}"), cx, control)
            .w_full()
    }
}
