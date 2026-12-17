use std::{
    collections::BTreeSet,
    fs,
    path::Path,
    sync::Arc,
};

use fontdb::{Database, Family, Query, Source, Style, Weight};
use ttf_parser::Face;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontRole {
    Regular,
    Bold,
    Italic,
    BoldItalic,
    Mono,
}

#[derive(Clone)]
pub struct FontFaceData {
    pub bytes: Arc<Vec<u8>>,
    pub face_index: u32,
    pub family: String,
    pub is_cff: bool,
    pub units_per_em: u16,
    pub ascender: i16,
    pub descender: i16,
}

impl FontFaceData {
    pub fn from_bytes(bytes: Arc<Vec<u8>>, face_index: u32, family: String) -> Option<Self> {
        let face = Face::parse(&bytes, face_index).ok()?;
        let is_cff = face.tables().glyf.is_none() && face.tables().cff.is_some();
        // Skip bitmap-only / unsupported fonts without vector outlines.
        if face.tables().glyf.is_none() && face.tables().cff.is_none() {
            return None;
        }
        Some(Self {
            units_per_em: face.units_per_em().max(1),
            ascender: face.ascender(),
            descender: face.descender(),
            bytes,
            face_index,
            family,
            is_cff,
        })
    }

    pub fn measure_str(&self, text: &str, size_pt: f32) -> f32 {
        let Ok(face) = Face::parse(&self.bytes, self.face_index) else {
            return fallback_measure(text, size_pt, false);
        };
        let scale = size_pt / f32::from(self.units_per_em);
        let mut total = 0.0f32;
        for ch in text.chars() {
            let gid = face.glyph_index(ch).unwrap_or(ttf_parser::GlyphId(0));
            let adv = face
                .glyph_hor_advance(gid)
                .map_or(f32::from(self.units_per_em) * 0.5, f32::from);
            total += adv * scale;
        }
        total
    }
}

#[derive(Clone, Default)]
pub struct ResolvedFontFamily {
    pub family_name: String,
    pub regular: Option<FontFaceData>,
    pub bold: Option<FontFaceData>,
    pub italic: Option<FontFaceData>,
    pub bold_italic: Option<FontFaceData>,
    pub mono: Option<FontFaceData>,
}

impl ResolvedFontFamily {
    pub fn face(&self, role: FontRole) -> Option<&FontFaceData> {
        match role {
            FontRole::Regular => self.regular.as_ref(),
            FontRole::Bold => self.bold.as_ref().or(self.regular.as_ref()),
            FontRole::Italic => self.italic.as_ref().or(self.regular.as_ref()),
            FontRole::BoldItalic => self
                .bold_italic
                .as_ref()
                .or(self.bold.as_ref())
                .or(self.italic.as_ref())
                .or(self.regular.as_ref()),
            FontRole::Mono => self.mono.as_ref().or(self.regular.as_ref()),
        }
    }

    pub fn measure(&self, role: FontRole, text: &str, size_pt: f32) -> f32 {
        if let Some(face) = self.face(role) {
            face.measure_str(text, size_pt)
        } else {
            fallback_measure(text, size_pt, role == FontRole::Mono)
        }
    }
}

fn fallback_measure(text: &str, size_pt: f32, mono: bool) -> f32 {
    if mono {
        return text.chars().count() as f32 * size_pt * 0.6;
    }
    text.chars()
        .map(|ch| match ch {
            ' ' => size_pt * 0.27,
            'i' | 'l' | 'I' | '!' | '.' | ',' | ':' | ';' | '\'' | '|' => size_pt * 0.28,
            'f' | 'j' | 'r' | 't' | '(' | ')' | '[' | ']' => size_pt * 0.34,
            'm' | 'w' | 'M' | 'W' => size_pt * 0.78,
            c if c.is_uppercase() => size_pt * 0.64,
            _ => size_pt * 0.50,
        })
        .sum()
}

pub struct FontCatalog {
    db: Database,
    families: Vec<String>,
}

