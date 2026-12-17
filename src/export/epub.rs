use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use anyhow::Result;
use flate2::{Compression, Crc, write::DeflateEncoder};

use super::{
    fonts::{FontRole, ResolvedFontFamily},
    model::{Block, ExportDocument, InlineSpan},
    templates::{ExportTemplate, FootnoteStyle, HeadingNumbering},
};

pub fn render_epub(
    doc: &ExportDocument,
    template: &ExportTemplate,
    fonts: &ResolvedFontFamily,
    language: &str,
) -> Result<Vec<u8>> {
    let mut zip = ZipBuilder::new();
    // EPUB 3.3 OCF requires `mimetype` as the first entry, stored uncompressed.
    zip.add_stored("mimetype", b"application/epub+zip");
    zip.add_deflated(
        "META-INF/container.xml",
        br#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>
"#,
    )?;

    let mut manifest_items: Vec<(String, String, String, Option<&str>)> = Vec::new();
    let mut spine_ids: Vec<String> = Vec::new();
    let mut nav_links: Vec<(String, String)> = Vec::new();

    // Embed resolved fonts so EPUB readers honor the chosen typeface.
    let mut font_css = String::new();
    let mut embedded_ptrs: HashMap<(*const u8, u32), String> = HashMap::new();
    let font_family_css = if fonts.family_name.is_empty() {
        "serif".to_owned()
    } else {
        format!("\"{}\", serif", fonts.family_name.replace('"', ""))
    };
    for (role, weight, style_str, tag) in [
        (FontRole::Regular, "400", "normal", "regular"),
        (FontRole::Bold, "700", "normal", "bold"),
        (FontRole::Italic, "400", "italic", "italic"),
        (FontRole::BoldItalic, "700", "italic", "bolditalic"),
    ] {
        if let Some(face) = fonts.face(role) {
            let key = (face.bytes.as_ptr(), face.face_index);
            let rel_path = if let Some(existing) = embedded_ptrs.get(&key) {
                existing.clone()
            } else {
                let ext = if face.is_cff { "otf" } else { "ttf" };
                let mime = if face.is_cff {
                    "font/otf"
                } else {
                    "font/ttf"
                };
                let rel = format!("fonts/body-{tag}.{ext}");
                zip.add_deflated(&format!("OEBPS/{rel}"), &face.bytes)?;
                manifest_items.push((format!("font-{tag}"), rel.clone(), mime.into(), None));
                embedded_ptrs.insert(key, rel.clone());
                rel
            };
            font_css.push_str(&format!(
                "@font-face {{\n  font-family: \"{}\";\n  src: url(\"{}\");\n  font-weight: {};\n  font-style: {};\n}}\n",
                fonts.family_name.replace('"', ""),
                rel_path,
                weight,
                style_str
            ));
        }
    }

    // Collect local images across all sections + optional cover.
    let mut image_map: HashMap<PathBuf, String> = HashMap::new();
    let mut cover_href: Option<String> = None;
    if let Some(cover) = &doc.cover_image
        && let Ok(bytes) = fs::read(cover)
    {
        let (ext, mime) = image_ext_mime(cover);
        let rel = format!("images/cover.{ext}");
        zip.add_deflated(&format!("OEBPS/{rel}"), &bytes)?;
        manifest_items.push((
            "cover-image".into(),
            rel.clone(),
            mime.into(),
            Some("cover-image"),
        ));
        cover_href = Some(rel);
    }
    let mut register_image = |path: &Path, zip: &mut ZipBuilder, manifest: &mut Vec<_>| -> Option<String> {
        if let Some(existing) = image_map.get(path) {
            return Some(existing.clone());
        }
        let bytes = fs::read(path).ok()?;
        let (ext, mime) = image_ext_mime(path);
        let idx = image_map.len() + 1;
        let rel = format!("images/img-{idx}.{ext}");
        zip.add_deflated(&format!("OEBPS/{rel}"), &bytes).ok()?;
        manifest.push((format!("img-{idx}"), rel.clone(), mime.into(), None));
        image_map.insert(path.to_path_buf(), rel.clone());
        Some(rel)
    };

    // Stylesheet reflecting template settings + user extra.css.
    let css = build_epub_css(&font_css, &font_family_css, template);
    zip.add_deflated("OEBPS/style.css", css.as_bytes())?;
    manifest_items.push((
        "style".into(),
        "style.css".into(),
        "text/css".into(),
        None,
    ));

    // Title page if author/subtitle/cover/multi-section.
    let lang_attr = xml_escape(if language.is_empty() { "en" } else { language });
    let has_title_page = doc.sections.len() > 1
        || !doc.author.trim().is_empty()
        || !doc.subtitle.trim().is_empty()
        || cover_href.is_some();
    if has_title_page {
        let mut title_body = String::from("<section class=\"title-page\">");
        if let Some(cover) = &cover_href {
            title_body.push_str(&format!(
                "<p class=\"cover-wrap\"><img class=\"cover\" src=\"{}\" alt=\"Cover\"/></p>",
                xml_escape(cover)
            ));
        }
        title_body.push_str(&format!("<h1>{}</h1>", xml_escape(&doc.title)));
        if !doc.subtitle.trim().is_empty() {
            title_body.push_str(&format!(
                "<p class=\"subtitle\">{}</p>",
                xml_escape(&doc.subtitle)
            ));
        }
        if !doc.author.trim().is_empty() {
            title_body.push_str(&format!(
                "<p class=\"author\">{}</p>",
                xml_escape(&doc.author)
            ));
        }
        title_body.push_str("</section>");
        let xhtml = wrap_xhtml(&doc.title, &lang_attr, &title_body);
        zip.add_deflated("OEBPS/title.xhtml", xhtml.as_bytes())?;
        manifest_items.push((
            "title-page".into(),
            "title.xhtml".into(),
            "application/xhtml+xml".into(),
            None,
        ));
        spine_ids.push("title-page".into());
        nav_links.push(("title.xhtml".into(), doc.title.clone()));
    }

    // Section/Chapter XHTML documents.
    let mut heading_counters = [0usize; 6];
    let has_notes = !doc.footnotes.is_empty();
    for (idx, section) in doc.sections.iter().enumerate() {
        let mut body = String::new();
        let sec_label = section
            .title
            .clone()
            .unwrap_or_else(|| {
                if idx == 0 {
                    doc.title.clone()
                } else {
                    format!("Section {}", idx + 1)
                }
            });

        if idx == 0 && !has_title_page {
            body.push_str(&format!(
                "<h1 class=\"doc-title\">{}</h1>\n",
                xml_escape(&doc.title)
            ));
        }
        if section.part_heading {
            body.push_str(&format!(
                "<h1 class=\"part-title\">{}</h1>\n",
                xml_escape(&sec_label)
            ));
        } else if let Some(title) = &section.title {
            let prefix = next_heading_prefix(template.number_headings, &mut heading_counters, 1);
            body.push_str(&format!(
                "<h1 class=\"chapter-title\">{}{}</h1>\n",
                xml_escape(&prefix),
                xml_escape(title)
            ));
        }

        let mut after_break = true;
        for block in &section.blocks {
            render_block_xhtml(
                block,
                template,
                &mut heading_counters,
                has_notes,
                &mut after_break,
                &mut |p| register_image(p, &mut zip, &mut manifest_items),
                &mut body,
            );
        }

        let file = format!("sec_{:03}.xhtml", idx + 1);
        let id = format!("sec-{:03}", idx + 1);
        let xhtml = wrap_xhtml(&sec_label, &lang_attr, &body);
        zip.add_deflated(&format!("OEBPS/{file}"), xhtml.as_bytes())?;
        manifest_items.push((id.clone(), file.clone(), "application/xhtml+xml".into(), None));
        spine_ids.push(id);
        nav_links.push((file, sec_label));
    }

    // Footnotes / IEEE References page.
    if has_notes {
        let ieee = template.footnotes == FootnoteStyle::IeeeReferences;
        let heading = if ieee { "REFERENCES" } else { "Notes" };
        let mut body = format!("<section epub:type=\"endnotes\" class=\"notes\">\n<h1 class=\"notes-title\">{heading}</h1>\n<ol class=\"notes-list\">\n");
        for entry in &doc.footnotes {
            let marker = if ieee {
                format!("[{}]", entry.number)
            } else {
                format!("{}.", entry.number)
            };
            body.push_str(&format!(
                "<li id=\"fn-{}\" epub:type=\"endnote\"><span class=\"fn-num\">{}</span> ",
                entry.number,
                xml_escape(&marker)
            ));
            render_inlines_xhtml(&entry.spans, template, false, &mut body);
            body.push_str("</li>\n");
        }
        body.push_str("</ol>\n</section>");
        let xhtml = wrap_xhtml(heading, &lang_attr, &body);
        zip.add_deflated("OEBPS/notes.xhtml", xhtml.as_bytes())?;
        manifest_items.push((
            "notes".into(),
            "notes.xhtml".into(),
            "application/xhtml+xml".into(),
            None,
        ));
        spine_ids.push("notes".into());
        nav_links.push(("notes.xhtml".into(), heading.into()));
    }

    // Navigation document (EPUB 3 TOC).
    let mut nav_items = String::new();
    for (href, label) in &nav_links {
        nav_items.push_str(&format!(
            "      <li><a href=\"{}\">{}</a></li>\n",
            xml_escape(href),
            xml_escape(label)
        ));
    }
    let nav_xhtml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE html>\n\
<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"{lang_attr}\">\n\
<head><meta charset=\"utf-8\"/><title>Table of Contents</title><link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/></head>\n\
<body>\n\
  <nav epub:type=\"toc\" id=\"toc\">\n\
    <h1>Contents</h1>\n\
    <ol>\n{nav_items}    </ol>\n\
  </nav>\n\
</body>\n\
</html>\n"
    );
    zip.add_deflated("OEBPS/nav.xhtml", nav_xhtml.as_bytes())?;
    manifest_items.push((
        "nav".into(),
        "nav.xhtml".into(),
        "application/xhtml+xml".into(),
        Some("nav"),
    ));

    // Package OPF.
    let mut manifest_xml = String::new();
    for (id, href, mime, props) in &manifest_items {
        let extra = props
            .map(|p| format!(" properties=\"{p}\""))
            .unwrap_or_default();
        manifest_xml.push_str(&format!(
            "    <item id=\"{}\" href=\"{}\" media-type=\"{}\"{}/>\n",
            xml_escape(id),
            xml_escape(href),
            xml_escape(mime),
            extra
        ));
    }
    let mut spine_xml = String::new();
    for id in &spine_ids {
        spine_xml.push_str(&format!("    <itemref idref=\"{}\"/>\n", xml_escape(id)));
    }
    let author_xml = if doc.author.trim().is_empty() {
        String::new()
    } else {
        format!("    <dc:creator>{}</dc:creator>\n", xml_escape(&doc.author))
    };
    let modified = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ");
    let uid = format!("urn:stwdiu:{}", chrono::Utc::now().timestamp_millis());
    let opf = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"bookid\">\n\
  <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n\
    <dc:identifier id=\"bookid\">{uid}</dc:identifier>\n\
    <dc:title>{}</dc:title>\n\
{author_xml}\
    <dc:language>{lang_attr}</dc:language>\n\
    <meta property=\"dcterms:modified\">{modified}</meta>\n\
  </metadata>\n\
  <manifest>\n{manifest_xml}  </manifest>\n\
  <spine>\n{spine_xml}  </spine>\n\
</package>\n",
        xml_escape(&doc.title)
    );
    zip.add_deflated("OEBPS/content.opf", opf.as_bytes())?;

    Ok(zip.finish())
}

