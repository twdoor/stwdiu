use std::{
    fs,
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    mobile_storage::VaultProvider,
    templates::{is_reserved_id, valid_id},
};

pub(crate) const OFFICIAL_REPO_URL: &str = "https://github.com/twdoor/stwdiu-plugins";
pub(crate) const OFFICIAL_RAW_BASE: &str =
    "https://raw.githubusercontent.com/twdoor/stwdiu-plugins/main";
pub(crate) const OFFICIAL_REGISTRY_URL: &str =
    "https://raw.githubusercontent.com/twdoor/stwdiu-plugins/main/registry.json";

const MAX_CATALOG_BYTES: usize = 2 * 1024 * 1024;
const MAX_PLUGIN_FILE_BYTES: usize = 2 * 1024 * 1024;
const MAX_PLUGIN_TOTAL_BYTES: usize = 8 * 1024 * 1024;
const MAX_PLUGIN_FILES: usize = 64;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct RegistryFile {
    pub(crate) path: String,
    pub(crate) sha256: String,
    #[serde(default)]
    pub(crate) size: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct CatalogPlugin {
    pub(crate) id: String,
    pub(crate) folder: String,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) description: String,
    #[serde(default)]
    pub(crate) author: Option<String>,
    #[serde(default)]
    pub(crate) plugin_version: Option<String>,
    #[serde(default = "default_manifest_version")]
    pub(crate) manifest_version: u32,
    #[serde(default)]
    pub(crate) min_app_version: Option<String>,
    #[serde(default)]
    pub(crate) icon: Option<String>,
    #[serde(default)]
    pub(crate) permissions: Vec<String>,
    #[serde(default)]
    pub(crate) capabilities: Vec<String>,
    pub(crate) files: Vec<RegistryFile>,
}