impl FontCatalog {
    pub fn load(config_dir: &Path) -> Self {
        let mut db = Database::new();
        let user_fonts = config_dir.join("fonts");
        if user_fonts.is_dir() {
            db.load_fonts_dir(user_fonts);
        }
        #[cfg(not(test))]
        db.load_system_fonts();
        #[cfg(test)]
        {
            // Keep tests fast; load only a lightweight fallback serif if present.
            for path in [
                "/usr/share/fonts/dejavu-serif-fonts/DejaVuSerif.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf",
                "/usr/share/fonts/TTF/DejaVuSerif.ttf",
                "/usr/share/fonts/liberation-serif-fonts/LiberationSerif-Regular.ttf",
            ] {
                if Path::new(path).is_file() {
                    let _ = db.load_font_file(path);
                    break;
                }
            }
        }

        let mut names = BTreeSet::new();
        for face in db.faces() {
            if let Some((name, _)) = face.families.first()
                && !name.starts_with('.')
            {
                names.insert(name.clone());
            }
        }
        Self {
            db,
            families: names.into_iter().collect(),
        }
    }

    pub fn families(&self) -> &[String] {
        &self.families
    }

    pub fn resolve(&self, preferred: &str) -> ResolvedFontFamily {
        let mut candidates: Vec<&str> = Vec::new();
        if !preferred.trim().is_empty() {
            candidates.push(preferred.trim());
        }
        candidates.extend([
            "DejaVu Serif",
            "Liberation Serif",
            "Times New Roman",
            "Georgia",
            "Noto Serif",
            "Inter",
            "DejaVu Sans",
        ]);

        let mut chosen_name = preferred.trim().to_owned();
        let mut regular = None;
        for name in &candidates {
            if let Some(face) = self.query_face(name, Weight::NORMAL, Style::Normal) {
                chosen_name = face.family.clone();
                regular = Some(face);
                break;
            }
        }
        if regular.is_none()
            && let Some(first) = self.families.first()
            && let Some(face) = self.query_face(first, Weight::NORMAL, Style::Normal)
        {
            chosen_name = face.family.clone();
            regular = Some(face);
        }

        let bold = if !chosen_name.is_empty() {
            self.query_face(&chosen_name, Weight::BOLD, Style::Normal)
        } else {
            None
        };
        let italic = if !chosen_name.is_empty() {
            self.query_face(&chosen_name, Weight::NORMAL, Style::Italic)
        } else {
            None
        };
        let bold_italic = if !chosen_name.is_empty() {
            self.query_face(&chosen_name, Weight::BOLD, Style::Italic)
        } else {
            None
        };

        let mono = [
            "DejaVu Sans Mono",
            "Liberation Mono",
            "JetBrains Mono",
            "Fira Code",
            "Consolas",
            "Courier New",
        ]
        .into_iter()
        .find_map(|name| self.query_face(name, Weight::NORMAL, Style::Normal))
        .or_else(|| self.query_generic(Family::Monospace, Weight::NORMAL, Style::Normal));

        ResolvedFontFamily {
            family_name: chosen_name,
            regular,
            bold,
            italic,
            bold_italic,
            mono,
        }
    }

    fn query_face(&self, family: &str, weight: Weight, style: Style) -> Option<FontFaceData> {
        let id = self.db.query(&Query {
            families: &[Family::Name(family)],
            weight,
            style,
            ..Query::default()
        })?;
        self.load_face_by_id(id)
    }

    fn query_generic(&self, family: Family<'_>, weight: Weight, style: Style) -> Option<FontFaceData> {
        let id = self.db.query(&Query {
            families: &[family],
            weight,
            style,
            ..Query::default()
        })?;
        self.load_face_by_id(id)
    }

    fn load_face_by_id(&self, id: fontdb::ID) -> Option<FontFaceData> {
        let info = self.db.face(id)?;
        let family = info
            .families
            .first()
            .map(|(n, _)| n.clone())
            .unwrap_or_default();
        let bytes = match &info.source {
            Source::Binary(data) => Arc::new(data.as_ref().as_ref().to_vec()),
            Source::File(path) => Arc::new(fs::read(path).ok()?),
            Source::SharedFile(_, data) => Arc::new(data.as_ref().as_ref().to_vec()),
        };
        FontFaceData::from_bytes(bytes, info.index, family)
    }
}
