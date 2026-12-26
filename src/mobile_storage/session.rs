//! Mirror only desktop's per-device session records. Each device owns its
//! record. The desktop history implementation merges peers, cursors and goals.
use super::*;
use crate::config::{DeviceSession, valid_device_id};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub(crate) struct Sessions(Arc<Mutex<()>>);

fn record_id(name: &str) -> Option<&str> {
    name.strip_suffix(".toml").filter(|id| valid_device_id(id))
}

fn cover(session: &DeviceSession) -> Option<PathBuf> {
    let name = session.cover_image.as_deref()?;
    let (stem, extension) = name.strip_prefix("cover-")?.rsplit_once('.')?;
    (!stem.is_empty()
        && !extension.is_empty()
        && stem
            .bytes()
            .chain(extension.bytes())
            .all(|b| b.is_ascii_alphanumeric()))
    .then(|| Path::new(".twome").join(name))
}

const VAULT_META_FILES: &[&str] = &[
    ".twome/spellcheck.toml",
    ".twome/dictionary.txt",
    ".twome/plugins.toml",
    ".twome/modules.toml",
];

fn valid_plugin_data_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".json") else {
        return false;
    };
    !stem.is_empty()
        && !name.contains("..")
        && stem
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        && stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

fn merge_dictionary_lines(remote: &str, local: &str) -> String {
    let mut words = BTreeSet::new();
    for line in remote.lines().chain(local.lines()) {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            words.insert(trimmed.to_owned());
        }
    }
    let mut out = String::new();
    for word in words {
        out.push_str(&word);
        out.push('\n');
    }
    out
}

impl Sessions {
    pub fn pull(
        &self,
        provider: &dyn VaultProvider,
        tree: &str,
        root: &Path,
        device: Option<&str>,
    ) -> Result<bool> {
        let _guard = self.0.lock().unwrap();
        let directory = Path::new(".twome");
        let mut present = BTreeSet::new();
        for item in provider.list(tree, directory)? {
            let Some(id) = record_id(&item.name) else {
                continue;
            };
            if item.folder {
                continue;
            }
            let relative = directory.join(&item.name);
            let cache = root.join(&relative);
            present.insert(item.name.clone());
            if device == Some(id) && cache.try_exists()? {
                continue;
            }
            let raw = provider.read_listed(tree, &relative)?;
            let session: DeviceSession = toml::from_str(&raw)?;
            if let Some(image) = cover(&session)
                && !root.join(&image).try_exists()?
            {
                let temp = tempfile::NamedTempFile::new_in(root)?;
                // A missing cosmetic asset should not block the synced history.
                if provider.read_image(tree, &image, temp.path()).is_ok() {
                    fs::create_dir_all(root.join(directory))?;
                    temp.persist_noclobber(root.join(image))?;
                }
            }
            if fs::read_to_string(&cache).ok().as_ref() != Some(&raw) {
                replace(&cache, &raw)?;
            }
            if device == Some(id) {
                replace(&root.with_file_name("original").join(relative), &raw)?;
            }
        }
        let cache = root.join(directory);
        if cache.try_exists()? {
            for file in fs::read_dir(cache)? {
                let file = file?;
                if let Some(name) = file.file_name().to_str()
                    && record_id(name).is_some_and(|id| device != Some(id))
                    && !present.contains(name)
                {
                    fs::remove_file(file.path())?;
                }
            }
        }
        self.pull_metadata_locked(provider, tree, root)
    }

    fn pull_metadata_locked(
        &self,
        provider: &dyn VaultProvider,
        tree: &str,
        root: &Path,
    ) -> Result<bool> {
        let mut changed = false;
        let orig_root = root.with_file_name("original");
        for rel_str in VAULT_META_FILES {
            let rel = Path::new(rel_str);
            let local = root.join(rel);
            let original = orig_root.join(rel);
            let local_text = fs::read_to_string(&local).ok();
            let orig_text = fs::read_to_string(&original).ok();
            let remote_text = provider.optional(tree, rel).ok().flatten();
            // Do not overwrite unpushed local edits.
            if local_text != orig_text {
                continue;
            }
            match remote_text {
                Some(raw) => {
                    if local_text.as_deref() != Some(raw.as_str()) {
                        replace(&local, &raw)?;
                        changed = true;
                    }
                    if orig_text.as_deref() != Some(raw.as_str()) {
                        replace(&original, &raw)?;
                    }
                }
                None => {
                    if local.exists() {
                        let _ = fs::remove_file(&local);
                        changed = true;
                    }
                    if original.exists() {
                        let _ = fs::remove_file(&original);
                    }
                }
            }
        }
        let pdata_rel = Path::new(".twome/plugin-data");
        let mut remote_pdata = BTreeSet::new();
        if let Ok(items) = provider.list(tree, pdata_rel) {
            for item in items {
                if item.folder || !valid_plugin_data_name(&item.name) {
                    continue;
                }
                let rel = pdata_rel.join(&item.name);
                let local = root.join(&rel);
                let original = orig_root.join(&rel);
                let local_text = fs::read_to_string(&local).ok();
                let orig_text = fs::read_to_string(&original).ok();
                remote_pdata.insert(item.name.clone());
                if local_text != orig_text {
                    continue;
                }
                if let Ok(Some(raw)) = provider.optional(tree, &rel) {
                    if local_text.as_deref() != Some(raw.as_str()) {
                        replace(&local, &raw)?;
                        changed = true;
                    }
                    if orig_text.as_deref() != Some(raw.as_str()) {
                        replace(&original, &raw)?;
                    }
                }
            }
        }
        let local_pdata = root.join(pdata_rel);
        if local_pdata.try_exists()? {
            for entry in fs::read_dir(local_pdata)? {
                let entry = entry?;
                let Some(name) = entry.file_name().to_str().map(ToOwned::to_owned) else {
                    continue;
                };
                if !valid_plugin_data_name(&name) || remote_pdata.contains(&name) {
                    continue;
                }
                let rel = pdata_rel.join(&name);
                let local = root.join(&rel);
                let original = orig_root.join(&rel);
                let local_text = fs::read_to_string(&local).ok();
                let orig_text = fs::read_to_string(&original).ok();
                if local_text == orig_text {
                    let _ = fs::remove_file(&local);
                    if original.exists() {
                        let _ = fs::remove_file(&original);
                    }
                    changed = true;
                }
            }
        }
        Ok(changed)
    }

