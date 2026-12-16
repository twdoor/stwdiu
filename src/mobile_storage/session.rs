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

impl Sessions {
    pub fn pull(
        &self,
        provider: &dyn VaultProvider,
        tree: &str,
        root: &Path,
        device: &str,
    ) -> Result<()> {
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
            if id == device && cache.try_exists()? {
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
            if id == device {
                replace(&root.with_file_name("original").join(relative), &raw)?;
            }
        }
        let cache = root.join(directory);
        if cache.try_exists()? {
            for file in fs::read_dir(cache)? {
                let file = file?;
                if let Some(name) = file.file_name().to_str()
                    && record_id(name).is_some_and(|id| id != device)
                    && !present.contains(name)
                {
                    fs::remove_file(file.path())?;
                }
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
