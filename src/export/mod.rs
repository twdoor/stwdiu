pub mod epub;
pub mod fonts;
pub mod layout;
pub mod markdown;
pub mod model;
pub mod pdf;
pub mod templates;

use anyhow::Result;

pub use fonts::{FontCatalog, FontRole, ResolvedFontFamily};
pub use layout::{LayoutDocument, layout_document};
pub use model::{ExportDocument, assemble_document};
pub use templates::{
    ExportTemplate, FootnoteStyle, PageSize, export_templates_dir,
    load_export_templates_with_plugins,
};
#[cfg(test)]
pub use templates::load_export_templates;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExportFormat {
    #[default]
    Pdf,
    Epub,
    Markdown,
}

impl ExportFormat {
    pub const ALL: [Self; 3] = [Self::Pdf, Self::Epub, Self::Markdown];

    pub fn label(self) -> &'static str {
        match self {
            Self::Pdf => "PDF",
            Self::Epub => "EPUB",
            Self::Markdown => "Markdown",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Epub => "epub",
            Self::Markdown => "md",
        }
    }

    pub fn mime_type(self) -> &'static str {
        match self {
            Self::Pdf => "application/pdf",
            Self::Epub => "application/epub+zip",
            Self::Markdown => "text/markdown",
        }
    }
}

