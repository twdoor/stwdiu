use stwdiu_ui::theme::corner_radius;
use stwdiu_ui::controls::IconButton;
use stwdiu_ui::controls::Field;
use stwdiu_ui::layout::column;
use stwdiu_ui::layout::icon;
use stwdiu_ui::layout::row;
use stwdiu_ui::layout::small_label;
use std::{collections::HashMap, fs, path::PathBuf, sync::Arc};

use stwdiu_ui::controls::{Button, ButtonVariant, InputEvent, TextInput};
use stwdiu_ui::icons::IconName;
use stwdiu_ui::theme::{ActiveTheme, ControlSize};
use gpui::{
    AnyElement, App, AppContext, AvailableSpace, Bounds, Context, Entity, FontStyle, FontWeight,
    Keystroke, ParentElement, Role, SharedString, Styled, Subscription, TextRun, Window, canvas,
    div, fill, point, prelude::*, px, rgb, size,
};

use crate::{
    export::{
        ExportDocument, ExportFormat, ExportTemplate, FontCatalog, FontRole, FootnoteStyle,
        LayoutDocument, PageSize, ResolvedFontFamily, assemble_document, export_bytes,
        export_templates_dir, layout_document, load_export_templates_with_plugins,
        markdown::render_compiled_markdown,
    },
    vault::Kind,
};

use super::{
    Page, Workspace,
};

pub(super) struct ExportState {
    pub(super) path: PathBuf,
    pub(super) format: ExportFormat,
    pub(super) templates: Vec<ExportTemplate>,
    pub(super) template_error: Option<String>,
    pub(super) template_id: String,
    pub(super) font_family: String,
    pub(super) page_size_override: Option<PageSize>,
    pub(super) footnote_override: Option<FootnoteStyle>,
    pub(super) author_input: Entity<TextInput>,
    pub(super) subtitle_input: Entity<TextInput>,
    pub(super) font_search: Entity<TextInput>,
    pub(super) font_picker_open: bool,
    pub(super) mobile_show_options: bool,
    pub(super) page_index: usize,
    pub(super) exporting: bool,
    pub(super) exported_path: Option<PathBuf>,
    pub(super) error: Option<String>,
    pub(super) document: ExportDocument,
    pub(super) cached_key: Option<LayoutKey>,
    pub(super) cached_layout: Option<LayoutDocument>,
    pub(super) _subscriptions: Vec<Subscription>,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct LayoutKey {
    template_id: String,
    font_family: String,
    page_size_override: Option<PageSize>,
    footnote_override: Option<FootnoteStyle>,
    author: String,
    subtitle: String,
    has_catalog: bool,
}

impl ExportState {
    pub(super) fn effective_template(&self) -> ExportTemplate {
        let mut template = self
            .templates
            .iter()
            .find(|t| t.id == self.template_id)
            .or_else(|| self.templates.first())
            .cloned()
            .unwrap_or_default();
        if let Some(page_size) = self.page_size_override {
            template.page_size = page_size;
        }
        if let Some(style) = self.footnote_override {
            template.footnotes = style;
        }
        template
    }

    pub(super) fn effective_font<'a>(&'a self, template: &'a ExportTemplate) -> &'a str {
        if !self.font_family.trim().is_empty() {
            self.font_family.trim()
        } else if !template.body_font.trim().is_empty() {
            template.body_font.trim()
        } else {
            "DejaVu Serif"
        }
    }

    pub(super) fn ensure_layout(
        &mut self,
        catalog: Option<&FontCatalog>,
        cx: &App,
    ) -> &LayoutDocument {
        let author = self.author_input.read(cx).text().trim().to_owned();
        let subtitle = self.subtitle_input.read(cx).text().trim().to_owned();
        let key = LayoutKey {
            template_id: self.template_id.clone(),
            font_family: self.font_family.clone(),
            page_size_override: self.page_size_override,
            footnote_override: self.footnote_override,
            author: author.clone(),
            subtitle: subtitle.clone(),
            has_catalog: catalog.is_some(),
        };
        if self.cached_key.as_ref() != Some(&key) || self.cached_layout.is_none() {
            self.document.author = author;
            self.document.subtitle = subtitle;
            let template = self.effective_template();
            let font_name = self.effective_font(&template).to_owned();
            let fonts = catalog
                .map(|cat| cat.resolve(&font_name))
                .unwrap_or_else(|| ResolvedFontFamily {
                    family_name: font_name,
                    ..Default::default()
                });
            let layout = layout_document(&self.document, &template, &fonts);
            let max_page = layout.pages.len().saturating_sub(1);
            self.page_index = self.page_index.min(max_page);
            self.cached_layout = Some(layout);
            self.cached_key = Some(key);
        }
        self.cached_layout.as_ref().unwrap()
    }
}

impl Workspace {
    pub(super) fn refresh_export_templates(&mut self) {
        let plugin_export_templates = self.plugins.export_templates();
        for pane in &mut self.panes {
            let Some(state) = &mut pane.export else {
                continue;
            };
            let (templates, template_error) =
                load_export_templates_with_plugins(&self.config_dir, &plugin_export_templates);
            if !templates.iter().any(|t| t.id == state.template_id) {
                state.template_id = templates
                    .first()
                    .map(|t| t.id.clone())
                    .unwrap_or_else(|| "paper".into());
            }
            state.templates = templates;
            state.template_error = template_error;
            state.cached_key = None;
        }
    }

