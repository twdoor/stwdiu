use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::LazyLock,
};

use anyhow::{Context, Result, ensure};
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use regex::Regex;

use crate::vault::Vault;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OutlineDrop {
    Before,
    Inside,
    After,
}

pub(crate) struct Outline {
    pub rows: Vec<OutlineRow>,
}

pub(crate) struct OutlineRow {
    pub parent: Option<usize>,
    pub depth: usize,
    pub title: Range<usize>,
    title_links: Vec<Range<usize>>,
    pub note: Range<usize>,
    pub start: usize,
    pub end: usize,
    pub indent: usize,
    pub chapters: Vec<PathBuf>,
    pub id: Option<String>,
}

const ROW_MARKER: &str = "<!-- twome: row ";

pub(crate) fn row_id(line: &str) -> Option<&str> {
    let (_, marker) = line.trim_end().rsplit_once(ROW_MARKER)?;
    let id = marker.strip_suffix(" -->")?;
    (!id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'))
    .then_some(id)
}

pub(crate) fn row_marker(id: &str) -> String {
    format!("{ROW_MARKER}{id} -->")
}

impl Outline {
    pub fn read(vault: &Vault, path: &Path) -> Self {
        let source = &vault.entries[path].text;
        Self::parse(vault, path, source)
    }

    pub fn parse(vault: &Vault, path: &Path, source: &str) -> Self {
        let links: Vec<_> = vault.outline_links_in(path, source);
        let mut rows: Vec<OutlineRow> = Vec::new();
        let mut parents: Vec<Option<usize>> = Vec::new();
        for (event, span) in Parser::new(source).into_offset_iter() {
            match event {
                Event::Start(Tag::Item) => {
                    let parent = parents.iter().rev().find_map(|index| *index);
                    let first_line_end = source[span.clone()]
                        .find('\n')
                        .map_or(span.end, |index| span.start + index);
                    let line_start = source[..span.start]
                        .rfind('\n')
                        .map_or(0, |index| index + 1);
                    let line = &source[line_start..first_line_end];
                    let Some(marker) = list_marker(line) else {
                        parents.push(None);
                        continue;
                    };
                    let content_start = line_start + marker.end();
                    let content = source[content_start..first_line_end].trim_end();
                    let id = row_id(content).map(str::to_owned);
                    let title = content_start
                        ..content_start
                            + if id.is_some() {
                                content[..content.rfind(ROW_MARKER).unwrap()]
                                    .trim_end()
                                    .len()
                            } else {
                                content.len()
                            };
                    let title_links: Vec<_> = links
                        .iter()
                        .filter(|(link, _)| {
                            title.start <= link.span.start && link.span.end <= title.end
                        })
                        .collect();
                    let chapters: Vec<_> =
                        title_links.iter().map(|(_, path)| path.clone()).collect();

                    if let Some(parent) = parent
                        && !chapters.is_empty()
                        && title_links
                            .first()
                            .is_some_and(|(link, _)| link.span.start == title.start)
                        && source[title.clone()].starts_with(['[', '→'])
                    {
                        for chapter in chapters {
                            if !rows[parent].chapters.contains(&chapter) {
                                rows[parent].chapters.push(chapter);
                            }
                        }
                        parents.push(None);
                        continue;
                    }

                    let following = (first_line_end + 1).min(span.end);
                    let mut note_end = following;
                    for next in source[following..span.end].split_inclusive('\n') {
                        if next.trim().is_empty() || list_marker(next).is_some() {
                            break;
                        }
                        note_end += next.len();
                    }
                    let index = rows.len();
                    rows.push(OutlineRow {
                        parent,
                        depth: parent.map_or(0, |parent| rows[parent].depth + 1),
                        title,
                        title_links: title_links
                            .into_iter()
                            .map(|(link, _)| link.span.clone())
                            .collect(),
                        note: following..note_end,
                        start: line_start,
                        end: span.end,
                        indent: marker.end(),
                        chapters,
                        id,
                    });
                    parents.push(Some(index));
                }
                Event::End(TagEnd::Item) => {
                    parents.pop();
                }
                _ => {}
            }
        }
        Self { rows }
    }

    pub fn with_row_ids(&self, source: &str) -> String {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let mut updated = source.to_owned();
        for (index, row) in self.rows.iter().enumerate().rev() {
            if row.id.is_none() {
                updated.insert_str(
                    row.title.end,
                    &format!(" {}", row_marker(&format!("{timestamp:x}-{index:x}"))),
                );
            }
        }
        updated
    }

    pub fn numbering(&self) -> Vec<String> {
        let mut next_child = vec![0; self.rows.len()];
        let mut roots = 0;
        let mut labels: Vec<String> = Vec::with_capacity(self.rows.len());
        for row in &self.rows {
            let label = if let Some(parent) = row.parent {
                next_child[parent] += 1;
                let index = next_child[parent];
                if row.depth == 1 {
                    index.to_string()
                } else {
                    format!("{}.{index}", labels[parent])
                }
            } else {
                roots += 1;
                roman(roots)
            };
            labels.push(label);
        }
        labels
    }

    pub fn remove(&self, source: &str, index: usize) -> Result<String> {
        let row = self
            .rows
            .get(index)
            .context("This outline section changed")?;
        let mut updated = source.to_owned();
        updated.replace_range(row.start..row.end, "");
        Ok(updated)
    }

    pub fn title(&self, index: usize, source: &str) -> String {
        let row = &self.rows[index];
        let mut title = source[row.title.clone()].to_owned();
        for range in row.title_links.iter().rev() {
            title.replace_range(
                range.start - row.title.start..range.end - row.title.start,
                "",
            );
        }
        title.trim().to_owned()
    }

    pub fn attach(&self, source: &str, index: usize, link: &str) -> Result<String> {
        let row = self
            .rows
            .get(index)
            .context("This outline section changed")?;
        let mut updated = source.to_owned();
        updated.insert_str(row.title.end, &format!(" {link}"));
        Ok(updated)
    }

    pub fn note(&self, index: usize, source: &str) -> String {
        source[self.rows[index].note.clone()]
            .lines()
            .map(str::trim)
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn add(&self, source: &str, parent: Option<usize>, title: &str) -> Result<String> {
        ensure!(!title.trim().is_empty(), "Enter a section title");
        let mut updated = source.to_owned();
        let newline = line_ending(source);
        let (position, indent) = match parent {
            Some(index) => {
                let row = self
                    .rows
                    .get(index)
                    .context("This outline section changed")?;
                // Insert before trailing blank lines so the new item remains inside its parent.
                let end = source[..row.end].trim_end_matches(['\r', '\n']).len();
                (end, row.indent)
            }
            None => (source.trim_end_matches(['\r', '\n']).len(), 0),
        };
        let leading = if position == 0 { "" } else { newline };
        let trailing = if position == source.len() {
            newline
        } else {
            ""
        };
        updated.insert_str(
            position,
            &format!(
                "{leading}{}- {}{trailing}",
                " ".repeat(indent),
                one_line(title)
            ),
        );
        Ok(updated)
    }

    pub fn add_after(&self, source: &str, index: usize, title: &str) -> Result<String> {
        ensure!(!title.trim().is_empty(), "Enter a section title");
        let row = self
            .rows
            .get(index)
            .context("This outline section changed")?;
        let prefix = &source[row.start..row.title.start];
        let end = source[..row.end].trim_end_matches(['\r', '\n']).len();
        let newline = line_ending(source);
        let mut updated = source.to_owned();
        updated.insert_str(
            end,
            &format!(
                "{newline}{prefix}{}{}",
                one_line(title),
                if end == source.len() { newline } else { "" }
            ),
        );
        Ok(updated)
    }

    pub fn chapter_row(&self, chapter: &Path) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| row.chapters.iter().any(|path| path == chapter))
    }

    pub fn move_row(&self, source: &str, from: usize, to: usize) -> Result<String> {
        let from_row = self.rows.get(from).context("The dragged section changed")?;
        let to_row = self
            .rows
            .get(to)
            .context("The destination section changed")?;
        let placement = if from_row.start < to_row.start && from_row.parent == to_row.parent {
            OutlineDrop::After
        } else {
            OutlineDrop::Before
        };
        self.move_branch(source, from, to, placement)
    }

    pub fn move_branch(
        &self,
        source: &str,
        from: usize,
        to: usize,
        placement: OutlineDrop,
    ) -> Result<String> {
        let from = self.rows.get(from).context("The dragged section changed")?;
        let to = self
            .rows
            .get(to)
            .context("The destination section changed")?;
        if from.start == to.start {
            return Ok(source.to_owned());
        }
        ensure!(
            !(from.start..from.end).contains(&to.start),
            "A section cannot move into its own branch"
        );
        let old_indent = leading_indent(&source[from.start..]);
        let new_indent = match placement {
            OutlineDrop::Inside => to.indent,
            OutlineDrop::Before | OutlineDrop::After => leading_indent(&source[to.start..]),
        };
        let branch: String = source[from.start..from.end]
            .split_inclusive('\n')
            .map(|line| {
                if line.trim().is_empty() {
                    line.to_owned()
                } else {
                    let strip = old_indent.min(leading_indent(line));
                    format!("{}{}", " ".repeat(new_indent), &line[strip..])
                }
            })
            .collect();
        let branch = branch.trim_end_matches(['\r', '\n']);
        let mut updated = source.to_owned();
        updated.replace_range(from.start..from.end, "");
        let target = match placement {
            OutlineDrop::Before => to.start,
            OutlineDrop::After => to.end,
            // Insert before trailing blank lines so the nested section stays inside its parent.
            OutlineDrop::Inside => source[..to.end].trim_end_matches(['\r', '\n']).len(),
        };
        let destination = if from.start < target {
            target - (from.end - from.start)
        } else {
            target
        };
        let newline = line_ending(source);
        let leading = if destination > 0 && !updated[..destination].ends_with('\n') {
            newline
        } else {
            ""
        };
        let trailing = if destination == updated.len()
            || !updated[destination..].starts_with(['\r', '\n'])
        {
            newline
        } else {
            ""
        };
        updated.insert_str(destination, &format!("{leading}{branch}{trailing}"));
        Ok(updated)
    }

    pub fn rename(&self, source: &str, index: usize, title: &str) -> Result<String> {
        ensure!(!title.trim().is_empty(), "Enter a section title");
        let row = self
            .rows
            .get(index)
            .context("This outline section changed")?;
        let mut updated = source.to_owned();
        let mut replacement = one_line(title);
        for link in &row.title_links {
            replacement.push(' ');
            replacement.push_str(&source[link.clone()]);
        }
        updated.replace_range(row.title.clone(), &replacement);
        Ok(updated)
    }

    pub fn set_note(&self, source: &str, index: usize, note: &str) -> Result<String> {
        let row = self
            .rows
            .get(index)
            .context("This outline section changed")?;
        let mut updated = source.to_owned();
        let newline = line_ending(source);
        let leading = if row.note.start > 0 && !source[..row.note.start].ends_with('\n') {
            newline
        } else {
            ""
        };
        let indent = " ".repeat(row.indent);
        let mut replacement = String::new();
        for line in note.lines().map(str::trim).filter(|line| !line.is_empty()) {
            if replacement.is_empty() {
                replacement.push_str(leading);
            }
            replacement.push_str(&indent);
            replacement.push_str(line);
            replacement.push_str(newline);
        }
        updated.replace_range(row.note.clone(), &replacement);
        Ok(updated)
    }
}

fn list_marker(line: &str) -> Option<regex::Match<'_>> {
    static MARKER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[ \t]*(?:[-+*]|[0-9]{1,9}[.)])(?:[ \t]+|$)").unwrap());
    MARKER.find(line.trim_end_matches(['\r', '\n']))
}

fn roman(mut number: usize) -> String {
    let mut label = String::new();
    for (value, symbol) in [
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
    ] {
        while number >= value {
            label.push_str(symbol);
            number -= value;
        }
    }
    label
}

fn leading_indent(line: &str) -> usize {
    line.bytes()
        .take_while(|byte| *byte == b' ' || *byte == b'\t')
        .count()
}

fn line_ending(source: &str) -> &'static str {
    if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

fn one_line(text: &str) -> String {
    text.lines().map(str::trim).collect::<Vec<_>>().join(" ")
}