fn build_epub_css(font_css: &str, font_family: &str, template: &ExportTemplate) -> String {
    let align = if template.justify { "justify" } else { "left" };
    let title_align = if template.center_title { "center" } else { "left" };
    let indent_em = (template.paragraph_indent / template.font_size.max(1.0)).max(0.0);
    let space_em = (template.paragraph_spacing / template.font_size.max(1.0)).max(0.0);
    let ieee_heading = if template.number_headings == HeadingNumbering::Ieee {
        "h1, h2 { text-align: center; text-transform: uppercase; font-size: 1.05em; }\nh3 { font-style: italic; font-weight: normal; font-size: 1em; }\n"
    } else {
        "h1 { font-size: 1.55em; margin: 1.4em 0 0.7em; }\nh2 { font-size: 1.25em; margin: 1.2em 0 0.5em; }\nh3 { font-size: 1.1em; margin: 1em 0 0.4em; }\n"
    };
    let mut css = format!(
        "{font_css}\n\
body {{\n\
  font-family: {font_family};\n\
  font-size: 1em;\n\
  line-height: {:.2};\n\
  text-align: {align};\n\
  margin: 1.2em;\n\
}}\n\
.title-page, .doc-title, .part-title {{ text-align: {title_align}; }}\n\
.title-page .subtitle {{ font-style: italic; opacity: 0.8; }}\n\
.title-page .author {{ margin-top: 1em; }}\n\
.cover {{ max-width: 100%; max-height: 75vh; }}\n\
{ieee_heading}\
p {{ margin: 0 0 {space_em:.2}em 0; text-indent: {indent_em:.2}em; }}\n\
p.first {{ text-indent: 0; }}\n\
blockquote {{ margin: 0.8em 0 0.8em 1.2em; padding-left: 0.8em; border-left: 2px solid #999; }}\n\
pre, code {{ font-family: monospace; font-size: 0.88em; }}\n\
pre {{ background: #f4f4f4; padding: 0.6em 0.8em; overflow-x: auto; }}\n\
table {{ border-collapse: collapse; width: 100%; margin: 0.8em 0; }}\n\
th, td {{ border-bottom: 1px solid #ccc; padding: 0.35em 0.5em; text-align: left; }}\n\
th {{ background: #f2f2f2; }}\n\
.scene-break {{ text-align: center; text-indent: 0; margin: 1.2em 0; opacity: 0.75; }}\n\
.figure {{ text-align: center; text-indent: 0; margin: 1em 0; }}\n\
.figure img {{ max-width: 100%; height: auto; }}\n\
a.noteref {{ text-decoration: none; color: inherit; }}\n\
.notes-list {{ list-style: none; padding-left: 0; }}\n\
.notes-list li {{ margin-bottom: 0.5em; padding-left: 1.8em; text-indent: -1.8em; }}\n\
.fn-num {{ font-weight: bold; margin-right: 0.3em; }}\n",
        template.line_height
    );
    if let Some(extra) = &template.extra_css {
        css.push('\n');
        css.push_str(extra);
    }
    css
}