    pub(super) fn open_export_page(
        &mut self,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.panes[slot].document().map(PathBuf::from) else {
            return;
        };
        self.navigate(slot, Page::Export(path), window, cx);
    }

    pub(super) fn prepare_export_state(
        &mut self,
        slot: usize,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(vault) = &self.vault else { return };
        let Some(entry) = vault.entries.get(&path) else {
            return;
        };
        let entry_kind = entry.kind;

        // Collect live editor buffers from any open split pane so unsaved edits appear in Print Preview.
        let mut live_texts = HashMap::new();
        for pane in &self.panes {
            for (ed_path, editor) in &pane.editors {
                live_texts.insert(ed_path.clone(), editor.input.read(cx).text().to_owned());
            }
        }
        let cover_image = self.active_vault_history().and_then(|history| {
            history
                .cover_image()
                .map(|rel| vault.root.join(".twome").join(rel))
                .filter(|p| p.is_file())
        });
        let document = assemble_document(
            vault,
            &path,
            &live_texts,
            String::new(),
            String::new(),
            cover_image,
        );

        let plugin_export_templates = self.plugins.export_templates();
        let (templates, template_error) =
            load_export_templates_with_plugins(&self.config_dir, &plugin_export_templates);
        let default_template = if entry_kind == Kind::Manuscript {
            "novel"
        } else {
            "paper"
        };
        let template_id = if templates.iter().any(|t| t.id == default_template) {
            default_template.to_owned()
        } else {
            templates
                .first()
                .map(|t| t.id.clone())
                .unwrap_or_else(|| "paper".into())
        };

        let author_input = cx.new(|cx| TextInput::new(window, cx).placeholder("Author (optional)", window, cx));
        let subtitle_input =
            cx.new(|cx| TextInput::new(window, cx).placeholder("Subtitle (optional)", window, cx));
        let font_search = cx.new(|cx| TextInput::new(window, cx).placeholder("Filter fonts", window, cx));

        let s1 = cx.subscribe(&author_input, move |view, _, event: &InputEvent, cx| {
            if *event == InputEvent::Changed {
                if let Some(state) = &mut view.panes[slot].export {
                    state.cached_key = None;
                }
                cx.notify();
            }
        });
        let s2 = cx.subscribe(&subtitle_input, move |view, _, event: &InputEvent, cx| {
            if *event == InputEvent::Changed {
                if let Some(state) = &mut view.panes[slot].export {
                    state.cached_key = None;
                }
                cx.notify();
            }
        });
        let s3 = cx.subscribe(&font_search, |_, _, event: &InputEvent, cx| {
            if *event == InputEvent::Changed {
                cx.notify();
            }
        });

        let mut state = ExportState {
            path,
            format: ExportFormat::Pdf,
            templates,
            template_error,
            template_id,
            font_family: self.appearance.typography.writing_font.clone(),
            page_size_override: None,
            footnote_override: None,
            author_input,
            subtitle_input,
            font_search,
            font_picker_open: false,
            mobile_show_options: false,
            page_index: 0,
            exporting: false,
            exported_path: None,
            error: None,
            document,
            cached_key: None,
            cached_layout: None,
            _subscriptions: vec![s1, s2, s3],
        };
        state.ensure_layout(self.export_fonts.as_deref(), cx);
        self.panes[slot].export = Some(state);

        // Lazily load system + user fonts for exact PDF/EPUB metrics & embedding.
        if self.export_fonts.is_none() && self._export_font_task.is_none() {
            let config_dir = self.config_dir.clone();
            self._export_font_task = Some(cx.spawn(async move |view, cx| {
                let catalog = cx
                    .background_executor()
                    .spawn(async move { Arc::new(FontCatalog::load(&config_dir)) })
                    .await;
                let _ = view.update(cx, |view, cx| {
                    view.export_fonts = Some(catalog);
                    view._export_font_task = None;
                    let cat = view.export_fonts.clone();
                    for pane in &mut view.panes {
                        if let Some(state) = &mut pane.export {
                            state.cached_key = None;
                            state.ensure_layout(cat.as_deref(), cx);
                        }
                    }
                    cx.notify();
                });
            }));
        }
    }

