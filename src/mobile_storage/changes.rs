//! Commit a planned `VaultPatch` through Android's `VaultProvider` without
//! cloning the vault or materializing a scratch directory on disk.
use std::sync::Arc;

use super::*;
use crate::vault::store::{FileChange, VaultPatch, VaultStore};

pub(crate) struct SafStore {
    provider: Arc<dyn VaultProvider>,
    files: PathBuf,
    folder: LinkedFolder,
}

impl SafStore {
    pub fn new(provider: Arc<dyn VaultProvider>, files: PathBuf, folder: LinkedFolder) -> Self {
        Self {
            provider,
            files,
            folder,
        }
    }
}

fn write_change(
    provider: &dyn VaultProvider,
    tree: &str,
    change: &FileChange,
    reverse: bool,
) -> Result<()> {
    let (from, to) = if reverse {
        (&change.after, &change.before)
    } else {
        (&change.before, &change.after)
    };
    match to {
        Some(text) => provider.write(tree, &change.path, from.as_deref(), text),
        None => provider.remove(
            tree,
            &change.path,
            from.as_deref().context("Missing original")?,
        ),
    }
    .with_context(|| format!("Save {}", change.path.display()))
}

impl VaultStore for SafStore {
    fn commit(&self, patch: &VaultPatch) -> Result<()> {
        if patch.is_empty() {
            return Ok(());
        }
        ensure!(
            patch.asset_moves.is_empty(),
            "Moving binary assets is not supported on SAF storage yet"
        );
        if let Some(trashed) = &patch.trashed {
            return super::trash(
                self.provider.as_ref(),
                &self.files,
                &self.folder,
                &trashed.path,
                &trashed.expected,
            );
        }
        let tree = &self.folder.tree;
        let provider = self.provider.as_ref();

        for (path, expected) in &patch.verify {
            if is_markdown(path) {
                let work = WorkingFile::new(&self.files, &self.folder, path.clone())?;
                let local = work.root.join(path);
                if local.try_exists()? {
                    ensure!(
                        work.original.try_exists()?
                            && fs::read(&local)? == fs::read(&work.original)?,
                        "{} has unsaved edits on this device",
                        path.display()
                    );
                }
            }
            ensure!(
                provider.read(tree, path)? == *expected,
                "{} changed elsewhere. Refresh the vault before trying again.",
                path.display()
            );
        }

        let mut works = Vec::new();
        for change in &patch.files {
            if change
                .path
                .file_name()
                .is_some_and(|name| name == WIKI_CATEGORY_FILE)
            {
                let parent = change.path.parent().context("Missing wiki category")?;
                validate(parent)?;
                ensure!(wiki_root(parent).is_some(), "Choose a wiki category");
            } else if change
                .path
                .file_name()
                .is_some_and(|name| name == MOODBOARD_FILE || name == KANBAN_FILE)
            {
                validate(&change.path)?;
            } else {
                let work = WorkingFile::new(&self.files, &self.folder, change.path.clone())?;
                let local = work.root.join(&change.path);
                if local.try_exists()? {
                    ensure!(
                        work.original.try_exists()?
                            && fs::read(&local)? == fs::read(&work.original)?,
                        "{} has unsaved edits on this device",
                        change.path.display()
                    );
                    works.push((work, change));
                }
            }
            if let Some(before) = &change.before {
                ensure!(
                    provider.read(tree, &change.path)? == *before,
                    "{} changed elsewhere. Refresh the vault before trying again.",
                    change.path.display()
                );
            } else {
                ensure!(
                    provider.optional(tree, &change.path)?.is_none(),
                    "{} already exists",
                    change.path.display()
                );
            }
        }

        let root = self.folder.root(&self.files);
        for folder in &patch.folders {
            validate(&folder.path)?;
            provider.create_folder(tree, &folder.path)?;
            Index::new(&root, tree).record_folder(&folder.path);
        }

        if !patch.assets.is_empty() {
            let cache = self.folder.cache(&self.files);
            fs::create_dir_all(&cache)?;
            for asset in &patch.assets {
                validate(&asset.path)?;
                let mut temp = tempfile::NamedTempFile::new_in(&cache)?;
                temp.write_all(&asset.bytes)?;
                if let Err(error) = provider.create_image(tree, &asset.path, temp.path()) {
                    // A previous attempt may have created the asset before its manifest
                    // failed. Only accept an existing file after comparing the actual bytes.
                    let existing = tempfile::NamedTempFile::new_in(&cache)?;
                    if provider
                        .read_image(tree, &asset.path, existing.path())
                        .is_err()
                        || fs::read(existing.path())? != asset.bytes
                    {
                        return Err(error)
                            .with_context(|| format!("Save {}", asset.path.display()));
                    }
                }
            }
        }

        // A provider has no cross-document transaction. Check again on each
        // write, and roll back only bytes we can still prove we wrote.
        for (i, change) in patch.files.iter().enumerate() {
            if let Err(error) = write_change(provider, tree, change, false) {
                for saved in patch.files[..i].iter().rev() {
                    write_change(provider, tree, saved, true).with_context(|| {
                        format!(
                            "{error:#}. Could not restore {}. Check the folder before retrying",
                            saved.path.display()
                        )
                    })?;
                }
                return Err(error);
            }
        }

        if !patch.files.is_empty() {
            Index::new(&root, tree).record(
                patch
                    .files
                    .iter()
                    .map(|change| (change.path.as_path(), change.after.as_deref())),
            );
        }

        for (work, change) in works {
            let local = work.root.join(&work.path);
            if let Some(text) = &change.after {
                replace(&local, text)?;
                replace(&work.original, text)?;
            } else {
                fs::remove_file(local)?;
                fs::remove_file(work.original)?;
            }
        }
        Ok(())
    }
}