fn wrap_xhtml(title: &str, lang: &str, body: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE html>\n\
<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"{lang}\">\n\
<head><meta charset=\"utf-8\"/><title>{}</title><link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/></head>\n\
<body>\n{body}\n</body>\n\
</html>\n",
        xml_escape(title)
    )
}

fn render_block_xhtml(
    block: &Block,
    template: &ExportTemplate,
    counters: &mut [usize; 6],
    has_notes: bool,
    after_break: &mut bool,
    register_image: &mut impl FnMut(&Path) -> Option<String>,
    out: &mut String,
) {
    match block {
        Block::Heading { level, spans } => {
            let lvl = (*level).clamp(1, 6);
            let prefix = next_heading_prefix(template.number_headings, counters, lvl);
            out.push_str(&format!("<h{lvl}>{}", xml_escape(&prefix)));
            render_inlines_xhtml(spans, template, has_notes, out);
            out.push_str(&format!("</h{lvl}>\n"));
            *after_break = true;
        }
        Block::Paragraph(spans) => {
            if *after_break {
                out.push_str("<p class=\"first\">");
            } else {
                out.push_str("<p>");
            }
            render_inlines_xhtml(spans, template, has_notes, out);
            out.push_str("</p>\n");
            *after_break = false;
        }
        Block::BlockQuote(children) => {
            out.push_str("<blockquote>\n");
            let mut inner = true;
            for child in children {
                render_block_xhtml(child, template, counters, has_notes, &mut inner, register_image, out);
            }
            out.push_str("</blockquote>\n");
            *after_break = true;
        }
        Block::List {
            ordered_start,
            items,
        } => {
            let tag = if ordered_start.is_some() { "ol" } else { "ul" };
            out.push_str(&format!("<{tag}>\n"));
            for item in items {
                out.push_str("<li>");
                let mut inner = true;
                for child in item {
                    render_block_xhtml(child, template, counters, has_notes, &mut inner, register_image, out);
                }
                out.push_str("</li>\n");
            }
            out.push_str(&format!("</{tag}>\n"));
            *after_break = true;
        }
        Block::CodeBlock { code, .. } => {
            out.push_str(&format!("<pre><code>{}</code></pre>\n", xml_escape(code)));
            *after_break = true;
        }
        Block::Table { headers, rows } => {
            out.push_str("<table>\n");
            if !headers.is_empty() {
                out.push_str("<thead><tr>");
                for cell in headers {
                    out.push_str("<th>");
                    render_inlines_xhtml(cell, template, has_notes, out);
                    out.push_str("</th>");
                }
                out.push_str("</tr></thead>\n");
            }
            out.push_str("<tbody>\n");
            for row in rows {
                out.push_str("<tr>");
                for cell in row {
                    out.push_str("<td>");
                    render_inlines_xhtml(cell, template, has_notes, out);
                    out.push_str("</td>");
                }
                out.push_str("</tr>\n");
            }
            out.push_str("</tbody></table>\n");
            *after_break = true;
        }
        Block::SceneBreak => {
            if template.scene_break.trim().is_empty() {
                out.push_str("<hr/>\n");
            } else {
                out.push_str(&format!(
                    "<p class=\"scene-break\">{}</p>\n",
                    xml_escape(&template.scene_break)
                ));
            }
            *after_break = true;
        }
        Block::Image { alt, path } => {
            if let Some(href) = register_image(path) {
                out.push_str(&format!(
                    "<p class=\"figure\"><img src=\"{}\" alt=\"{}\"/></p>\n",
                    xml_escape(&href),
                    xml_escape(alt)
                ));
            }
            *after_break = true;
        }
    }
}