    pub(super) fn export_page_key(
        &mut self,
        slot: usize,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(state) = &mut self.panes[slot].export else {
            return false;
        };
        if state.author_input.read(cx).focus().is_focused(window)
            || state.subtitle_input.read(cx).focus().is_focused(window)
            || state.font_search.read(cx).focus().is_focused(window)
        {
            if key.key == "escape" && !key.modifiers.modified() {
                state.font_picker_open = false;
                window.focus(&self.focus, cx);
                cx.notify();
                return true;
            }
            return false;
        }
        if key.modifiers.modified() {
            return false;
        }
        match key.key.as_str() {
            "left" | "pageup" => {
                if state.page_index > 0 {
                    state.page_index -= 1;
                    cx.notify();
                }
                true
            }
            "right" | "pagedown" => {
                let pages = state.cached_layout.as_ref().map_or(1, |l| l.pages.len());
                if state.page_index + 1 < pages {
                    state.page_index += 1;
                    cx.notify();
                }
                true
            }
            "escape" => {
                if state.font_picker_open {
                    state.font_picker_open = false;
                    cx.notify();
                } else if !self.panes[slot].history.is_empty() {
                    self.travel(slot, false, window, cx);
                }
                true
            }
            _ => false,
        }
    }

    pub(super) fn trigger_export(
        &mut self,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let catalog_ref = self.export_fonts.clone();
        let Some(state) = &mut self.panes[slot].export else {
            return;
        };
        state.ensure_layout(catalog_ref.as_deref(), cx);
        let format = state.format;
        let template = state.effective_template();
        let mut doc = state.document.clone();
        doc.author = state.author_input.read(cx).text().trim().to_owned();
        doc.subtitle = state.subtitle_input.read(cx).text().trim().to_owned();
        let font_name = state.effective_font(&template).to_owned();
        let target_path = state.path.clone();
        let fonts_catalog = self.export_fonts.clone();
        let config_dir = self.config_dir.clone();
        let language = self.effective_spellcheck_language().to_owned();

        let safe_stem: String = doc
            .title
            .chars()
            .map(|c| {
                if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                    '-'
                } else {
                    c
                }
            })
            .collect();
        let safe_stem = if safe_stem.trim().is_empty() {
            "export".to_owned()
        } else {
            safe_stem.trim().to_owned()
        };
        let suggested = format!("{safe_stem}.{}", format.extension());

