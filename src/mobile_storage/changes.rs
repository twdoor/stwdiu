//! Run structural edits with the desktop vault implementation. Publish only
//! the affected Markdown files, keeping the open editor out of the scratch tree.
use super::*;

#[derive(Clone)]
struct Change {
    path: PathBuf,
    before: Option<String>,
    after: Option<String>,
}

impl Change {
    fn write(&self, provider: &dyn VaultProvider, tree: &str, reverse: bool) -> Result<()> {
        let (from, to) = if reverse {
            (&self.after, &self.before)
        } else {
            (&self.before, &self.after)
        };
        match to {
            Some(text) => provider.write(tree, &self.path, from.as_deref(), text),
            None => provider.remove(
                tree,
                &self.path,
                from.as_deref().context("Missing original")?,
            ),
        }
        .with_context(|| format!("Save {}", self.path.display()))
    }
}

#[derive(Clone)]
pub(crate) struct Changes(Vec<Change>);

impl Changes {
    pub fn execute<T>(
        provider: &dyn VaultProvider,
        files: &Path,
        folder: &LinkedFolder,
        entries: BTreeMap<PathBuf, Entry>,
        folders: BTreeSet<PathBuf>,
        edit: impl FnOnce(&mut Vault) -> Result<T>,
    ) -> Result<(Self, T)> {
        let mut vault = Vault::scratch(&folder.cache(files))?;
        vault.folders = folders;
        vault.folders.insert(PathBuf::new());
        vault.entries = entries.clone();
        vault.index_wiki();
        vault.index_exports();
        let value = edit(&mut vault)?;
        let mut changes = vec![];
        let mut originals = entries;
        for (path, entry) in vault.entries {
            let before = originals.remove(&path).map(|e| e.text);
            if before.as_ref() != Some(&entry.text) {
                changes.push(Change {
                    path,
                    before,
                    after: Some(entry.text),
                });
            }
        }
        // Create the new drafts before linking them, remove move sources last.
        changes.sort_by_key(|change| change.before.is_some());
        changes.extend(originals.into_iter().map(|(path, entry)| Change {
            path,
            before: Some(entry.text),
            after: None,
        }));
        let changes = Self(changes);
        changes.commit(provider, files, folder, &vault.root.join("Attachments"))?;
        Ok((changes, value))
    }

    fn commit(
        &self,
        provider: &dyn VaultProvider,
        files: &Path,
        folder: &LinkedFolder,
        attachments: &Path,
    ) -> Result<()> {
        let tree = &folder.tree;
        let mut works = Vec::new();
        for change in &self.0 {
            let work = WorkingFile::new(files, folder, change.path.clone())?;
            let local = work.root.join(&change.path);
            if local.try_exists()? {
                ensure!(
                    work.original.try_exists()? && fs::read(&local)? == fs::read(&work.original)?,
                    "{} has unsaved edits on this device",
                    change.path.display()
                );
                works.push((work, change));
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
        if attachments.is_dir() {
            for file in fs::read_dir(attachments)? {
                let file = file?;
                if file.file_type()?.is_file() && !is_markdown(&file.path()) {
                    provider.create_image(
                        &folder.tree,
                        &Path::new("Attachments").join(file.file_name()),
                        &file.path(),
                    )?;
                }
            }
        }
        // A provider has no cross-document transaction. Check again on each
        // write, and roll back only bytes we can still prove we wrote.
        for (i, change) in self.0.iter().enumerate() {
            if let Err(error) = change.write(provider, tree, false) {
                for saved in self.0[..i].iter().rev() {
                    saved.write(provider, tree, true).with_context(|| {
                        format!(
                            "{error:#}. Could not restore {}. Check the folder before retrying",
                            saved.path.display()
                        )
                    })?;
                }
                return Err(error);
            }
        }
        if !self.0.is_empty() {
            Index::new(&folder.root(files), tree).record(
                self.0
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

    pub fn apply(&self, vault: &mut Vault) {
        if self.0.is_empty() {
            return;
        }
        for change in &self.0 {
            let path = &change.path;
            if let Some(text) = &change.after {
                vault
                    .folders
                    .extend(path.ancestors().skip(1).map(Path::to_owned));
                vault
                    .entries
                    .insert(path.clone(), Entry::read(path, text.clone()));
            } else {
                vault.entries.remove(path);
            }
        }
        vault.wiki_folders = vault
            .folders
            .iter()
            .filter(|path| wiki_root(path).is_some())
            .cloned()
            .collect();
        vault.index_wiki();
        vault.index_exports();
    }

    pub fn touches(&self, path: &Path) -> bool {
        self.0.iter().any(|change| change.path == path)
    }
}