fn render_inlines_xhtml(
    spans: &[InlineSpan],
    template: &ExportTemplate,
    link_notes: bool,
    out: &mut String,
) {
    let ieee = template.footnotes == FootnoteStyle::IeeeReferences;
    for span in spans {
        match span {
            InlineSpan::LineBreak => out.push_str("<br/>"),
            InlineSpan::FootnoteRef(num) => {
                let marker = if ieee {
                    format!("[{num}]")
                } else {
                    format!("<sup>{num}</sup>")
                };
                if link_notes {
                    out.push_str(&format!(
                        "<a class=\"noteref\" epub:type=\"noteref\" href=\"notes.xhtml#fn-{num}\">{marker}</a>"
                    ));
                } else {
                    out.push_str(&marker);
                }
            }
            InlineSpan::Text { text, style } => {
                let mut html = xml_escape(text);
                if style.code {
                    html = format!("<code>{html}</code>");
                }
                if style.bold {
                    html = format!("<strong>{html}</strong>");
                }
                if style.italic {
                    html = format!("<em>{html}</em>");
                }
                if style.strike {
                    html = format!("<del>{html}</del>");
                }
                if style.superscript {
                    html = format!("<sup>{html}</sup>");
                }
                out.push_str(&html);
            }
        }
    }
}