        // On Android, export directly into the vault's `Exports/` folder (via SAF for linked
        // vaults, or local storage for on-device vaults) so the file is immediately available.
        if let Some((remote, vault_root, cache_dir)) = self.mobile_export_target() {
            if let Some(state) = &mut self.panes[slot].export
                && state.path == target_path
            {
                state.exporting = true;
                state.error = None;
                state.exported_path = None;
            }
            cx.notify();
            let rel_path = PathBuf::from("Exports").join(&suggested);
            cx.spawn_in(window, async move |view, cx| {
                let rel_clone = rel_path.clone();
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        let catalog = fonts_catalog
                            .unwrap_or_else(|| Arc::new(FontCatalog::load(&config_dir)));
                        let fonts = catalog.resolve(&font_name);
                        let bytes = export_bytes(format, &doc, &template, &fonts, &language)?;
                        if let Some((provider, tree)) = remote {
                            fs::create_dir_all(&cache_dir)?;
                            let tmp = cache_dir.join(&suggested);
                            fs::write(&tmp, &bytes)?;
                            let res = provider.export_file(
                                &tree,
                                &rel_clone,
                                &tmp,
                                format.mime_type(),
                            );
                            let _ = fs::remove_file(&tmp);
                            res?;
                        } else {
                            let dest = vault_root.join(&rel_clone);
                            if let Some(parent) = dest.parent() {
                                fs::create_dir_all(parent)?;
                            }
                            fs::write(&dest, &bytes)?;
                        }
                        Ok::<PathBuf, anyhow::Error>(rel_clone)
                    })
                    .await;
                let _ = view.update(cx, |view, cx| {
                    if let Some(state) = &mut view.panes[slot].export
                        && state.path == target_path
                    {
                        state.exporting = false;
                        match result {
                            Ok(path) => {
                                state.exported_path = Some(path);
                                state.error = None;
                            }
                            Err(err) => {
                                state.error = Some(format!("{err:#}"));
                            }
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
            return;
        }

        let start_dir = self
            .vault
            .as_ref()
            .map(|v| v.root.clone())
            .or_else(dirs::document_dir)
            .unwrap_or_else(|| PathBuf::from("."));

        let receiver = cx.prompt_for_new_path(&start_dir, Some(&suggested));
        cx.spawn_in(window, async move |view, cx| {
            let Ok(Ok(Some(mut destination))) = receiver.await else {
                return;
            };
            if destination.extension().is_none() {
                destination.set_extension(format.extension());
            }
            let _ = view.update(cx, |view, cx| {
                if let Some(state) = &mut view.panes[slot].export
                    && state.path == target_path
                {
                    state.exporting = true;
                    state.error = None;
                    state.exported_path = None;
                }
                cx.notify();
            });
            let dest_clone = destination.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let catalog = fonts_catalog
                        .unwrap_or_else(|| Arc::new(FontCatalog::load(&config_dir)));
                    let fonts = catalog.resolve(&font_name);
                    let bytes = export_bytes(format, &doc, &template, &fonts, &language)?;
                    fs::write(&dest_clone, bytes)?;
                    Ok::<PathBuf, anyhow::Error>(dest_clone)
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                if let Some(state) = &mut view.panes[slot].export
                    && state.path == target_path
                {
                    state.exporting = false;
                    match result {
                        Ok(path) => {
                            state.exported_path = Some(path);
                            state.error = None;
                        }
                        Err(err) => {
                            state.error = Some(format!("{err:#}"));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn export_header_controls(
        &self,
        slot: usize,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let state = self.panes[slot].export.as_ref()?;
        let label = if state.exporting {
            "Exporting…".to_owned()
        } else {
            format!("Export {}", state.format.label())
        };
        Some(
            Button::new(("export-submit", slot), label)
                .icon(IconName::Download)
                .size(ControlSize::Sm)
                .variant(ButtonVariant::Primary)
                .disabled(state.exporting)
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.trigger_export(slot, window, cx);
                }))
                .into_any_element(),
        )
    }

    pub(super) fn export_page(
        &self,
        slot: usize,
        pane_width: f32,
        cx: &Context<Self>,
    ) -> AnyElement {
        let Some(state) = &self.panes[slot].export else {
            return div().flex_1().into_any_element();
        };

        let colors = cx.theme().colors.clone();
        let format = state.format;
        let template = state.effective_template();
        let active_template_id = state.template_id.clone();
        let templates = state.templates.clone();
        let font_name = state.effective_font(&template).to_owned();
        let page_size_override = state.page_size_override;
        let active_page_size = template.page_size;
        let footnote_override = state.footnote_override;
        let active_footnote = template.footnotes;
        let page_index = state.page_index;
        let total_pages = state.cached_layout.as_ref().map_or(1, |l| l.pages.len());
        let font_picker_open = state.font_picker_open;
        let exported_path = state.exported_path.clone();
        let error = state.error.clone().or_else(|| state.template_error.clone());
        let author_input = state.author_input.clone();
        let subtitle_input = state.subtitle_input.clone();
        let font_search = state.font_search.clone();
        let compiled_md = (format == ExportFormat::Markdown)
            .then(|| render_compiled_markdown(&state.document, &template));
        let layout_for_preview = state.cached_layout.clone();

        let narrow = pane_width < 600.;
        let raw_paths = self.platform().raw_paths;
        let show_options = state.mobile_show_options;

        // Font list filtered by font_search.
        let font_query = font_search.read(cx).text().trim().to_lowercase();
        let font_list: Vec<String> = self
            .export_fonts
            .as_ref()
            .map(|c| c.families().to_vec())
            .unwrap_or_else(|| {
                self.font_choices
                    .iter()
                    .map(|c| c.value.to_string())
                    .collect()
            })
            .into_iter()
            .filter(|name| font_query.is_empty() || name.to_lowercase().contains(&font_query))
            .take(50)
            .collect();

        // Left settings rail (or full-width scrollable options tab on narrow phones).
        let controls = column()
            .id(("export-controls", slot))
            .when_else(
                narrow,
                |c| c.flex_1().w_full(),
                |c| {
                    c.w(gpui::relative(0.38))
                        .min_w(px(224.))
                        .max_w(px(284.))
                        .flex_shrink_0()
                        .border_r_1()
                        .border_color(colors.border)
                },
            )
            .h_full()
            .min_h_0()
            .overflow_y_scroll()
            .px_4()
            .py_3()
            .gap_4()
            .child(
                column()
                    .gap_1p5()
                    .child(small_label("Format", colors.accent))
                    .child(
                        row()
                            .flex_wrap()
                            .gap_1()
                            .children(ExportFormat::ALL.map(|fmt| {
                                let active = fmt == format;
                                Button::new(("export-fmt", slot * 16 + fmt as usize), fmt.label())
                                    .size(ControlSize::Sm)
                                    .variant(if active {
                                        ButtonVariant::Subtle
                                    } else {
                                        ButtonVariant::Ghost
                                    })
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        if let Some(state) = &mut view.panes[slot].export {
                                            state.format = fmt;
                                            if fmt == ExportFormat::Markdown {
                                                state.font_picker_open = false;
                                            }
                                            state.exported_path = None;
                                            state.error = None;
                                        }
                                        cx.notify();
                                    }))
                            })),
                    ),
            )
            .when(format != ExportFormat::Markdown, |col| {
                col.child(
                    column()
                        .gap_1p5()
                        .child(
                            row()
                                .justify_between()
                                .child(small_label("Style template", colors.accent))
                                .when(raw_paths, |r| {
                                    r.child(
                                        IconButton::new(
                                            ("export-templates-folder", slot),
                                            IconName::FolderOpen,
                                        )
                                        .size(ControlSize::Sm)
                                        .tooltip("Open export-templates folder")
                                        .on_click(cx.listener(|view, _, _, cx| {
                                            let dir = export_templates_dir(&view.config_dir);
                                            let _ = fs::create_dir_all(&dir);
                                            cx.reveal_path(&dir);
                                        })),
                                    )
                                }),
                        )
                        .child(column().gap_1().children(templates.into_iter().map(|tmpl| {
                            let selected = tmpl.id == active_template_id;
                            let id = tmpl.id.clone();
                            let meta = format!(
                                "{} · {} col · {}",
                                tmpl.page_size.label(),
                                tmpl.columns,
                                tmpl.footnotes.label()
                            );
                            column()
                                .id(SharedString::from(format!("export-tmpl-{slot}-{id}")))
                                .debug_selector(move || format!("export-template-{}", tmpl.id))
                                .role(Role::Button)
                                .px_2p5()
                                .py_1p5()
                                .rounded(corner_radius(cx))
                                .cursor_pointer()
                                .when(selected, |el| el.bg(colors.active))
                                .when(!selected, |el| el.hover(|s| s.bg(colors.hover)))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    if let Some(state) = &mut view.panes[slot].export {
                                        state.template_id = id.clone();
                                        state.page_size_override = None;
                                        state.footnote_override = None;
                                        state.cached_key = None;
                                        state.page_index = 0;
                                    }
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(if selected {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .child(tmpl.name),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(colors.fg_muted)
                                        .truncate()
                                        .child(meta),
                                )
                        }))),
                )
                .when(format == ExportFormat::Pdf, |col| {
                    col.child(
                        column()
                            .gap_1p5()
                            .child(small_label("Paper size", colors.accent))
                            .child(
                                row()
                                    .flex_wrap()
                                    .gap_1()
                                    .children(PageSize::PRESETS.into_iter().map(|size| {
                                        let selected = active_page_size == size;
                                        Button::new(
                                            ("export-paper-size", slot * 16 + size as usize),
                                            size.label(),
                                        )
                                        .size(ControlSize::Sm)
                                        .variant(if selected {
                                            ButtonVariant::Subtle
                                        } else {
                                            ButtonVariant::Ghost
                                        })
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            if let Some(state) = &mut view.panes[slot].export {
                                                state.page_size_override =
                                                    if page_size_override == Some(size) {
                                                        None
                                                    } else {
                                                        Some(size)
                                                    };
                                                state.cached_key = None;
                                                state.page_index = 0;
                                            }
                                            cx.notify();
                                        }))
                                    })),
                            ),
                    )
                })
                .child(
                    column()
                        .gap_1p5()
                        .child(small_label("Font", colors.accent))
                        .child(
                            div()
                                .id(("export-font-trigger", slot))
                                .debug_selector(|| "export-font-trigger".into())
                                .role(Role::Button)
                                .px_2p5()
                                .py_1p5()
                                .rounded(corner_radius(cx))
                                .bg(colors.surface)
                                .hover(|s| s.bg(colors.hover))
                                .cursor_pointer()
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    if let Some(state) = &mut view.panes[slot].export {
                                        state.font_picker_open = !state.font_picker_open;
                                        if state.font_picker_open {
                                            let focus = state.font_search.read(cx).focus().clone();
                                            window.focus(&focus, cx);
                                        }
                                    }
                                    cx.notify();
                                }))
                                .child(
                                    row()
                                        .justify_between()
                                        .gap_2()
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_size(px(13.))
                                                .child(font_name.clone()),
                                        )
                                        .child(icon(IconName::ChevronDown, colors.fg_muted)),
                                ),
                        )
                        .when(font_picker_open, |col| {
                            col.child(
                                column()
                                    .gap_1()
                                    .p_1p5()
                                    .rounded(corner_radius(cx))
                                    .bg(colors.surface)
                                    .border_1()
                                    .border_color(colors.border)
                                    .child(Field::new(&font_search).compact().clearable())
                                    .child(
                                        column()
                                            .id(("export-font-list", slot))
                                            .max_h(px(180.))
                                            .overflow_y_scroll()
                                            .children(font_list.into_iter().map(|family| {
                                                let active = family == font_name;
                                                let pick = family.clone();
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "exp-font-{slot}-{family}"
                                                    )))
                                                    .px_2()
                                                    .py_1()
                                                    .rounded(px(4.))
                                                    .text_size(px(12.))
                                                    .cursor_pointer()
                                                    .when(active, |el| el.bg(colors.active))
                                                    .when(!active, |el| {
                                                        el.hover(|s| s.bg(colors.hover))
                                                    })
                                                    .on_click(cx.listener(
                                                        move |view, _, _, cx| {
                                                            if let Some(state) =
                                                                &mut view.panes[slot].export
                                                            {
                                                                state.font_family = pick.clone();
                                                                state.font_picker_open = false;
                                                                state.cached_key = None;
                                                            }
                                                            cx.notify();
                                                        },
                                                    ))
                                                    .child(family)
                                            })),
                                    ),
                            )
                        }),
                )
            })
            .child(
                column()
                    .gap_1p5()
                    .child(small_label("Footnotes & sources", colors.accent))
                    .child(
                        row()
                            .flex_wrap()
                            .gap_1()
                            .when_else(
                                format == ExportFormat::Markdown,
                                |r| {
                                    r.children(
                                        [
                                            (
                                                FootnoteStyle::Endnotes,
                                                "Standard [^1]",
                                                active_footnote != FootnoteStyle::IeeeReferences,
                                            ),
                                            (
                                                FootnoteStyle::IeeeReferences,
                                                "IEEE [1]",
                                                active_footnote == FootnoteStyle::IeeeReferences,
                                            ),
                                        ]
                                        .map(|(style, label, selected)| {
                                            Button::new(
                                                ("export-fn-md", slot * 16 + style as usize),
                                                label,
                                            )
                                            .size(ControlSize::Sm)
                                            .variant(if selected {
                                                ButtonVariant::Subtle
                                            } else {
                                                ButtonVariant::Ghost
                                            })
                                            .on_click(cx.listener(move |view, _, _, cx| {
                                                if let Some(state) = &mut view.panes[slot].export {
                                                    state.footnote_override = Some(style);
                                                    state.cached_key = None;
                                                }
                                                cx.notify();
                                            }))
                                        }),
                                    )
                                },
                                |r| {
                                    r.children(
                                        [
                                            (FootnoteStyle::Page, "Page"),
                                            (FootnoteStyle::Endnotes, "Endnotes"),
                                            (FootnoteStyle::IeeeReferences, "IEEE [1]"),
                                        ]
                                        .map(|(style, label)| {
                                            let selected = active_footnote == style;
                                            Button::new(
                                                ("export-fn", slot * 16 + style as usize),
                                                label,
                                            )
                                            .size(ControlSize::Sm)
                                            .variant(if selected {
                                                ButtonVariant::Subtle
                                            } else {
                                                ButtonVariant::Ghost
                                            })
                                            .on_click(cx.listener(move |view, _, _, cx| {
                                                if let Some(state) = &mut view.panes[slot].export {
                                                    state.footnote_override =
                                                        if footnote_override == Some(style) {
                                                            None
                                                        } else {
                                                            Some(style)
                                                        };
                                                    state.cached_key = None;
                                                }
                                                cx.notify();
                                            }))
                                        }),
                                    )
                                },
                            ),
                    ),
            )
            .child(
                column()
                    .gap_1p5()
                    .child(small_label("Metadata", colors.accent))
                    .child(Field::new(&author_input).compact().clearable())
                    .child(Field::new(&subtitle_input).compact().clearable()),
            )
            .when_some(error.clone(), |col, err| {
                col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.danger)
                        .child(err),
                )
            })
            .when_some(exported_path.clone(), |col, path| {
                let reveal_path = path.clone();
                let label = if raw_paths {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("file");
                    format!("Saved {name}")
                } else {
                    format!("Saved {}", path.display())
                };
                col.child(
                    row()
                        .gap_1()
                        .justify_between()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(colors.accent)
                                .child(label),
                        )
                        .when(raw_paths, |r| {
                            r.child(
                                Button::new(("reveal-export", slot), "Reveal")
                                    .size(ControlSize::Sm)
                                    .variant(ButtonVariant::Ghost)
                                    .on_click(move |_, _, cx| cx.reveal_path(&reveal_path)),
                            )
                        }),
                )
            });

        // Right full-height Print Preview pane.
        let preview_area = match format {
            ExportFormat::Markdown => column()
                .id(("export-md-preview", slot))
                .flex_1()
                .min_w_0()
                .h_full()
                .min_h_0()
                .p_6()
                .overflow_y_scroll()
                .child(
                    div()
                        .max_w(px(740.))
                        .text_size(px(13.))
                        .line_height(px(21.))
                        .text_color(colors.fg)
                        .child(compiled_md.unwrap_or_default()),
                )
                .into_any_element(),
            ExportFormat::Pdf | ExportFormat::Epub => {
                let current_page = layout_for_preview.as_ref().and_then(|layout| {
                    let page = layout
                        .pages
                        .get(page_index.min(layout.pages.len().saturating_sub(1)))?;
                    Some((layout.page_width, layout.page_height, page.clone()))
                });
                let displayed_page_num = current_page.as_ref().map_or(1, |(_, _, p)| p.number);
                let page_el = current_page
                    .map(|(w, h, page)| render_paper_preview(w, h, page, font_name))
                    .unwrap_or_else(|| div().into_any_element());

                column()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .min_h_0()
                    .p_4()
                    .gap_3()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex_1()
                            .w_full()
                            .min_h_0()
                            .overflow_hidden()
                            .debug_selector(|| "export-print-preview".into())
                            .child(page_el),
                    )
                    .child(
                        row()
                            .flex_shrink_0()
                            .max_w_full()
                            .gap_2()
                            .items_center()
                            .child(
                                IconButton::new(("preview-prev-page", slot), IconName::ChevronLeft)
                                    .size(ControlSize::Sm)
                                    .tooltip("Previous page (Left)")
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        if let Some(state) = &mut view.panes[slot].export
                                            && state.page_index > 0
                                        {
                                            state.page_index -= 1;
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(colors.fg_muted)
                                    .min_w_0()
                                    .text_center()
                                    .debug_selector(|| "export-page-counter".into())
                                    .child(format!(
                                        "Page {} of {}{}",
                                        displayed_page_num,
                                        total_pages.max(1),
                                        if format == ExportFormat::Epub {
                                            " · EPUB reflows on e-readers"
                                        } else {
                                            ""
                                        }
                                    )),
                            )
                            .child(
                                IconButton::new(
                                    ("preview-next-page", slot),
                                    IconName::ChevronRight,
                                )
                                .size(ControlSize::Sm)
                                .tooltip("Next page (Right)")
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    if let Some(state) = &mut view.panes[slot].export {
                                        let max = state
                                            .cached_layout
                                            .as_ref()
                                            .map_or(0, |l| l.pages.len().saturating_sub(1));
                                        if state.page_index < max {
                                            state.page_index += 1;
                                            cx.notify();
                                        }
                                    }
                                })),
                            ),
                    )
                    .into_any_element()
            }
        };

        if narrow {
            let status_banner = error
                .map(|err| {
                    div()
                        .px_4()
                        .py_1()
                        .text_size(px(12.))
                        .text_color(colors.danger)
                        .child(err)
                })
                .or_else(|| {
                    exported_path.map(|path| {
                        div()
                            .px_4()
                            .py_1()
                            .text_size(px(12.))
                            .text_color(colors.accent)
                            .child(format!("Saved {}", path.display()))
                    })
                });
            return column()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .debug_selector(|| "export-page".into())
                .child(
                    row()
                        .px_3()
                        .py_2()
                        .gap_2()
                        .border_b_1()
                        .border_color(colors.border)
                        .child(
                            Button::new(("export-tab-preview", slot), "Preview")
                                .size(ControlSize::Sm)
                                .variant(if !show_options {
                                    ButtonVariant::Subtle
                                } else {
                                    ButtonVariant::Ghost
                                })
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    if let Some(state) = &mut view.panes[slot].export {
                                        state.mobile_show_options = false;
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new(
                                ("export-tab-options", slot),
                                if format == ExportFormat::Markdown {
                                    "Options"
                                } else {
                                    "Style & font"
                                },
                            )
                                .size(ControlSize::Sm)
                                .variant(if show_options {
                                    ButtonVariant::Subtle
                                } else {
                                    ButtonVariant::Ghost
                                })
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    if let Some(state) = &mut view.panes[slot].export {
                                        state.mobile_show_options = true;
                                    }
                                    cx.notify();
                                })),
                        ),
                )
                .children(status_banner)
                .child(if show_options {
                    controls.into_any_element()
                } else {
                    preview_area
                })
                .into_any_element();
        }

        row()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .items_stretch()
            .debug_selector(|| "export-page".into())
            .child(controls)
            .child(preview_area)
            .into_any_element()
    }
}

