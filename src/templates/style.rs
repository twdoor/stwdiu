use std::{collections::BTreeMap, fs, io::ErrorKind, path::Path};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

pub(crate) static DEFAULT_STYLE: RendererStyle = RendererStyle {
    width: None,
    drop_cap: None,
    scene_break: None,
    header_badge: None,
    accent: None,
    sections: BTreeMap::new(),
};

#[derive(Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct RendererStyle {
    pub(crate) width: Option<f32>,
    drop_cap: Option<bool>,
    scene_break: Option<String>,
    pub(crate) header_badge: Option<String>,
    pub(crate) accent: Option<String>,
    sections: BTreeMap<String, SectionStyle>,
}

impl RendererStyle {
    #[allow(dead_code)]
    pub(crate) fn read(folder: &Path) -> Result<Self> {
        Self::read_path(&folder.join("style.toml"))
    }

    pub(crate) fn read_path(path: &Path) -> Result<Self> {
        let source = match fs::read_to_string(path) {
            Ok(source) => source,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => {
                return Err(error).with_context(|| format!("Read {}", path.display()));
            }
        };
        let label = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("style.toml");
        Self::parse(&source).with_context(|| format!("Read {label}"))
    }

    pub(crate) fn parse(source: &str) -> Result<Self> {
        let style: Self = toml::from_str(source)?;
        if let Some(width) = style.width {
            ensure!(
                width.is_finite() && width > 0.,
                "width must be a positive number"
            );
        }
        if let Some(rule) = &style.scene_break {
            ensure!(
                !rule.chars().any(char::is_control),
                "scene_break must be on one line"
            );
        }
        if let Some(badge) = &style.header_badge {
            ensure!(
                !badge.chars().any(char::is_control),
                "header_badge must be on one line"
            );
        }
        if let Some(accent) = &style.accent {
            let hex = accent
                .strip_prefix('#')
                .context("accent must be a #rrggbb hex color")?;
            ensure!(
                hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()),
                "accent must be a #rrggbb hex color"
            );
        }
        for (heading, section) in &style.sections {
            ensure!(
                !heading.is_empty()
                    && heading.trim() == heading
                    && !heading.chars().any(char::is_control),
                "section names must match the text of a Markdown heading"
            );
            if let Some(columns) = section.columns {
                ensure!(
                    (1..=4).contains(&columns),
                    "section columns must be between 1 and 4"
                );
            }
            if let Some(badge) = &section.badge {
                ensure!(
                    !badge.chars().any(char::is_control),
                    "section badge must be on one line"
                );
            }
        }
        Ok(style)
    }

    pub(crate) fn markdown<'a>(&'a self, defaults: &'a Self) -> MarkdownStyle<'a> {
        MarkdownStyle {
            drop_cap: self.drop_cap.or(defaults.drop_cap).unwrap_or_default(),
            scene_break: self
                .scene_break
                .as_deref()
                .or(defaults.scene_break.as_deref())
                .filter(|rule| !rule.is_empty()),
            sections: &self.sections,
            default_sections: &defaults.sections,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct MarkdownStyle<'a> {
    pub(crate) drop_cap: bool,
    pub(crate) scene_break: Option<&'a str>,
    sections: &'a BTreeMap<String, SectionStyle>,
    default_sections: &'a BTreeMap<String, SectionStyle>,
}

impl MarkdownStyle<'_> {
    pub(crate) fn section(&self, heading: &str) -> Option<SectionStyle> {
        self.sections
            .get(heading)
            .or_else(|| self.default_sections.get(heading))
            .cloned()
    }
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct SectionStyle {
    pub(crate) layout: SectionLayout,
    pub(crate) tone: SectionTone,
    pub(crate) icon: Option<String>,
    pub(crate) badge: Option<String>,
    pub(crate) columns: Option<u8>,
    pub(crate) collapsible: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum SectionLayout {
    #[default]
    Card,
    Fields,
    Grid,
    Callout,
    Checklist,
    Banner,
    Quote,
    Collapsed,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum SectionTone {
    #[default]
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}