fn next_heading_prefix(mode: HeadingNumbering, counters: &mut [usize; 6], level: u8) -> String {
    let idx = usize::from(level.clamp(1, 6)) - 1;
    match mode {
        HeadingNumbering::None => String::new(),
        HeadingNumbering::Decimal => {
            counters[idx] += 1;
            for c in &mut counters[idx + 1..] {
                *c = 0;
            }
            let parts: Vec<String> = counters[..=idx]
                .iter()
                .map(|c| c.max(&1).to_string())
                .collect();
            format!("{}. ", parts.join("."))
        }
        HeadingNumbering::Ieee => match level {
            1 | 2 => {
                counters[0] += 1;
                for c in &mut counters[1..] {
                    *c = 0;
                }
                format!("{}. ", to_roman(counters[0]))
            }
            3 => {
                counters[1] += 1;
                for c in &mut counters[2..] {
                    *c = 0;
                }
                let ch = (b'A' + ((counters[1] - 1) % 26) as u8) as char;
                format!("{ch}. ")
            }
            _ => {
                counters[2] += 1;
                format!("{}) ", counters[2])
            }
        },
    }
}

fn to_roman(mut n: usize) -> String {
    let table = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    for (val, sym) in table {
        while n >= val {
            out.push_str(sym);
            n -= val;
        }
    }
    out
}

fn image_ext_mime(path: &Path) -> (&'static str, &'static str) {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("jpg" | "jpeg") => ("jpg", "image/jpeg"),
        Some("gif") => ("gif", "image/gif"),
        Some("webp") => ("webp", "image/webp"),
        Some("svg") => ("svg", "image/svg+xml"),
        _ => ("png", "image/png"),
    }
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

