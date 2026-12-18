use super::{
    model::{Block, ExportDocument, ExportSection, InlineSpan},
    templates::{ExportTemplate, FootnoteStyle},
};

pub fn render_compiled_markdown(doc: &ExportDocument, template: &ExportTemplate) -> String {
    let mut out = String::new();
    if !doc.title.trim().is_empty() {
        out.push_str("# ");
        out.push_str(doc.title.trim());
        out.push('\n');
        if !doc.subtitle.trim().is_empty() {
            out.push_str("\n*");
            out.push_str(doc.subtitle.trim());
            out.push_str("*\n");
        }
        if !doc.author.trim().is_empty() {
            out.push_str("\nBy ");
            out.push_str(doc.author.trim());
            out.push('\n');
        }
        out.push('\n');
    }

    let ieee = template.footnotes == FootnoteStyle::IeeeReferences;

    for (idx, section) in doc.sections.iter().enumerate() {
        if idx > 0 && !out.ends_with("\n\n") {
            out.push('\n');
        }
        if let Some(title) = &section.title {
            let hashes = "#".repeat(usize::from((section.level.max(1) + 1).clamp(2, 6)));
            out.push_str(&format!("{hashes} {title}\n\n"));
        }
        if section.part_heading {
            continue;
        }
        let min_block_level = section.min_block_heading_level().unwrap_or(1);
        for block in &section.blocks {
            write_block_md(block, section, min_block_level, ieee, "", &mut out);
        }
    }

    if !doc.footnotes.is_empty() {
        if ieee {
            out.push_str("\n## References\n\n");
            for entry in &doc.footnotes {
                out.push_str(&format!("[{}] ", entry.number));
                write_inlines_md(&entry.spans, ieee, &mut out);
                out.push_str("\n\n");
            }
        } else {
            out.push('\n');
            for entry in &doc.footnotes {
                out.push_str(&format!("[^{}]: ", entry.number));
                write_inlines_md(&entry.spans, ieee, &mut out);
                out.push('\n');
            }
        }
    }

    out.trim_end().to_owned() + "\n"
}

fn write_block_md(
    block: &Block,
    section: &ExportSection,
    min_block_level: u8,
    ieee: bool,
    prefix: &str,
    out: &mut String,
) {
    match block {
        Block::Heading { level, spans } => {
            let md_level = if section.title.is_some() {
                (section.structural_block_level(*level, min_block_level) + 1).clamp(2, 6)
            } else {
                (*level).clamp(1, 6)
            };
            out.push_str(prefix);
            for _ in 0..md_level {
                out.push('#');
            }
            out.push(' ');
            write_inlines_md(spans, ieee, out);
            out.push_str("\n\n");
        }
        Block::Paragraph(spans) => {
            out.push_str(prefix);
            write_inlines_md(spans, ieee, out);
            out.push_str("\n\n");
        }
        Block::BlockQuote(children) => {
            let quoted = format!("{prefix}> ");
            for child in children {
                write_block_md(child, section, min_block_level, ieee, &quoted, out);
            }
        }
        Block::List {
            ordered_start,
            items,
        } => {
            for (idx, item) in items.iter().enumerate() {
                let marker = match ordered_start {
                    Some(start) => format!("{}. ", start + idx as u64),
                    None => "- ".into(),
                };
                if let Some(Block::Paragraph(first)) = item.first() {
                    out.push_str(prefix);
                    out.push_str(&marker);
                    write_inlines_md(first, ieee, out);
                    out.push('\n');
                    let sub_prefix = format!("{prefix}  ");
                    for rest in item.iter().skip(1) {
                        write_block_md(rest, section, min_block_level, ieee, &sub_prefix, out);
                    }
                } else {
                    let sub_prefix = format!("{prefix}  ");
                    for child in item {
                        write_block_md(child, section, min_block_level, ieee, &sub_prefix, out);
                    }
                }
            }
            out.push('\n');
        }
        Block::CodeBlock { language, code } => {
            out.push_str(&format!("{prefix}```{language}\n"));
            for line in code.trim_end_matches('\n').lines() {
                out.push_str(prefix);
                out.push_str(line);
                out.push('\n');
            }
            out.push_str(&format!("{prefix}```\n\n"));
        }
        Block::Table { headers, rows } => {
            if !headers.is_empty() {
                out.push_str(prefix);
                out.push('|');
                for cell in headers {
                    out.push(' ');
                    write_inlines_md(cell, ieee, out);
                    out.push_str(" |");
                }
                out.push('\n');
                out.push_str(prefix);
                out.push('|');
                for _ in headers {
                    out.push_str(" --- |");
                }
                out.push('\n');
            }
            for row in rows {
                out.push_str(prefix);
                out.push('|');
                for cell in row {
                    out.push(' ');
                    write_inlines_md(cell, ieee, out);
                    out.push_str(" |");
                }
                out.push('\n');
            }
            out.push('\n');
        }
        Block::SceneBreak => {
            out.push_str(&format!("{prefix}---\n\n"));
        }
        Block::Image { alt, path } => {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("image");
            out.push_str(&format!("{prefix}![{alt}]({name})\n\n"));
        }
    }
}

fn write_inlines_md(spans: &[InlineSpan], ieee: bool, out: &mut String) {
    for span in spans {
        match span {
            InlineSpan::LineBreak => out.push_str("  \n"),
            InlineSpan::FootnoteRef(num) => {
                if ieee {
                    out.push_str(&format!("[{num}]"));
                } else {
                    out.push_str(&format!("[^{num}]"));
                }
            }
            InlineSpan::Text { text, style } => {
                if style.code {
                    out.push('`');
                    out.push_str(text);
                    out.push('`');
                } else {
                    let prefix = match (style.bold, style.italic, style.strike) {
                        (true, true, _) => "***",
                        (true, false, _) => "**",
                        (false, true, _) => "*",
                        (false, false, true) => "~~",
                        _ => "",
                    };
                    out.push_str(prefix);
                    out.push_str(text);
                    out.push_str(prefix);
                }
            }
        }
    }
}