fn default_manifest_version() -> u32 {
    2
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct PluginCatalog {
    pub(crate) version: u32,
    #[serde(default)]
    pub(crate) repository: String,
    pub(crate) plugins: Vec<CatalogPlugin>,
}

pub(crate) fn fetch_catalog(provider: Option<&dyn VaultProvider>) -> Result<PluginCatalog> {
    fetch_catalog_with(OFFICIAL_REGISTRY_URL, |url, max_bytes| {
        fetch_https_bytes(url, max_bytes, provider)
    })
}

pub(crate) fn fetch_catalog_with(
    url: &str,
    mut fetch: impl FnMut(&str, usize) -> Result<Vec<u8>>,
) -> Result<PluginCatalog> {
    let bytes = fetch(url, MAX_CATALOG_BYTES).context("Fetch official plugin registry")?;
    parse_catalog(&bytes)
}

pub(crate) fn parse_catalog(bytes: &[u8]) -> Result<PluginCatalog> {
    let mut catalog: PluginCatalog =
        serde_json::from_slice(bytes).context("Parse official plugin registry JSON")?;
    ensure!(
        catalog.version == 1,
        "Unsupported plugin registry version {}",
        catalog.version
    );
    let mut valid_plugins = Vec::with_capacity(catalog.plugins.len());
    for entry in catalog.plugins {
        validate_entry(&entry)?;
        valid_plugins.push(entry);
    }
    catalog.plugins = valid_plugins;
    Ok(catalog)
}

pub(crate) fn validate_entry(entry: &CatalogPlugin) -> Result<()> {
    ensure!(
        valid_id(&entry.id) && !is_reserved_id(&entry.id),
        "Invalid or reserved plugin ID '{}'",
        entry.id
    );
    ensure!(
        valid_folder_slug(&entry.folder),
        "Invalid plugin folder slug '{}'",
        entry.folder
    );
    ensure!(!entry.name.trim().is_empty(), "Plugin '{}' has no name", entry.id);
    ensure!(
        !entry.files.is_empty() && entry.files.len() <= MAX_PLUGIN_FILES,
        "Plugin '{}' must list between 1 and {MAX_PLUGIN_FILES} files",
        entry.id
    );
    let mut has_manifest = false;
    let mut total_size: u64 = 0;
    for file in &entry.files {
        validate_relative_file_path(&file.path)?;
        if file.path == "plugin.toml" {
            has_manifest = true;
        }
        ensure!(
            file.sha256.len() == 64 && file.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid SHA-256 digest for '{}'",
            file.path
        );
        ensure!(
            file.size <= MAX_PLUGIN_FILE_BYTES as u64,
            "Plugin file '{}' exceeds size limit",
            file.path
        );
        total_size = total_size.saturating_add(file.size);
        ensure!(
            total_size <= MAX_PLUGIN_TOTAL_BYTES as u64,
            "Plugin '{}' exceeds total size limit",
            entry.id
        );
    }
    ensure!(
        has_manifest,
        "Plugin '{}' does not include plugin.toml",
        entry.id
    );
    Ok(())
}

pub(crate) fn install_plugin(
    config_dir: &Path,
    entry: &CatalogPlugin,
    replace_folder: Option<&Path>,
    provider: Option<&dyn VaultProvider>,
) -> Result<PathBuf> {
    install_plugin_with(
        config_dir,
        OFFICIAL_RAW_BASE,
        entry,
        replace_folder,
        |url, destination, max_bytes| download_https_file(url, destination, max_bytes, provider),
    )
}

pub(crate) fn install_plugin_with(
    config_dir: &Path,
    raw_base: &str,
    entry: &CatalogPlugin,
    replace_folder: Option<&Path>,
    mut download: impl FnMut(&str, &Path, usize) -> Result<()>,
) -> Result<PathBuf> {
    validate_entry(entry)?;
    fs::create_dir_all(config_dir)?;
    let plugins_dir = config_dir.join("plugins");
    fs::create_dir_all(&plugins_dir)?;

    let staging = tempfile::Builder::new()
        .prefix("stwdiu-plugin-stage-")
        .tempdir_in(config_dir)
        .context("Create plugin staging directory")?;
    let stage_root = staging.path().join(&entry.folder);
    fs::create_dir_all(&stage_root)?;

    let base = raw_base.trim_end_matches('/');
    let mut total_downloaded: usize = 0;
    for file in &entry.files {
        let rel = validate_relative_file_path(&file.path)?;
        let dest = stage_root.join(&rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        let url = format!("{base}/plugins/{}/{}", entry.folder, file.path);
        download(&url, &dest, MAX_PLUGIN_FILE_BYTES)
            .with_context(|| format!("Download {}", file.path))?;
        let bytes = fs::read(&dest).with_context(|| format!("Read downloaded {}", file.path))?;
        ensure!(
            bytes.len() <= MAX_PLUGIN_FILE_BYTES,
            "Downloaded file '{}' exceeded size limit",
            file.path
        );
        total_downloaded = total_downloaded.saturating_add(bytes.len());
        ensure!(
            total_downloaded <= MAX_PLUGIN_TOTAL_BYTES,
            "Downloaded plugin '{}' exceeded total size limit",
            entry.id
        );
        let actual_hash = sha256_hex(&bytes);
        ensure!(
            actual_hash.eq_ignore_ascii_case(&file.sha256),
            "Checksum mismatch for '{}'",
            file.path
        );
    }

    // Dry-run validate manifest, styles, themes, and Lua script before touching plugins/.
    super::validate_plugin_folder(&stage_root, &entry.id)?;

    let target = plugins_dir.join(&entry.folder);
    let backup = if target.exists() {
        let backup_dir = tempfile::Builder::new()
            .prefix("stwdiu-plugin-backup-")
            .tempdir_in(config_dir)
            .context("Create plugin backup directory")?;
        let backup_path = backup_dir.path().join(&entry.folder);
        fs::rename(&target, &backup_path).context("Back up previous plugin version")?;
        Some((backup_dir, backup_path))
    } else {
        None
    };

    if let Err(err) = fs::rename(&stage_root, &target) {
        if let Some((_backup_dir, backup_path)) = backup {
            let _ = fs::rename(backup_path, &target);
        }
        return Err(err).context("Install validated plugin");
    }

    // If an older copy lived under a different global folder name, clean it up so IDs do not collide.
    if let Some(old_folder) = replace_folder
        && old_folder != target
        && is_direct_child_of(&plugins_dir, old_folder)
    {
        let _ = fs::remove_dir_all(old_folder);
    }

    Ok(target)
}

pub(crate) fn uninstall_global_plugin(config_dir: &Path, folder: &Path) -> Result<()> {
    let plugins_dir = config_dir.join("plugins");
    ensure!(
        is_direct_child_of(&plugins_dir, folder),
        "Refusing to remove plugin outside the global plugins directory"
    );
    fs::remove_dir_all(folder)
        .with_context(|| format!("Remove plugin folder {}", folder.display()))?;
    Ok(())
}

pub(crate) fn has_update(installed: Option<&str>, available: Option<&str>) -> bool {
    let Some(avail_str) = available.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    let Some(inst_str) = installed.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    match (parse_version_tuple(inst_str), parse_version_tuple(avail_str)) {
        (Some(inst), Some(avail)) => avail > inst,
        _ => inst_str != avail_str,
    }
}

fn parse_version_tuple(raw: &str) -> Option<(u64, u64, u64)> {
    let core = raw.trim().trim_start_matches('v').split('-').next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn valid_folder_slug(slug: &str) -> bool {
    let mut bytes = slug.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

fn validate_relative_file_path(raw: &str) -> Result<PathBuf> {
    ensure!(
        !raw.is_empty() && !raw.contains('\\') && !raw.starts_with('/'),
        "Invalid relative plugin file path '{raw}'"
    );
    let path = Path::new(raw);
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(segment) => {
                let s = segment
                    .to_str()
                    .context("Plugin file path must be valid UTF-8")?;
                ensure!(
                    !s.is_empty() && !s.starts_with('.'),
                    "Hidden or empty path segment in '{raw}'"
                );
                out.push(segment);
            }
            _ => anyhow::bail!("Invalid path component in '{raw}'"),
        }
    }
    ensure!(!out.as_os_str().is_empty(), "Empty plugin file path");
    Ok(out)
}

fn is_direct_child_of(parent: &Path, candidate: &Path) -> bool {
    let Ok(parent_canon) = parent.canonicalize() else {
        return false;
    };
    let Ok(cand_canon) = candidate.canonicalize() else {
        return false;
    };
    cand_canon.is_dir() && cand_canon.parent() == Some(parent_canon.as_path())
}

fn fetch_https_bytes(
    url: &str,
    max_bytes: usize,
    provider: Option<&dyn VaultProvider>,
) -> Result<Vec<u8>> {
    ensure!(url.starts_with("https://"), "Only HTTPS URLs are allowed");
    if let Some(provider) = provider {
        return provider.http_get(url, max_bytes);
    }
    let mut command = Command::new("curl");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let max_size = max_bytes.to_string();
    let output = command
        .args([
            "--disable",
            "--globoff",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "10",
            "--max-time",
            "30",
            "--max-redirs",
            "5",
            "--max-filesize",
            &max_size,
            "--user-agent",
            "Stwdiu",
            "--",
            url,
        ])
        .stdin(Stdio::null())
        .output()
        .context("Could not start curl to load official plugins")?;
    ensure!(
        output.status.success(),
        "Could not load official plugins: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(output.stdout)
}

fn download_https_file(
    url: &str,
    destination: &Path,
    max_bytes: usize,
    provider: Option<&dyn VaultProvider>,
) -> Result<()> {
    ensure!(url.starts_with("https://"), "Only HTTPS URLs are allowed");
    if let Some(provider) = provider {
        provider.download_file(url, destination, max_bytes)?;
        return Ok(());
    }
    let mut command = Command::new("curl");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let max_size = max_bytes.to_string();
    let output = command
        .args([
            "--disable",
            "--globoff",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "10",
            "--max-time",
            "45",
            "--max-redirs",
            "5",
            "--max-filesize",
            &max_size,
            "--user-agent",
            "Stwdiu",
            "--output",
        ])
        .arg(destination)
        .args(["--", url])
        .stdin(Stdio::null())
        .output()
        .context("Could not start curl to download plugin")?;
    ensure!(
        output.status.success(),
        "Plugin download failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}

/// Self-contained FIPS 180-4 SHA-256 returning a 64-character lowercase hex string.
pub(crate) fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(((data.len() + 9 + 63) / 64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in padded.chunks_exact(64) {
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }

    let mut hex = String::with_capacity(64);
    for word in state {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{word:08x}");
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn sha256_matches_standard_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn version_comparison_detects_updates() {
        assert!(has_update(Some("1.0.0"), Some("1.0.1")));
        assert!(has_update(Some("1.0.0"), Some("1.2.0")));
        assert!(has_update(Some("1.9.9"), Some("2.0.0")));
        assert!(has_update(None, Some("1.0.0")));
        assert!(!has_update(Some("1.0.0"), Some("1.0.0")));
        assert!(!has_update(Some("1.2.0"), Some("1.1.9")));
        assert!(!has_update(Some("1.0.0"), None));
    }

    #[test]
    fn install_verifies_checksums_validates_manifest_and_uninstalls_cleanly() {
        let config = tempfile::tempdir().unwrap();
        let manifest = r#"
version = 2
id = "official.demo-pack"
name = "Demo Pack"
description = "Test catalog plugin"
author = "Stwdiu"
plugin_version = "1.0.0"
icon = "sparkles"
entry = "main.lua"
permissions = ["editor.write"]

[[commands]]
id = "say-hi"
name = "Say Hi"
context = "editor"
handler = "say_hi"
"#;
        let script = r#"
function say_hi()
    stwdiu.editor.insert("hello")
end
"#;

        let mut remote_files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        remote_files.insert(
            "https://example.invalid/plugins/demo-pack/plugin.toml".into(),
            manifest.as_bytes().to_vec(),
        );
        remote_files.insert(
            "https://example.invalid/plugins/demo-pack/main.lua".into(),
            script.as_bytes().to_vec(),
        );

        let entry = CatalogPlugin {
            id: "official.demo-pack".into(),
            folder: "demo-pack".into(),
            name: "Demo Pack".into(),
            description: "Test catalog plugin".into(),
            author: Some("Stwdiu".into()),
            plugin_version: Some("1.0.0".into()),
            manifest_version: 2,
            min_app_version: Some("0.8.0".into()),
            icon: Some("sparkles".into()),
            permissions: vec!["editor.write".into()],
            capabilities: vec!["1 command".into(), "Lua".into()],
            files: vec![
                RegistryFile {
                    path: "plugin.toml".into(),
                    sha256: sha256_hex(manifest.as_bytes()),
                    size: manifest.len() as u64,
                },
                RegistryFile {
                    path: "main.lua".into(),
                    sha256: sha256_hex(script.as_bytes()),
                    size: script.len() as u64,
                },
            ],
        };

        // Tampered file fails SHA-256 verification and leaves plugins/ untouched.
        let bad_result = install_plugin_with(
            config.path(),
            "https://example.invalid",
            &entry,
            None,
            |url, dest, _| {
                if url.ends_with("main.lua") {
                    fs::write(dest, b"-- tampered")?;
                } else {
                    fs::write(dest, &remote_files[url])?;
                }
                Ok(())
            },
        );
        assert!(bad_result.is_err());
        assert!(!config.path().join("plugins").join("demo-pack").exists());

        // Valid files pass SHA-256 + manifest validation and install cleanly.
        let installed = install_plugin_with(
            config.path(),
            "https://example.invalid",
            &entry,
            None,
            |url, dest, _| {
                fs::write(dest, &remote_files[url])?;
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(installed, config.path().join("plugins").join("demo-pack"));

        let registry = crate::plugins::PluginRegistry::load(config.path(), None);
        assert!(registry.errors.is_empty());
        assert_eq!(registry.plugins.len(), 1);
        assert_eq!(registry.plugins[0].id, "official.demo-pack");

        // Uninstall removes the installed plugin cleanly and blocks paths outside plugins/.
        assert!(uninstall_global_plugin(config.path(), config.path()).is_err());
        uninstall_global_plugin(config.path(), &installed).unwrap();
        assert!(!installed.exists());
    }

    #[test]
    fn catalog_rejects_path_traversal_and_reserved_ids() {
        let bad_path = CatalogPlugin {
            id: "official.bad".into(),
            folder: "bad".into(),
            name: "Bad".into(),
            description: String::new(),
            author: None,
            plugin_version: None,
            manifest_version: 2,
            min_app_version: None,
            icon: None,
            permissions: Vec::new(),
            capabilities: Vec::new(),
            files: vec![RegistryFile {
                path: "../escape.toml".into(),
                sha256: "0".repeat(64),
                size: 10,
            }],
        };
        assert!(validate_entry(&bad_path).is_err());

        let reserved = CatalogPlugin {
            id: "stwdiu.core".into(),
            folder: "core".into(),
            name: "Core".into(),
            description: String::new(),
            author: None,
            plugin_version: None,
            manifest_version: 2,
            min_app_version: None,
            icon: None,
            permissions: Vec::new(),
            capabilities: Vec::new(),
            files: vec![RegistryFile {
                path: "plugin.toml".into(),
                sha256: "0".repeat(64),
                size: 10,
            }],
        };
        assert!(validate_entry(&reserved).is_err());
    }

    fn verify_registry_plugins(
        registry: &crate::plugins::PluginRegistry,
        config_dir: &Path,
        vault: &crate::vault::Vault,
    ) {
        assert!(
            registry.errors.is_empty(),
            "unexpected plugin load errors: {:?}",
            registry.errors
        );
        let (exports, err) = crate::export::load_export_templates_with_plugins(
            config_dir,
            &registry.export_templates(),
        );
        assert!(err.is_none(), "export template error: {err:?}");
        assert!(!exports.is_empty());

        for plugin in &registry.plugins {
            let settings = registry.effective_settings(plugin);
            for view in &plugin.views {
                let doc = view.template.as_ref().map(|id| {
                    let template = plugin.templates.iter().find(|t| t.id.as_ref() == id).unwrap();
                    crate::plugins::runtime::DocumentSnapshot {
                        path: "Example.md".into(),
                        title: "Example".into(),
                        kind: crate::vault::Kind::Text,
                        text: crate::templates::without_binding(&template.start("Example")).to_owned(),
                        words: 0,
                        selection: None,
                        selection_range: None,
                        cursor: None,
                        template_id: Some(id.clone()),
                        tags: Vec::new(),
                    }
                });
                let input = crate::plugins::runtime::CallInput {
                    vault: Some(vault),
                    document: doc.as_ref(),
                    settings: &settings,
                    state: &plugin.state,
                };
                plugin.render_view(view, &input).unwrap_or_else(|err| {
                    panic!(
                        "render view {}:{} failed: {err:#}",
                        plugin.id, view.id
                    )
                });
                let action = match (plugin.id.as_str(), view.id.as_str()) {
                    ("official.kanban", "board") => Some(("change", r#"{"kind":"add_card","column":"1","title":"Revise Act II"}"#)),
                    ("official.canvas", "mindmap") => Some(("add", "root")),
                    ("official.canvas", "whiteboard") => Some(("draw", r#"{"shapes":[],"links":[]}"#)),
                    _ => None,
                };
                if let Some((action, payload)) = action {
                    let out = plugin.handle_view_action(action, Some(payload), &input).unwrap();
                    assert!(matches!(out.effects.as_slice(), [crate::plugins::runtime::PluginEffect::SetDocumentText(_)]));
                }
            }
            for theme in &plugin.themes {
                crate::config::apply_plugin_theme(config_dir, &theme.full_id, &theme.toml_source)
                    .unwrap_or_else(|err| {
                        panic!("apply theme {} failed: {err:#}", theme.full_id)
                    });
            }
        }
    }

    #[test]
    #[ignore = "hits live GitHub raw registry"]
    fn live_official_registry_fetches_and_installs_all_plugins() {
        let config = tempfile::tempdir().unwrap();
        let vault_dir = tempfile::tempdir().unwrap();
        crate::config::initialize(config.path()).unwrap();
        let mut vault = crate::vault::Vault::open(vault_dir.path()).unwrap();
        let _ = vault.create(crate::vault::Kind::Text, "Draft One").unwrap();

        let catalog = fetch_catalog(None).expect("fetch live twdoor/stwdiu-plugins registry");
        assert!(!catalog.plugins.is_empty());
        for entry in &catalog.plugins {
            install_plugin(config.path(), entry, None, None)
                .unwrap_or_else(|err| panic!("install {} failed: {err:#}", entry.id));
        }
        let registry = crate::plugins::PluginRegistry::load(config.path(), Some(vault_dir.path()));
        assert_eq!(registry.plugins.len(), catalog.plugins.len());
        verify_registry_plugins(&registry, config.path(), &vault);
    }

    #[test]
    #[ignore = "validates sibling ../stwdiu-plugins checkout locally"]
    fn local_official_plugins_checkout_loads_and_renders_all_views() {
        let sibling = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("stwdiu-plugins");
        assert!(sibling.join("registry.json").is_file());
        let config = tempfile::tempdir().unwrap();
        let vault_dir = tempfile::tempdir().unwrap();
        crate::config::initialize(config.path()).unwrap();
        let mut vault = crate::vault::Vault::open(vault_dir.path()).unwrap();
        let _ = vault.create(crate::vault::Kind::Text, "Chapter One").unwrap();

        let raw = fs::read_to_string(sibling.join("registry.json")).unwrap();
        let catalog: PluginCatalog = serde_json::from_str(&raw).unwrap();
        assert_eq!(catalog.plugins.len(), 5);
        for entry in &catalog.plugins {
            let folder = sibling.join("plugins").join(&entry.folder);
            let prefix = format!("https://local/plugins/{}/", entry.folder);
            install_plugin_with(
                config.path(),
                "https://local",
                entry,
                None,
                |url, dest, _| {
                    let rel = url
                        .strip_prefix(&prefix)
                        .ok_or_else(|| anyhow::anyhow!("unexpected url {url}"))?;
                    let bytes = fs::read(folder.join(rel))?;
                    fs::write(dest, bytes)?;
                    Ok(())
                },
            )
            .unwrap_or_else(|err| panic!("install {} failed: {err:#}", entry.id));
        }

        let registry = crate::plugins::PluginRegistry::load(config.path(), Some(vault_dir.path()));
        assert_eq!(registry.plugins.len(), 5);
        verify_registry_plugins(&registry, config.path(), &vault);

        let sprints = registry.plugin("official.writing-sprints").unwrap();
        let s_settings = registry.effective_settings(sprints);
        let s_in = crate::plugins::runtime::CallInput {
            vault: Some(&vault),
            document: None,
            settings: &s_settings,
            state: &sprints.state,
        };
        sprints
            .handle_view_action("start_sprint", None, &s_in)
            .unwrap();
        sprints
            .handle_view_action("finish_sprint", None, &s_in)
            .unwrap();
        for v in &sprints.views {
            sprints.render_view(v, &s_in).unwrap();
        }
    }
}