// Minimal, spec-compliant ZIP writer supporting STORED (for EPUB mimetype) and DEFLATED entries.
struct ZipEntry {
    name: Vec<u8>,
    method: u16,
    crc: u32,
    comp_size: u32,
    uncomp_size: u32,
    local_offset: u32,
}

struct ZipBuilder {
    buf: Vec<u8>,
    entries: Vec<ZipEntry>,
}

impl ZipBuilder {
    fn new() -> Self {
        Self {
            buf: Vec::new(),
            entries: Vec::new(),
        }
    }

    fn add_stored(&mut self, name: &str, data: &[u8]) {
        self.write_entry(name, data, data, 0);
    }

    fn add_deflated(&mut self, name: &str, data: &[u8]) -> Result<()> {
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(data)?;
        let compressed = encoder.finish()?;
        self.write_entry(name, data, &compressed, 8);
        Ok(())
    }

    fn write_entry(&mut self, name: &str, raw: &[u8], payload: &[u8], method: u16) {
        let mut crc = Crc::new();
        crc.update(raw);
        let crc_sum = crc.sum();
        let name_bytes = name.as_bytes().to_vec();
        let local_offset = self.buf.len() as u32;

        // Local file header (30 bytes + name)
        self.buf.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        self.buf.extend_from_slice(&20u16.to_le_bytes()); // version needed
        self.buf.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 filename flag
        self.buf.extend_from_slice(&method.to_le_bytes());
        self.buf.extend_from_slice(&0u16.to_le_bytes()); // mod time
        self.buf.extend_from_slice(&0u16.to_le_bytes()); // mod date
        self.buf.extend_from_slice(&crc_sum.to_le_bytes());
        self.buf.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        self.buf.extend_from_slice(&(raw.len() as u32).to_le_bytes());
        self.buf.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        self.buf.extend_from_slice(&0u16.to_le_bytes()); // extra len
        self.buf.extend_from_slice(&name_bytes);
        self.buf.extend_from_slice(payload);

        self.entries.push(ZipEntry {
            name: name_bytes,
            method,
            crc: crc_sum,
            comp_size: payload.len() as u32,
            uncomp_size: raw.len() as u32,
            local_offset,
        });
    }

    fn finish(mut self) -> Vec<u8> {
        let cd_offset = self.buf.len() as u32;
        for entry in &self.entries {
            self.buf.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            self.buf.extend_from_slice(&20u16.to_le_bytes()); // version made by
            self.buf.extend_from_slice(&20u16.to_le_bytes()); // version needed
            self.buf.extend_from_slice(&0x0800u16.to_le_bytes());
            self.buf.extend_from_slice(&entry.method.to_le_bytes());
            self.buf.extend_from_slice(&0u16.to_le_bytes());
            self.buf.extend_from_slice(&0u16.to_le_bytes());
            self.buf.extend_from_slice(&entry.crc.to_le_bytes());
            self.buf.extend_from_slice(&entry.comp_size.to_le_bytes());
            self.buf.extend_from_slice(&entry.uncomp_size.to_le_bytes());
            self.buf.extend_from_slice(&(entry.name.len() as u16).to_le_bytes());
            self.buf.extend_from_slice(&0u16.to_le_bytes()); // extra
            self.buf.extend_from_slice(&0u16.to_le_bytes()); // comment
            self.buf.extend_from_slice(&0u16.to_le_bytes()); // disk start
            self.buf.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
            self.buf.extend_from_slice(&0u32.to_le_bytes()); // external attrs
            self.buf.extend_from_slice(&entry.local_offset.to_le_bytes());
            self.buf.extend_from_slice(&entry.name);
        }
        let cd_size = self.buf.len() as u32 - cd_offset;
        let count = self.entries.len() as u16;
        // End of central directory record
        self.buf.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        self.buf.extend_from_slice(&0u16.to_le_bytes());
        self.buf.extend_from_slice(&0u16.to_le_bytes());
        self.buf.extend_from_slice(&count.to_le_bytes());
        self.buf.extend_from_slice(&count.to_le_bytes());
        self.buf.extend_from_slice(&cd_size.to_le_bytes());
        self.buf.extend_from_slice(&cd_offset.to_le_bytes());
        self.buf.extend_from_slice(&0u16.to_le_bytes());
        self.buf
    }
}