fn render_paper_preview(
    page_w: f32,
    page_h: f32,
    page: crate::export::layout::LayoutPage,
    font_family: String,
) -> AnyElement {
    // The preview gets the space left by the options, status and page controls.
    // Fit the whole page there, including in landscape and split views.
    canvas(
        move |bounds, window, cx| {
            let scale = (f32::from(bounds.size.width) / page_w)
                .min(f32::from(bounds.size.height) / page_h)
                .min(1.5);
            if scale <= 0. {
                return None;
            }
            let size = size(px(page_w * scale), px(page_h * scale));
            let origin = Bounds::centered_at(bounds.center(), size).origin;
            let mut paper = preview_sheet(page, font_family, scale);
            paper.prepaint_as_root(origin, size.map(AvailableSpace::Definite), window, cx);
            Some(paper)
        },
        |_, paper, window, cx| {
            if let Some(mut paper) = paper {
                paper.paint(window, cx);
            }
        },
    )
    .size_full()
    .into_any_element()
}

fn preview_sheet(
    page: crate::export::layout::LayoutPage,
    font_family: String,
    scale: f32,
) -> AnyElement {
    let family: SharedString = if font_family.is_empty() {
        "DejaVu Serif".into()
    } else {
        font_family.into()
    };

    div()
        .debug_selector(|| "export-paper".into())
        .size_full()
        .bg(rgb(0xffffff))
        .border_1()
        .border_color(rgb(0xd8d5ce))
        .shadow_lg()
        .relative()
        .overflow_hidden()
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| {
                    let origin = bounds.origin;
                    let text_system = window.text_system().clone();

                    for rect in &page.rects {
                        let g = (rect.gray.clamp(0.0, 1.0) * 255.0) as u32;
                        let color = rgb((g << 16) | (g << 8) | g);
                        let b = Bounds::new(
                            origin + point(px(rect.x * scale), px(rect.y * scale)),
                            size(px(rect.width * scale), px(rect.height * scale)),
                        );
                        window.paint_quad(fill(b, color));
                    }

                    for rule in &page.rules {
                        let g = (rule.gray.clamp(0.0, 1.0) * 255.0) as u32;
                        let color = rgb((g << 16) | (g << 8) | g);
                        let dx = (rule.x2 - rule.x1).abs();
                        let dy = (rule.y2 - rule.y1).abs();
                        let t = (rule.thickness * scale).max(1.0);
                        let b = if dx >= dy {
                            Bounds::new(
                                origin
                                    + point(
                                        px(rule.x1.min(rule.x2) * scale),
                                        px(rule.y1 * scale - t * 0.5),
                                    ),
                                size(px(dx * scale), px(t)),
                            )
                        } else {
                            Bounds::new(
                                origin
                                    + point(
                                        px(rule.x1 * scale - t * 0.5),
                                        px(rule.y1.min(rule.y2) * scale),
                                    ),
                                size(px(t), px(dy * scale)),
                            )
                        };
                        window.paint_quad(fill(b, color));
                    }

                    for img in &page.images {
                        let b = Bounds::new(
                            origin + point(px(img.x * scale), px(img.y * scale)),
                            size(px(img.width * scale), px(img.height * scale)),
                        );
                        window.paint_quad(fill(b, rgb(0xebe8e1)));
                    }

                    let ink = gpui::Hsla::from(rgb(0x18181b));
                    let muted_ink = gpui::Hsla::from(rgb(0x63636a));

                    for line in &page.lines {
                        for run in &line.runs {
                            let font_px = px(run.font_size * scale);
                            let mut font = gpui::font(if run.face == FontRole::Mono {
                                SharedString::from("DejaVu Sans Mono")
                            } else {
                                family.clone()
                            });
                            if matches!(run.face, FontRole::Bold | FontRole::BoldItalic) {
                                font.weight = FontWeight::BOLD;
                            }
                            if matches!(run.face, FontRole::Italic | FontRole::BoldItalic) {
                                font.style = FontStyle::Italic;
                            }
                            let color = if run.muted { muted_ink } else { ink };
                            let text_run = TextRun {
                                len: run.text.len(),
                                font,
                                color,
                                background_color: None,
                                underline: None,
                                strikethrough: run.strike.then(|| gpui::StrikethroughStyle {
                                    thickness: px(0.8),
                                    color: Some(muted_ink),
                                }),
                            };
                            let shaped = text_system.shape_line(
                                run.text.clone().into(),
                                font_px,
                                &[text_run],
                                None,
                            );
                            let top_y = (line.y + run.y_offset - run.font_size * 0.85) * scale;
                            let pos = origin + point(px(run.x * scale), px(top_y));
                            let _ = shaped.paint(
                                pos,
                                font_px * 1.15,
                                gpui::TextAlign::Left,
                                None,
                                window,
                                cx,
                            );
                        }
                    }
                },
            )
            .size_full(),
        )
        .into_any_element()
}
