use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

#[cfg_attr(not(test), allow(dead_code))]
pub const DEFAULT_ASSETS_FOLDER: &str = "Assets";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AssetKind {
    Image,
    Audio,
    Video,
    Other,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AssetEntry {
    pub kind: AssetKind,
    pub size: u64,
}

pub fn classify_asset(path: &Path) -> Option<AssetKind> {
    let name = path.file_name()?.to_str()?;
    if name.starts_with('.') {
        return None;
    }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "bmp" | "ico" | "avif" | "tif"
        | "tiff" => Some(AssetKind::Image),
        "wav" | "mp3" | "ogg" | "flac" | "m4a" | "aac" | "opus" => Some(AssetKind::Audio),
        "mp4" | "webm" | "mov" | "mkv" => Some(AssetKind::Video),
        _ => None,
    }
}

#[cfg_attr(not(test), allow(dead_code))]
fn sanitize_stem(raw: &str) -> String {
    let mut out = String::new();
    let mut last_dash = true;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

#[cfg_attr(not(test), allow(dead_code))]
fn sanitize_extension(raw: &str) -> String {
    raw.trim()
        .trim_start_matches('.')
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect()
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn unique_named_asset_path(
    folder: &Path,
    stem: Option<&str>,
    extension: &str,
    existing: &BTreeSet<PathBuf>,
) -> PathBuf {
    let ext = sanitize_extension(extension);
    let ext = if ext.is_empty() { "bin" } else { ext.as_str() };
    let cleaned_stem = stem.map(sanitize_stem).filter(|s| !s.is_empty());
    let base = match cleaned_stem {
        Some(s) => s,
        None => {
            use std::hash::{BuildHasher, Hasher};
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            hasher.write_usize(existing.len());
            format!("asset-{:012x}", hasher.finish())
        }
    };
    let candidate = folder.join(format!("{base}.{ext}"));
    if !existing.contains(&candidate) {
        return candidate;
    }
    let mut suffix = 2usize;
    loop {
        let next = folder.join(format!("{base}-{suffix}.{ext}"));
        if !existing.contains(&next) {
            return next;
        }
        suffix += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_supported_media_and_ignores_docs_and_dotfiles() {
        assert_eq!(classify_asset(Path::new("hero.PNG")), Some(AssetKind::Image));
        assert_eq!(classify_asset(Path::new("hit.wav")), Some(AssetKind::Audio));
        assert_eq!(classify_asset(Path::new("clip.mp4")), Some(AssetKind::Video));
        assert_eq!(classify_asset(Path::new("note.md")), None);
        assert_eq!(classify_asset(Path::new("board.toml")), None);
        assert_eq!(classify_asset(Path::new(".hidden.png")), None);
        assert_eq!(classify_asset(Path::new("archive.zip")), None);
    }

    #[test]
    fn unique_named_asset_path_sanitizes_and_avoids_collisions() {
        let folder = Path::new("Assets");
        let mut existing = BTreeSet::new();
        let first = unique_named_asset_path(folder, Some("Hero Sketch!!"), ".PNG", &existing);
        assert_eq!(first, PathBuf::from("Assets/hero-sketch.png"));
        existing.insert(first);
        let second = unique_named_asset_path(folder, Some("Hero Sketch"), "png", &existing);
        assert_eq!(second, PathBuf::from("Assets/hero-sketch-2.png"));
        existing.insert(second);
        let third = unique_named_asset_path(folder, Some("Hero Sketch"), "png", &existing);
        assert_eq!(third, PathBuf::from("Assets/hero-sketch-3.png"));
        let fallback = unique_named_asset_path(folder, Some("!!!"), "webp", &existing);
        assert_eq!(fallback.parent(), Some(folder));
        let name = fallback.file_name().unwrap().to_string_lossy();
        assert!(name.starts_with("asset-"));
        assert!(name.ends_with(".webp"));
    }
}