    pub fn push_metadata(
        &self,
        provider: &dyn VaultProvider,
        tree: &str,
        root: &Path,
    ) -> Result<()> {
        let _guard = self.0.lock().unwrap();
        let orig_root = root.with_file_name("original");
        let mut paths: Vec<PathBuf> = VAULT_META_FILES.iter().map(PathBuf::from).collect();
        let mut pdata_names = BTreeSet::new();
        for base in [root, orig_root.as_path()] {
            let dir = base.join(".twome/plugin-data");
            if let Ok(entries) = fs::read_dir(dir) {
                for entry in entries.flatten() {
                    if let Some(name) = entry.file_name().to_str()
                        && valid_plugin_data_name(name)
                    {
                        pdata_names.insert(name.to_owned());
                    }
                }
            }
        }
        for name in pdata_names {
            paths.push(Path::new(".twome/plugin-data").join(name));
        }

        for rel in paths {
            let local = root.join(&rel);
            let original = orig_root.join(&rel);
            let local_raw = fs::read_to_string(&local).ok();
            let expected = fs::read_to_string(&original).ok();
            if local_raw == expected {
                continue;
            }
            match (local_raw, expected) {
                (Some(mut raw), exp) => {
                    if rel == Path::new(".twome/dictionary.txt") {
                        match provider.write(tree, &rel, exp.as_deref(), &raw) {
                            Ok(()) => {
                                replace(&original, &raw)?;
                            }
                            Err(_) => {
                                if let Some(remote) = provider.optional(tree, &rel)? {
                                    raw = merge_dictionary_lines(&remote, &raw);
                                    provider.write(tree, &rel, Some(&remote), &raw)?;
                                    replace(&local, &raw)?;
                                    replace(&original, &raw)?;
                                } else {
                                    provider.write(tree, &rel, None, &raw)?;
                                    replace(&original, &raw)?;
                                }
                            }
                        }
                    } else {
                        if exp.is_some()
                            || provider.optional(tree, &rel)?.as_deref() != Some(raw.as_str())
                        {
                            provider.write(tree, &rel, exp.as_deref(), &raw)?;
                        }
                        replace(&original, &raw)?;
                    }
                }
                (None, Some(exp)) => {
                    provider.remove(tree, &rel, &exp)?;
                    let _ = fs::remove_file(&original);
                }
                (None, None) => {}
            }
        }
        Ok(())
    }

    pub fn push(
        &self,
        provider: &dyn VaultProvider,
        tree: &str,
        root: &Path,
        device: &str,
    ) -> Result<()> {
        // Read after acquiring the lock so an older job cannot publish stale state.
        let _guard = self.0.lock().unwrap();
        ensure!(valid_device_id(device), "Invalid device ID");
        let path = PathBuf::from(format!(".twome/{device}.toml"));
        let original = root.with_file_name("original").join(&path);
        if !root.join(&path).try_exists()? {
            return Ok(());
        }
        let raw = fs::read_to_string(root.join(&path))?;
        let expected = if original.try_exists()? {
            Some(fs::read_to_string(&original)?)
        } else {
            None
        };
        if expected.as_ref() == Some(&raw) {
            return Ok(());
        }
        let session: DeviceSession = toml::from_str(&raw)?;
        if let Some(image) = cover(&session)
            && expected
                .as_ref()
                .and_then(|raw| toml::from_str(raw).ok())
                .as_ref()
                .and_then(cover)
                .as_ref()
                != Some(&image)
        {
            let local = root.join(&image);
            if let Err(error) = provider.create_image(tree, &image, &local) {
                let temp = tempfile::NamedTempFile::new_in(root)?;
                if provider.read_image(tree, &image, temp.path()).is_err()
                    || fs::read(&local)? != fs::read(temp.path())?
                {
                    return Err(error);
                }
            }
        }
        if expected.is_some() || provider.optional(tree, &path)?.as_ref() != Some(&raw) {
            provider.write(tree, &path, expected.as_deref(), &raw)?;
        }
        replace(&original, &raw)
    }

    pub fn forget(&self, provider: &dyn VaultProvider, tree: &str) -> Result<()> {
        let _guard = self.0.lock().unwrap();
        provider.forget(tree)
    }
}
