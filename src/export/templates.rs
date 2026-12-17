use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PageSize {
    #[default]
    A4,
    Letter,
    Trade,
    Digest,
    Custom,
}

impl PageSize {
    pub fn dimensions_pt(self, custom_w: Option<f32>, custom_h: Option<f32>) -> (f32, f32) {
        match self {
            Self::A4 => (595.28, 841.89),
            Self::Letter => (612.0, 792.0),
            Self::Trade => (432.0, 648.0),   // 6 × 9 in trade paperback
            Self::Digest => (396.0, 612.0),  // 5.5 × 8.5 in digest
            Self::Custom => (
                custom_w.unwrap_or(595.28).clamp(216.0, 1440.0),
                custom_h.unwrap_or(841.89).clamp(288.0, 2000.0),
            ),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::A4 => "A4",
            Self::Letter => "US Letter",
            Self::Trade => "6 × 9 in",
            Self::Digest => "5.5 × 8.5 in",
            Self::Custom => "Custom",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HeadingNumbering {
    #[default]
    None,
    Decimal,
    Ieee,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FootnoteStyle {
    #[default]
    Page,
    Endnotes,
    IeeeReferences,
}

impl FootnoteStyle {
    pub fn label(self) -> &'static str {
        match self {
            Self::Page => "Page footnotes",
            Self::Endnotes => "Endnotes",
            Self::IeeeReferences => "IEEE [1] references",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct ExportTemplate {
    pub id: String,
    pub name: String,
    pub description: String,
    pub page_size: PageSize,
    pub page_width_pt: Option<f32>,
    pub page_height_pt: Option<f32>,
    pub margin_top: f32,
    pub margin_bottom: f32,
    pub margin_left: f32,
    pub margin_right: f32,
    pub columns: u8,
    pub column_gap: f32,
    pub body_font: String,
    pub heading_font: String,
    pub font_size: f32,
    pub line_height: f32,
    pub paragraph_indent: f32,
    pub paragraph_spacing: f32,
    pub justify: bool,
    pub chapter_break: bool,
    pub title_span_columns: bool,
    pub center_title: bool,
    pub number_headings: HeadingNumbering,
    pub scene_break: String,
    pub footnotes: FootnoteStyle,
    pub page_numbers: bool,
    pub running_header: bool,
    #[serde(skip)]
    pub extra_css: Option<String>,
    #[serde(skip)]
    pub builtin: bool,
}

impl Default for ExportTemplate {
    fn default() -> Self {
        Self {
            id: "custom".into(),
            name: "Custom".into(),
            description: String::new(),
            page_size: PageSize::A4,
            page_width_pt: None,
            page_height_pt: None,
            margin_top: 64.0,
            margin_bottom: 64.0,
            margin_left: 64.0,
            margin_right: 64.0,
            columns: 1,
            column_gap: 18.0,
            body_font: String::new(),
            heading_font: String::new(),
            font_size: 11.0,
            line_height: 1.42,
            paragraph_indent: 0.0,
            paragraph_spacing: 6.0,
            justify: false,
            chapter_break: true,
            title_span_columns: true,
            center_title: false,
            number_headings: HeadingNumbering::None,
            scene_break: "* * *".into(),
            footnotes: FootnoteStyle::Page,
            page_numbers: true,
            running_header: false,
            extra_css: None,
            builtin: false,
        }
    }
}

impl ExportTemplate {
    pub fn dimensions_pt(&self) -> (f32, f32) {
        self.page_size
            .dimensions_pt(self.page_width_pt, self.page_height_pt)
    }

    pub fn sanitized(mut self) -> Self {
        self.columns = self.columns.clamp(1, 2);
        self.font_size = self.font_size.clamp(7.0, 24.0);
        self.line_height = self.line_height.clamp(1.0, 2.6);
        self.margin_top = self.margin_top.clamp(24.0, 144.0);
        self.margin_bottom = self.margin_bottom.clamp(24.0, 144.0);
        self.margin_left = self.margin_left.clamp(24.0, 144.0);
        self.margin_right = self.margin_right.clamp(24.0, 144.0);
        self.column_gap = self.column_gap.clamp(8.0, 48.0);
        self
    }
}

pub fn export_templates_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("export-templates")
}

pub fn builtin_templates() -> Vec<ExportTemplate> {
    vec![
        ExportTemplate {
            id: "novel".into(),
            name: "Novel".into(),
            description: "6 × 9 in trade paperback, serif prose with indented paragraphs".into(),
            page_size: PageSize::Trade,
            margin_top: 56.0,
            margin_bottom: 58.0,
            margin_left: 52.0,
            margin_right: 52.0,
            columns: 1,
            font_size: 10.5,
            line_height: 1.45,
            paragraph_indent: 18.0,
            paragraph_spacing: 1.5,
            justify: true,
            chapter_break: true,
            center_title: true,
            scene_break: "◇  ◇  ◇".into(),
            footnotes: FootnoteStyle::Endnotes,
            page_numbers: true,
            running_header: true,
            builtin: true,
            ..Default::default()
        },
        ExportTemplate {
            id: "paper".into(),
            name: "Clean Paper".into(),
            description: "A4 single-column essay or report with page-bottom footnotes".into(),
            page_size: PageSize::A4,
            margin_top: 66.0,
            margin_bottom: 66.0,
            margin_left: 66.0,
            margin_right: 66.0,
            columns: 1,
            font_size: 11.0,
            line_height: 1.42,
            paragraph_indent: 0.0,
            paragraph_spacing: 7.0,
            justify: true,
            chapter_break: false,
            center_title: false,
            scene_break: "—".into(),
            footnotes: FootnoteStyle::Page,
            page_numbers: true,
            running_header: false,
            builtin: true,
            ..Default::default()
        },
        ExportTemplate {
            id: "ieee".into(),
            name: "IEEE Paper".into(),
            description: "Two-column IEEE conference layout with numbered [1] references".into(),
            page_size: PageSize::Letter,
            margin_top: 54.0,
            margin_bottom: 54.0,
            margin_left: 45.0,
            margin_right: 45.0,
            columns: 2,
            column_gap: 18.0,
            font_size: 9.5,
            line_height: 1.22,
            paragraph_indent: 12.0,
            paragraph_spacing: 2.0,
            justify: true,
            chapter_break: false,
            title_span_columns: true,
            center_title: true,
            number_headings: HeadingNumbering::Ieee,
            scene_break: "* * *".into(),
            footnotes: FootnoteStyle::IeeeReferences,
            page_numbers: true,
            running_header: false,
            builtin: true,
            ..Default::default()
        },
        ExportTemplate {
            id: "manuscript".into(),
            name: "Submission Manuscript".into(),
            description: "US Letter, 1 in margins, double-spaced standard draft format".into(),
            page_size: PageSize::Letter,
            margin_top: 72.0,
            margin_bottom: 72.0,
            margin_left: 72.0,
            margin_right: 72.0,
            columns: 1,
            font_size: 12.0,
            line_height: 1.9,
            paragraph_indent: 32.0,
            paragraph_spacing: 0.0,
            justify: false,
            chapter_break: true,
            center_title: true,
            scene_break: "#".into(),
            footnotes: FootnoteStyle::Endnotes,
            page_numbers: true,
            running_header: true,
            builtin: true,
            ..Default::default()
        },
    ]
}

/// Loads built-in export templates plus any user-defined templates from
/// `<config_dir>/export-templates/` (supporting both `<name>.toml` files and
/// `<name>/template.toml` folders with an optional `extra.css` for EPUB).
pub fn load_export_templates(config_dir: &Path) -> (Vec<ExportTemplate>, Option<String>) {
    let mut order = Vec::new();
    let mut by_id: BTreeMap<String, ExportTemplate> = BTreeMap::new();
    for template in builtin_templates() {
        order.push(template.id.clone());
        by_id.insert(template.id.clone(), template);
    }

    let dir = export_templates_dir(config_dir);
    let mut errors = Vec::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            let loaded = if path.is_file()
                && path.extension().and_then(|e| e.to_str()) == Some("toml")
            {
                load_single_template(&path, None)
            } else if path.is_dir() {
                let manifest = path.join("template.toml");
                if manifest.is_file() {
                    let css = path.join("extra.css");
                    load_single_template(&manifest, css.is_file().then_some(css.as_path()))
                } else {
                    continue;
                }
            } else {
                continue;
            };
            match loaded {
                Ok(template) => {
                    if !by_id.contains_key(&template.id) {
                        order.push(template.id.clone());
                    }
                    by_id.insert(template.id.clone(), template);
                }
                Err(err) => errors.push(format!("{}: {err:#}", path.display())),
            }
        }
    }

    let list = order
        .into_iter()
        .filter_map(|id| by_id.remove(&id))
        .collect();
    let error = (!errors.is_empty()).then(|| errors.join("; "));
    (list, error)
}

fn load_single_template(toml_path: &Path, css_path: Option<&Path>) -> Result<ExportTemplate> {
    let raw = fs::read_to_string(toml_path)?;
    let mut template: ExportTemplate = toml::from_str(&raw)?;
    if template.id.trim().is_empty() || template.id == "custom" {
        let stem = toml_path
            .parent()
            .filter(|_| toml_path.file_name().and_then(|n| n.to_str()) == Some("template.toml"))
            .and_then(|p| p.file_name())
            .or_else(|| toml_path.file_stem())
            .and_then(|s| s.to_str())
            .unwrap_or("custom");
        template.id = format!("local.{stem}");
    }
    if template.name.trim().is_empty() || template.name == "Custom" {
        template.name = template
            .id
            .strip_prefix("local.")
            .unwrap_or(&template.id)
            .to_owned();
    }
    if let Some(css) = css_path {
        template.extra_css = fs::read_to_string(css).ok();
    }
    template.builtin = false;
    Ok(template.sanitized())
}