pub fn export_bytes(
    format: ExportFormat,
    doc: &ExportDocument,
    template: &ExportTemplate,
    fonts: &ResolvedFontFamily,
    language: &str,
) -> Result<Vec<u8>> {
    match format {
        ExportFormat::Pdf => {
            let layout = layout_document(doc, template, fonts);
            pdf::render_pdf(&doc.title, &doc.author, &layout, fonts)
        }
        ExportFormat::Epub => epub::render_epub(doc, template, fonts, language),
        ExportFormat::Markdown => {
            Ok(markdown::render_compiled_markdown(doc, template).into_bytes())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use crate::vault::{Kind, Vault};

    use super::*;
    use super::templates::HeadingNumbering;

    #[test]
    fn ieee_template_renders_two_columns_numbered_references_pdf_epub_and_markdown() {
        let dir = tempfile::tempdir().unwrap();
        let config = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();
        let paper = vault.create(Kind::Text, "Adaptive Writing").unwrap();
        vault
            .save_editor_text(
                &paper,
                "## Introduction\n\nLocal-first prose with [[Lake Orin|Orin]] and a citation[^smith]. Second citation[^doe], repeated[^smith].\n\n## Methodology\n\n### System Design\n\nRomanian text: studiu despre școală și țară.\n\n[^smith]: J. Smith, \"Local Tools,\" 2025.\n[^doe]: A. Doe, \"Paper Craft,\" 2026.\n".into(),
            )
            .unwrap();

        let doc = assemble_document(
            &vault,
            &paper,
            &HashMap::new(),
            "T. Author".into(),
            "A Study".into(),
            None,
        );
        assert_eq!(doc.footnotes.len(), 2);
        assert_eq!(doc.footnotes[0].number, 1);
        let fn1: String = doc.footnotes[0]
            .spans
            .iter()
            .filter_map(|s| match s {
                model::InlineSpan::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert!(fn1.contains("J. Smith"), "first footnote should be Smith");
        assert_eq!(doc.footnotes[1].number, 2);
        let fn2: String = doc.footnotes[1]
            .spans
            .iter()
            .filter_map(|s| match s {
                model::InlineSpan::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert!(fn2.contains("A. Doe"), "second footnote should be Doe");

        let (templates, err) = load_export_templates(config.path());
        assert!(err.is_none());
        let ieee = templates.iter().find(|t| t.id == "ieee").unwrap();
        let catalog = FontCatalog::load(config.path());
        let fonts = catalog.resolve("");

        // Layout produces 2-column IEEE geometry with [1] and REFERENCES.
        let layout = layout_document(&doc, ieee, &fonts);
        assert!(!layout.pages.is_empty());
        let all_text: String = layout
            .pages
            .iter()
            .flat_map(|p| &p.lines)
            .flat_map(|l| &l.runs)
            .map(|r| r.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(all_text.contains("I. INTRODUCTION"), "got: {all_text}");
        assert!(all_text.contains("[1]"), "got: {all_text}");
        assert!(all_text.contains("REFERENCES"), "got: {all_text}");
        assert!(all_text.contains("Orin"), "got: {all_text}");
        assert!(!all_text.contains("[[Lake Orin"), "wiki brackets should be resolved");

        // PDF export produces valid PDF header/EOF.
        let pdf_bytes = export_bytes(ExportFormat::Pdf, &doc, ieee, &fonts, "en_US").unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-"));
        assert!(pdf_bytes.ends_with(b"%%EOF\n") || pdf_bytes.ends_with(b"%%EOF"));

        // EPUB export produces valid ZIP with uncompressed mimetype first.
        let epub_bytes = export_bytes(ExportFormat::Epub, &doc, ieee, &fonts, "en_US").unwrap();
        assert!(epub_bytes.starts_with(b"PK\x03\x04"));
        assert!(
            epub_bytes.windows(20).any(|w| w == b"application/epub+zip"),
            "EPUB must store uncompressed mimetype"
        );

        // Compiled Markdown resolves wiki links and emits IEEE references.
        let md = String::from_utf8(
            export_bytes(ExportFormat::Markdown, &doc, ieee, &fonts, "en_US").unwrap(),
        )
        .unwrap();
        assert!(md.contains("with Orin and a citation[1]"));
        assert!(md.contains("## References"));
        assert!(md.contains("[1] J. Smith"));
    }

    #[test]
    fn custom_export_templates_load_from_config_folder() {
        let config = tempfile::tempdir().unwrap();
        let dir = export_templates_dir(config.path());
        std::fs::create_dir_all(dir.join("thesis")).unwrap();
        std::fs::write(
            dir.join("thesis/template.toml"),
            r#"
id = "local.thesis"
name = "University Thesis"
page_size = "a4"
columns = 1
font_size = 11.5
footnotes = "page"
number_headings = "decimal"
"#,
        )
        .unwrap();
        std::fs::write(dir.join("thesis/extra.css"), "h1 { letter-spacing: 0.04em; }\n").unwrap();

        let (templates, err) = load_export_templates(config.path());
        assert!(err.is_none());
        let thesis = templates.iter().find(|t| t.id == "local.thesis").unwrap();
        assert_eq!(thesis.name, "University Thesis");
        assert_eq!(thesis.number_headings, HeadingNumbering::Decimal);
        assert!(thesis.extra_css.as_deref().unwrap().contains("letter-spacing"));
    }

    #[test]
    fn manuscript_outline_hierarchy_numbers_ieee_decimal_and_markdown_by_depth() {
        let dir = tempfile::tempdir().unwrap();
        let config = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();

        let book = vault.create(Kind::Manuscript, "Script").unwrap();
        let plan = vault.create(Kind::Outline, "Outline").unwrap();
        let boar = vault.create(Kind::Text, "Boar Hunt").unwrap();
        let road = vault.create(Kind::Text, "On the road").unwrap();
        let gate = vault.create(Kind::Text, "Gatehouse").unwrap();

        vault
            .save_editor_text(
                &boar,
                "Through a dark forest.\n\n## The Clearing\n\nMorning mist rises.\n".into(),
            )
            .unwrap();
        vault
            .save_editor_text(&road, "The sun begins to set.\n".into())
            .unwrap();
        vault
            .save_editor_text(&gate, "Guards watch the road.\n".into())
            .unwrap();

        let outline_src = "\
- Wondering Arc
  - Boar Hunt [[Boar Hunt]]
  - On the road [[On the road]]
- Capital Arc
  - Arrival Arc
    - Gatehouse [[Gatehouse]]
";
        vault.save(&plan, outline_src.into()).unwrap();
        vault.attach(&book, &plan).unwrap();
        vault.import_outline_chapters(&book).unwrap();

        let doc = assemble_document(
            &vault,
            &book,
            &HashMap::new(),
            String::new(),
            String::new(),
            None,
        );

        let levels: Vec<(&str, bool, u8)> = doc
            .sections
            .iter()
            .map(|s| (s.title.as_deref().unwrap_or(""), s.part_heading, s.level))
            .collect();
        assert_eq!(
            levels,
            vec![
                ("Wondering Arc", true, 1),
                ("Boar Hunt", false, 2),
                ("On the road", false, 2),
                ("Capital Arc", true, 1),
                ("Arrival Arc", true, 2),
                ("Gatehouse", false, 3),
            ]
        );

        let (templates, _) = load_export_templates(config.path());
        let ieee = templates.iter().find(|t| t.id == "ieee").unwrap();
        let catalog = FontCatalog::load(config.path());
        let fonts = catalog.resolve("");

        // IEEE: I. WONDERING ARC -> A. Boar Hunt -> 1) The Clearing -> B. On the road ->
        // II. CAPITAL ARC -> A. Arrival Arc -> 1) Gatehouse.
        let ieee_layout = layout_document(&doc, ieee, &fonts);
        let ieee_lines: Vec<String> = ieee_layout
            .pages
            .iter()
            .flat_map(|p| &p.lines)
            .map(|l| l.runs.iter().map(|r| r.text.as_str()).collect::<String>())
            .collect();
        assert!(ieee_lines.iter().any(|l| l.contains("I. WONDERING ARC")), "{ieee_lines:?}");
        assert!(ieee_lines.iter().any(|l| l.contains("A. Boar Hunt")), "{ieee_lines:?}");
        assert!(ieee_lines.iter().any(|l| l.contains("1) The Clearing")), "{ieee_lines:?}");
        assert!(ieee_lines.iter().any(|l| l.contains("B. On the road")), "{ieee_lines:?}");
        assert!(ieee_lines.iter().any(|l| l.contains("II. CAPITAL ARC")), "{ieee_lines:?}");
        assert!(ieee_lines.iter().any(|l| l.contains("A. Arrival Arc")), "{ieee_lines:?}");
        assert!(ieee_lines.iter().any(|l| l.contains("1) Gatehouse")), "{ieee_lines:?}");

        // Decimal: 1. Wondering Arc -> 1.1. Boar Hunt -> 1.1.1. The Clearing -> 1.2. On the road ->
        // 2. Capital Arc -> 2.1. Arrival Arc -> 2.1.1. Gatehouse.
        let mut decimal = ieee.clone();
        decimal.number_headings = HeadingNumbering::Decimal;
        let dec_layout = layout_document(&doc, &decimal, &fonts);
        let dec_lines: Vec<String> = dec_layout
            .pages
            .iter()
            .flat_map(|p| &p.lines)
            .map(|l| l.runs.iter().map(|r| r.text.as_str()).collect::<String>())
            .collect();
        assert!(dec_lines.iter().any(|l| l.contains("1. Wondering Arc")), "{dec_lines:?}");
        assert!(dec_lines.iter().any(|l| l.contains("1.1. Boar Hunt")), "{dec_lines:?}");
        assert!(dec_lines.iter().any(|l| l.contains("1.1.1. The Clearing")), "{dec_lines:?}");
        assert!(dec_lines.iter().any(|l| l.contains("1.2. On the road")), "{dec_lines:?}");
        assert!(dec_lines.iter().any(|l| l.contains("2. Capital Arc")), "{dec_lines:?}");
        assert!(dec_lines.iter().any(|l| l.contains("2.1. Arrival Arc")), "{dec_lines:?}");
        assert!(dec_lines.iter().any(|l| l.contains("2.1.1. Gatehouse")), "{dec_lines:?}");

        // Compiled Markdown reflects full section nesting too.
        let md = String::from_utf8(
            export_bytes(ExportFormat::Markdown, &doc, ieee, &fonts, "en_US").unwrap(),
        )
        .unwrap();
        assert!(md.contains("## Wondering Arc\n\n### Boar Hunt"), "{md}");
        assert!(md.contains("#### The Clearing"), "{md}");
        assert!(md.contains("### On the road"), "{md}");
        assert!(md.contains("## Capital Arc\n\n### Arrival Arc\n\n#### Gatehouse"), "{md}");
    }
}
