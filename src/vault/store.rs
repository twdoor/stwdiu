use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{ErrorKind, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use anyhow::{Context, Result, bail, ensure};

use super::{
    AssetEntry, BYOK_EXPORT, Entry, Kind, Vault, WIKI_CATEGORY_FILE, WikiCategory, classify_asset,
    wiki_root,
};
use crate::{
    kanban::{KANBAN_FILE, KanbanBoard},
    moodboard::{MOODBOARD_FILE, Moodboard},
};

static ASSET_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderCreate {
    pub path: PathBuf,
    pub create_parents: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetWrite {
    pub path: PathBuf,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    pub path: PathBuf,
    /// `None` creates noclobber; `Some` checks that storage still holds these bytes.
    pub before: Option<String>,
    /// `None` deletes the file; `Some` writes these bytes.
    pub after: Option<String>,
    /// Optional source file to copy Unix permissions from when relocating on local storage.
    pub copy_permissions_from: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashOp {
    pub path: PathBuf,
    pub folder: bool,
    pub expected: Vec<(PathBuf, String)>,
}

/// Pure, storage-independent description of a vault mutation.
/// Planned in memory against `Vault`, committed by a `VaultStore`, then applied back to `Vault`.
#[derive(Clone, Debug, Default)]
pub struct VaultPatch {
    pub folders: Vec<FolderCreate>,
    pub assets: Vec<AssetWrite>,
    pub asset_moves: Vec<(PathBuf, PathBuf)>,
    pub files: Vec<FileChange>,
    pub verify: Vec<(PathBuf, String)>,
    pub trashed: Option<TrashOp>,
}

impl VaultPatch {
    pub fn is_empty(&self) -> bool {
        self.folders.is_empty()
            && self.assets.is_empty()
            && self.asset_moves.is_empty()
            && self.files.is_empty()
            && self.verify.is_empty()
            && self.trashed.is_none()
    }

    pub fn touches(&self, path: &Path) -> bool {
        self.files.iter().any(|change| change.path == path)
            || self
                .asset_moves
                .iter()
                .any(|(from, to)| from == path || to == path)
            || self
                .trashed
                .as_ref()
                .is_some_and(|trash| path.starts_with(&trash.path))
    }

    /// Apply a store-confirmed patch to the in-memory `Vault`.
    pub fn apply(&self, vault: &mut Vault) {
        if self.is_empty() {
            return;
        }
        if let Some(trash) = &self.trashed {
            vault.forget_trashed(&trash.path, trash.folder);
        }
        let mut wiki_changed = false;
        let mut exports_changed = false;
        let mut card_folders_changed = false;
        let mut media_changed = false;
        for folder in &self.folders {
            for ancestor in folder.path.ancestors() {
                vault.folders.insert(ancestor.to_owned());
                if wiki_root(ancestor).is_some() && ancestor != Path::new("Wikis") {
                    vault.wiki_folders.insert(ancestor.to_owned());
                    wiki_changed = true;
                }
            }
        }
        for asset in &self.assets {
            for ancestor in asset.path.ancestors().skip(1) {
                vault.folders.insert(ancestor.to_owned());
            }
            if let Some(kind) = classify_asset(&asset.path) {
                vault.assets.insert(
                    asset.path.clone(),
                    AssetEntry {
                        kind,
                        size: asset.bytes.len() as u64,
                    },
                );
                media_changed = true;
            }
        }
        for (from, to) in &self.asset_moves {
            for ancestor in to.ancestors().skip(1) {
                vault.folders.insert(ancestor.to_owned());
            }
            if let Some(entry) = vault.assets.remove(from) {
                vault.assets.insert(to.clone(), entry);
                media_changed = true;
            } else if let Some(kind) = classify_asset(to) {
                vault
                    .assets
                    .insert(to.clone(), AssetEntry { kind, size: 0 });
                media_changed = true;
            }
        }
        for change in &self.files {
            if change
                .path
                .file_name()
                .is_some_and(|name| name == MOODBOARD_FILE)
            {
                if let Some(raw) = &change.after {
                    if let Ok(board) = Moodboard::parse(raw) {
                        vault
                            .moodboards
                            .insert(change.path.clone(), (board, raw.clone()));
                    }
                    for ancestor in change.path.ancestors().skip(1) {
                        vault.folders.insert(ancestor.to_owned());
                    }
                } else {
                    vault.moodboards.remove(&change.path);
                }
                media_changed = true;
                continue;
            }
            if change
                .path
                .file_name()
                .is_some_and(|name| name == KANBAN_FILE)
            {
                if let Some(raw) = &change.after {
                    if let Ok(board) = KanbanBoard::parse(raw) {
                        vault
                            .kanbans
                            .insert(change.path.clone(), (board, raw.clone()));
                    }
                    for ancestor in change.path.ancestors().skip(1) {
                        vault.folders.insert(ancestor.to_owned());
                    }
                } else {
                    vault.kanbans.remove(&change.path);
                }
                card_folders_changed |= change.before.is_none() || change.after.is_none();
                media_changed = true;
                continue;
            }
            if change
                .path
                .file_name()
                .is_some_and(|name| name == WIKI_CATEGORY_FILE)
            {
                if let Some(folder) = change.path.parent() {
                    if let Some(raw) = &change.after {
                        if let Ok(category) = toml::from_str::<WikiCategory>(raw) {
                            vault
                                .wiki_categories
                                .insert(folder.to_owned(), (category, raw.clone()));
                        }
                        for ancestor in folder.ancestors() {
                            vault.folders.insert(ancestor.to_owned());
                            if wiki_root(ancestor).is_some() && ancestor != Path::new("Wikis") {
                                vault.wiki_folders.insert(ancestor.to_owned());
                                wiki_changed = true;
                            }
                        }
                    } else {
                        vault.wiki_categories.remove(folder);
                    }
                }
                continue;
            }
            if let Some(text) = &change.after {
                let was_export = vault.is_export(&change.path);
                let old_entry = vault.entries.get(&change.path);
                let was_wiki = old_entry.is_some_and(|e| e.kind == Kind::Wiki);
                let is_wiki = Kind::detect(&change.path, text) == Kind::Wiki;
                if was_wiki != is_wiki
                    || (is_wiki
                        && old_entry.is_none_or(|old| {
                            super::wiki_title(text) != super::wiki_title(&old.text)
                                || super::text_title(text) != super::text_title(&old.text)
                                || !super::wiki_aliases(text).eq(super::wiki_aliases(&old.text))
                        }))
                {
                    wiki_changed = true;
                }
                if old_entry.is_none()
                    || was_export
                    || text.contains(BYOK_EXPORT)
                    || old_entry.is_some_and(|old| old.text.contains(BYOK_EXPORT))
                {
                    exports_changed = true;
                }
                for ancestor in change.path.ancestors().skip(1) {
                    vault.folders.insert(ancestor.to_owned());
                    if wiki_root(ancestor).is_some() && ancestor != Path::new("Wikis") {
                        vault.wiki_folders.insert(ancestor.to_owned());
                    }
                }
                vault.index_entry(change.path.clone(), text.clone());
            } else if let Some(removed) = vault.entries.remove(&change.path) {
                if removed.kind == Kind::Wiki {
                    wiki_changed = true;
                }
                exports_changed = true;
                vault.invalidate_references();
            }
        }
        if card_folders_changed {
            vault.index_boards();
        } else if media_changed {
            vault.invalidate_references();
        }
        if wiki_changed {
            vault.index_wiki();
        }
        if exports_changed {
            vault.index_exports();
        }
    }
}

/// Persistence backend for committing a `VaultPatch`.
pub trait VaultStore: Send + Sync + 'static {
    fn commit(&self, patch: &VaultPatch) -> Result<()>;
}

/// Local filesystem `VaultStore` used on desktop and for Android's on-device vault.
#[derive(Clone, Debug)]
pub struct LocalFsStore {
    root: PathBuf,
}

impl LocalFsStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

impl VaultStore for LocalFsStore {
    fn commit(&self, patch: &VaultPatch) -> Result<()> {
        if patch.is_empty() {
            return Ok(());
        }
        if let Some(trash) = &patch.trashed {
            commit_trash(&self.root, trash)?;
            return Ok(());
        }
        for (path, expected) in &patch.verify {
            unchanged_file(&self.root, path, expected)?;
        }
        let mut permissions_cache = BTreeMap::new();
        for change in &patch.files {
            if let Some(before) = &change.before {
                let absolute = unchanged_file(&self.root, &change.path, before)?;
                if change.after.is_none() {
                    permissions_cache.insert(
                        change.path.clone(),
                        fs::symlink_metadata(&absolute)?.permissions(),
                    );
                }
            } else {
                // Pre-check destination doesn't already exist on disk if its parent exists.
                if let Ok(absolute) = safe_file(&self.root, &change.path, false) {
                    ensure!(
                        !absolute.try_exists()?,
                        "{} already exists",
                        change.path.display()
                    );
                }
            }
            if let Some(src) = &change.copy_permissions_from
                && !permissions_cache.contains_key(src)
            {
                let absolute = safe_file(&self.root, src, false)?;
                permissions_cache.insert(src.clone(), fs::symlink_metadata(&absolute)?.permissions());
            }
        }

        for (from, to) in &patch.asset_moves {
            let src = safe_file(&self.root, from, false)?;
            ensure!(
                fs::symlink_metadata(&src)?.is_file(),
                "{} is no longer a file",
                from.display()
            );
            if let Ok(dst) = safe_file(&self.root, to, false) {
                ensure!(!dst.try_exists()?, "{} already exists", to.display());
            }
        }

        let mut created_folders: Vec<PathBuf> = Vec::new();
        let mut created_assets: Vec<PathBuf> = Vec::new();
        let mut moved_assets: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut written_files: Vec<(PathBuf, Option<String>, String)> = Vec::new();
        let mut removed_files: Vec<(PathBuf, String, fs::Permissions)> = Vec::new();

        let result = (|| -> Result<()> {
            for folder in &patch.folders {
                let absolute = safe_file(&self.root, &folder.path, folder.create_parents)?;
                fs::create_dir(&absolute)
                    .with_context(|| format!("Create {}", absolute.display()))?;
                created_folders.push(absolute);
            }
            for asset in &patch.assets {
                let absolute = safe_file(&self.root, &asset.path, true)?;
                let mut temp = tempfile::NamedTempFile::new_in(
                    absolute.parent().context("Missing attachment folder")?,
                )?;
                temp.write_all(&asset.bytes)?;
                temp.as_file().sync_all()?;
                temp.persist_noclobber(&absolute)
                    .with_context(|| format!("Save {}", asset.path.display()))?;
                created_assets.push(absolute);
            }
            for (from, to) in &patch.asset_moves {
                let src = safe_file(&self.root, from, false)?;
                let mut missing_parents = Vec::new();
                if let Some(rel_parent) = to.parent() {
                    let mut cur = rel_parent;
                    while !cur.as_os_str().is_empty() && !self.root.join(cur).exists() {
                        missing_parents.push(self.root.join(cur));
                        match cur.parent() {
                            Some(p) => cur = p,
                            None => break,
                        }
                    }
                }
                missing_parents.reverse();
                let dst = safe_file(&self.root, to, true)?;
                for dir in missing_parents {
                    created_folders.push(dir);
                }
                fs::rename(&src, &dst)
                    .with_context(|| format!("Move {} to {}", from.display(), to.display()))?;
                moved_assets.push((src, dst));
            }
            for change in &patch.files {
                if let Some(after) = &change.after {
                    let create_parents = change.before.is_none();
                    let absolute = safe_file(&self.root, &change.path, create_parents)?;
                    let perms = change
                        .copy_permissions_from
                        .as_ref()
                        .and_then(|src| permissions_cache.get(src));
                    write_file(&absolute, after, change.before.as_deref(), perms)?;
                    written_files.push((absolute, change.before.clone(), after.clone()));
                } else {
                    let before = change.before.as_deref().context("Missing original")?;
                    let absolute = safe_file(&self.root, &change.path, false)?;
                    let perms = match permissions_cache.get(&change.path) {
                        Some(p) => p.clone(),
                        None => fs::symlink_metadata(&absolute)?.permissions(),
                    };
                    remove_unchanged(&absolute, before)?;
                    removed_files.push((absolute, before.to_owned(), perms));
                }
            }
            Ok(())
        })();

        let Err(error) = result else {
            return Ok(());
        };

        let mut rollback_errors = Vec::new();
        for (path, text, perms) in removed_files.iter().rev() {
            if let Err(err) = write_file(path, text, None, Some(perms)) {
                rollback_errors.push(err.to_string());
            }
        }
        // Preserve newly written files if a removed original could not be restored.
        if rollback_errors.is_empty() {
            for (path, before, after) in written_files.iter().rev() {
                let restored = if let Some(before) = before {
                    write_file(path, before, Some(after), None)
                } else {
                    remove_unchanged(path, after)
                };
                if let Err(err) = restored {
                    rollback_errors.push(err.to_string());
                }
            }
            for (src, dst) in moved_assets.iter().rev() {
                if let Err(err) = fs::rename(dst, src) {
                    rollback_errors.push(err.to_string());
                }
            }
            for asset in created_assets.iter().rev() {
                if let Err(err) = fs::remove_file(asset) {
                    rollback_errors.push(err.to_string());
                }
            }
            for folder in created_folders.iter().rev() {
                if let Err(err) = fs::remove_dir(folder) {
                    rollback_errors.push(err.to_string());
                }
            }
        }
        ensure!(
            rollback_errors.is_empty(),
            "{error:#}. Rollback was incomplete: {}",
            rollback_errors.join(", ")
        );
        Err(error)
    }
}

fn commit_trash(root: &Path, trash: &TrashOp) -> Result<()> {
    let source = if trash.folder {
        let source = safe_file(root, &trash.path, false)?;
        ensure!(
            fs::symlink_metadata(&source)?.is_dir(),
            "The original is no longer a folder"
        );
        for (file, expected) in &trash.expected {
            unchanged_file(root, file, expected)?;
        }
        source
    } else {
        for (file, expected) in &trash.expected {
            unchanged_file(root, file, expected)?;
        }
        safe_file(root, &trash.path, false)?
    };
    let placeholder = safe_file(root, Path::new(".twome/trash/placeholder"), true)?;
    let trash_dir = tempfile::Builder::new()
        .prefix("deleted-")
        .tempdir_in(placeholder.parent().context("Missing trash directory")?)?;
    let destination = trash_dir.path().join(&trash.path);
    fs::create_dir_all(destination.parent().context("Missing file folder")?)?;
    fs::rename(&source, &destination)
        .with_context(|| format!("Move {} to vault trash", trash.path.display()))?;
    let _ = trash_dir.keep();
    Ok(())
}

pub(super) fn safe_file(root: &Path, path: &Path, create_parent: bool) -> Result<PathBuf> {
    let parent = path.parent().context("Missing file folder")?;
    let mut folder = root.to_owned();
    for part in parent.components() {
        let Component::Normal(part) = part else {
            bail!("Invalid file path")
        };
        folder.push(part);
        match fs::symlink_metadata(&folder) {
            Ok(metadata) => ensure!(
                metadata.is_dir() && !metadata.is_symlink(),
                "Unsafe folder {}",
                folder.display()
            ),
            Err(error) if create_parent && error.kind() == ErrorKind::NotFound => {
                fs::create_dir(&folder).with_context(|| format!("Create {}", folder.display()))?
            }
            Err(error) => {
                return Err(error).with_context(|| format!("Open {}", folder.display()));
            }
        }
    }
    Ok(folder.join(path.file_name().context("Missing file name")?))
}

fn unchanged_file(root: &Path, path: &Path, expected: &str) -> Result<PathBuf> {
    let absolute = safe_file(root, path, false)?;
    ensure!(
        fs::symlink_metadata(&absolute)?.is_file() && fs::read_to_string(&absolute)? == expected,
        "{} changed since the operation started",
        path.display()
    );
    Ok(absolute)
}

fn write_file(
    path: &Path,
    text: &str,
    expected: Option<&str>,
    permissions: Option<&fs::Permissions>,
) -> Result<()> {
    let write = || -> Result<()> {
        let mut temporary =
            tempfile::NamedTempFile::new_in(path.parent().context("Missing parent folder")?)?;
        temporary.write_all(text.as_bytes())?;
        if let Some(expected) = expected {
            let metadata = fs::symlink_metadata(path)?;
            ensure!(
                metadata.is_file() && !metadata.is_symlink(),
                "The original is no longer a regular file"
            );
            ensure!(
                fs::read_to_string(path)? == expected,
                "The file changed outside Stwdiu. Your edits are still in the editor"
            );
            temporary
                .as_file()
                .set_permissions(metadata.permissions())?;
            temporary.as_file().sync_all()?;
            temporary.persist(path)?;
        } else {
            if let Some(permissions) = permissions {
                temporary.as_file().set_permissions(permissions.clone())?;
            }
            temporary.as_file().sync_all()?;
            temporary.persist_noclobber(path)?;
        }
        Ok(())
    };
    write().with_context(|| format!("Save {}", path.display()))
}

fn remove_unchanged(path: &Path, expected: &str) -> Result<()> {
    ensure!(
        fs::symlink_metadata(path)?.is_file() && fs::read_to_string(path)? == expected,
        "{} changed outside Stwdiu",
        path.display()
    );
    fs::remove_file(path).with_context(|| format!("Remove {}", path.display()))
}

pub(super) fn unique_asset_path(extension: &str) -> PathBuf {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u64(ASSET_COUNTER.fetch_add(1, Ordering::Relaxed));
    let id = hasher.finish();
    Path::new("Attachments").join(format!("image-{id:012x}.{extension}"))
}

/// Active in-place recorder used by `Vault::plan` to capture mutations without touching disk
/// and without cloning untouched entries in `Vault`.
#[derive(Default)]
pub(super) struct ActiveRecorder(pub(super) Option<PatchRecorder>);

impl Clone for ActiveRecorder {
    fn clone(&self) -> Self {
        Self(None)
    }
}

#[derive(Default)]
pub(super) struct PatchRecorder {
    orig_entries: BTreeMap<PathBuf, Option<Entry>>,
    orig_categories: BTreeMap<PathBuf, Option<(WikiCategory, String)>>,
    orig_moodboards: BTreeMap<PathBuf, Option<(Moodboard, String)>>,
    orig_kanbans: BTreeMap<PathBuf, Option<(KanbanBoard, String)>>,
    orig_assets: BTreeMap<PathBuf, Option<AssetEntry>>,
    added_folders: Vec<PathBuf>,
    removed_folders: Vec<PathBuf>,
    added_wiki_folders: Vec<PathBuf>,
    removed_wiki_folders: Vec<PathBuf>,
    create_folders: Vec<FolderCreate>,
    assets: Vec<AssetWrite>,
    asset_moves: Vec<(PathBuf, PathBuf)>,
    permissions_from: BTreeMap<PathBuf, PathBuf>,
    verify: Vec<(PathBuf, String)>,
    trashed: Option<TrashOp>,
    reindexed_wiki: bool,
    reindexed_exports: bool,
    reindexed_boards: bool,
}

impl Vault {
    /// Plan a vault mutation purely in memory without touching storage.
    /// Always leaves `self` unchanged; call `VaultStore::commit` then `VaultPatch::apply`.
    pub(crate) fn plan<T>(
        &mut self,
        op: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<(VaultPatch, T)> {
        self.record_patch(op, false)
    }

    /// Keep a successful edit visible while a mobile board save is queued.
    /// This avoids undoing the edit and parsing the same manifest again.
    pub(crate) fn stage_board_edit<T>(
        &mut self,
        op: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<(VaultPatch, T)> {
        self.record_patch(op, true)
    }

    fn record_patch<T>(
        &mut self,
        op: impl FnOnce(&mut Self) -> Result<T>,
        keep_changes: bool,
    ) -> Result<(VaultPatch, T)> {
        debug_assert!(self.recorder.0.is_none(), "nested Vault::plan call");
        let saved_revision = self.reference_revision.clone();
        self.recorder.0 = Some(PatchRecorder::default());
        let result = op(self);
        let recorder = self.recorder.0.take().unwrap();

        let patch = if result.is_ok() {
            Some(self.build_patch(&recorder))
        } else {
            None
        };
        if !keep_changes || result.is_err() {
            self.rollback_recorder(recorder, saved_revision);
        }
        let value = result?;
        Ok((patch.unwrap(), value))
    }

    /// Execute a vault mutation: if already inside `Vault::plan`, records into the active plan;
    /// otherwise plans, commits synchronously via `LocalFsStore`, and applies the confirmed patch.
    pub(super) fn run<T>(&mut self, op: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if self.recorder.0.is_some() {
            return op(self);
        }
        let (patch, value) = self.plan(op)?;
        LocalFsStore::new(&self.root).commit(&patch)?;
        patch.apply(self);
        Ok(value)
    }

    fn build_patch(&self, recorder: &PatchRecorder) -> VaultPatch {
        let trashed_path = recorder.trashed.as_ref().map(|t| t.path.as_path());
        let mut files = Vec::new();
        for (path, orig) in &recorder.orig_entries {
            if trashed_path.is_some_and(|t| path.starts_with(t)) {
                continue;
            }
            let before = orig.as_ref().map(|e| e.text.clone());
            let after = self.entries.get(path).map(|e| e.text.clone());
            if before != after {
                files.push(FileChange {
                    path: path.clone(),
                    before,
                    after,
                    copy_permissions_from: recorder.permissions_from.get(path).cloned(),
                });
            }
        }
        for (folder, orig) in &recorder.orig_categories {
            let path = folder.join(WIKI_CATEGORY_FILE);
            if trashed_path.is_some_and(|t| path.starts_with(t)) {
                continue;
            }
            let before = orig.as_ref().map(|(_, raw)| raw.clone());
            let after = self.wiki_categories.get(folder).map(|(_, raw)| raw.clone());
            if before != after {
                files.push(FileChange {
                    path,
                    before,
                    after,
                    copy_permissions_from: None,
                });
            }
        }
        for (path, orig) in &recorder.orig_moodboards {
            if trashed_path.is_some_and(|t| path.starts_with(t)) {
                continue;
            }
            let before = orig.as_ref().map(|(_, raw)| raw.clone());
            let after = self.moodboards.get(path).map(|(_, raw)| raw.clone());
            if before != after {
                files.push(FileChange {
                    path: path.clone(),
                    before,
                    after,
                    copy_permissions_from: None,
                });
            }
        }
        for (path, orig) in &recorder.orig_kanbans {
            if trashed_path.is_some_and(|t| path.starts_with(t)) {
                continue;
            }
            let before = orig.as_ref().map(|(_, raw)| raw.clone());
            let after = self.kanbans.get(path).map(|(_, raw)| raw.clone());
            if before != after {
                files.push(FileChange {
                    path: path.clone(),
                    before,
                    after,
                    copy_permissions_from: None,
                });
            }
        }
        // Create new files before updating links, and remove moved/undone originals last.
        files.sort_by_key(|change| match (&change.before, &change.after) {
            (None, Some(_)) => 0,
            (Some(_), Some(_)) => 1,
            _ => 2,
        });
        let touched: BTreeSet<&Path> = files.iter().map(|c| c.path.as_path()).collect();
        let verify = recorder
            .verify
            .iter()
            .filter(|(path, _)| !touched.contains(path.as_path()))
            .cloned()
            .collect();
        VaultPatch {
            folders: recorder.create_folders.clone(),
            assets: recorder.assets.clone(),
            asset_moves: recorder.asset_moves.clone(),
            files,
            verify,
            trashed: recorder.trashed.clone(),
        }
    }

    fn rollback_recorder(&mut self, recorder: PatchRecorder, saved_revision: std::rc::Rc<()>) {
        let mut invalidate_all =
            recorder.reindexed_wiki || recorder.reindexed_exports || recorder.reindexed_boards;
        for (path, orig) in recorder.orig_entries {
            let same_shape = orig.as_ref().zip(self.entries.get(&path)).is_some_and(|(a, b)| {
                a.title == b.title && a.kind == b.kind
            });
            if !same_shape {
                invalidate_all = true;
            } else {
                self.wiki_mentions.get_mut().remove(&path);
            }
            match orig {
                Some(entry) => {
                    self.entries.insert(path, entry);
                }
                None => {
                    self.entries.remove(&path);
                }
            }
        }
        for (folder, orig) in recorder.orig_categories {
            match orig {
                Some(cat) => {
                    self.wiki_categories.insert(folder, cat);
                }
                None => {
                    self.wiki_categories.remove(&folder);
                }
            }
        }
        for (path, orig) in recorder.orig_moodboards {
            invalidate_all = true;
            match orig {
                Some(board) => {
                    self.moodboards.insert(path, board);
                }
                None => {
                    self.moodboards.remove(&path);
                }
            }
        }
        for (path, orig) in recorder.orig_kanbans {
            invalidate_all = true;
            match orig {
                Some(board) => {
                    self.kanbans.insert(path, board);
                }
                None => {
                    self.kanbans.remove(&path);
                }
            }
        }
        for (path, orig) in recorder.orig_assets {
            invalidate_all = true;
            match orig {
                Some(asset) => {
                    self.assets.insert(path, asset);
                }
                None => {
                    self.assets.remove(&path);
                }
            }
        }
        for folder in recorder.added_folders {
            self.folders.remove(&folder);
        }
        for folder in recorder.removed_folders {
            self.folders.insert(folder);
        }
        for folder in recorder.added_wiki_folders {
            self.wiki_folders.remove(&folder);
        }
        for folder in recorder.removed_wiki_folders {
            self.wiki_folders.insert(folder);
        }
        if recorder.reindexed_boards {
            self.index_boards();
        }
        if recorder.reindexed_wiki {
            self.index_wiki();
        }
        if recorder.reindexed_exports {
            self.index_exports();
        }
        if invalidate_all {
            self.wiki_mentions.get_mut().clear();
            self.editor_references.get_mut().clear();
            *self.incoming_refs.get_mut() = None;
        }
        self.reference_revision = saved_revision;
        self.bump_content_revision();
    }

    pub(super) fn record_entry(&mut self, path: PathBuf, text: String) {
        if let Some(rec) = &mut self.recorder.0 {
            rec.orig_entries
                .entry(path.clone())
                .or_insert_with(|| self.entries.get(&path).cloned());
            for ancestor in path.ancestors().skip(1) {
                if self.folders.insert(ancestor.to_owned()) {
                    rec.added_folders.push(ancestor.to_owned());
                }
            }
        }
        self.index_entry(path, text);
    }

    pub(super) fn record_remove_entry(&mut self, path: &Path) -> Option<Entry> {
        let removed = self.entries.remove(path);
        if let Some(rec) = &mut self.recorder.0 {
            rec.orig_entries
                .entry(path.to_owned())
                .or_insert_with(|| removed.clone());
        }
        if removed.is_some() {
            self.invalidate_references();
        }
        removed
    }

    pub(super) fn record_folder(&mut self, path: PathBuf, create_parents: bool) {
        if let Some(rec) = &mut self.recorder.0 {
            rec.create_folders.push(FolderCreate {
                path: path.clone(),
                create_parents,
            });
            for ancestor in path.ancestors() {
                if self.folders.insert(ancestor.to_owned()) {
                    rec.added_folders.push(ancestor.to_owned());
                }
                if wiki_root(ancestor).is_some()
                    && ancestor != Path::new("Wikis")
                    && self.wiki_folders.insert(ancestor.to_owned())
                {
                    rec.added_wiki_folders.push(ancestor.to_owned());
                }
            }
        }
    }

    pub(super) fn record_category(&mut self, folder: PathBuf, category: WikiCategory, raw: String) {
        if let Some(rec) = &mut self.recorder.0 {
            rec.orig_categories
                .entry(folder.clone())
                .or_insert_with(|| self.wiki_categories.get(&folder).cloned());
        }
        self.wiki_categories.insert(folder, (category, raw));
    }

    pub(super) fn record_moodboard(&mut self, path: PathBuf, board: Moodboard, raw: String) {
        if let Some(rec) = &mut self.recorder.0 {
            rec.orig_moodboards
                .entry(path.clone())
                .or_insert_with(|| self.moodboards.get(&path).cloned());
            for ancestor in path.ancestors().skip(1) {
                if self.folders.insert(ancestor.to_owned()) {
                    rec.added_folders.push(ancestor.to_owned());
                }
            }
        }
        self.moodboards.insert(path, (board, raw));
        self.invalidate_references();
    }

    pub(super) fn record_kanban(&mut self, path: PathBuf, board: KanbanBoard, raw: String) {
        if let Some(rec) = &mut self.recorder.0 {
            rec.orig_kanbans
                .entry(path.clone())
                .or_insert_with(|| self.kanbans.get(&path).cloned());
            for ancestor in path.ancestors().skip(1) {
                if self.folders.insert(ancestor.to_owned()) {
                    rec.added_folders.push(ancestor.to_owned());
                }
            }
        }
        self.kanbans.insert(path, (board, raw));
        self.invalidate_references();
    }

    pub(super) fn record_asset(&mut self, path: PathBuf, bytes: Vec<u8>) {
        let size = bytes.len() as u64;
        if let Some(rec) = &mut self.recorder.0 {
            rec.assets.push(AssetWrite {
                path: path.clone(),
                bytes,
            });
            for ancestor in path.ancestors().skip(1) {
                if self.folders.insert(ancestor.to_owned()) {
                    rec.added_folders.push(ancestor.to_owned());
                }
            }
            if classify_asset(&path).is_some() {
                rec.orig_assets
                    .entry(path.clone())
                    .or_insert_with(|| self.assets.get(&path).cloned());
            }
        }
        if let Some(kind) = classify_asset(&path) {
            self.assets.insert(path, AssetEntry { kind, size });
            self.invalidate_references();
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn record_asset_move(&mut self, from: PathBuf, to: PathBuf) {
        let moved = self.assets.remove(&from);
        if let Some(rec) = &mut self.recorder.0 {
            rec.orig_assets
                .entry(from.clone())
                .or_insert_with(|| moved.clone());
            rec.orig_assets
                .entry(to.clone())
                .or_insert_with(|| self.assets.get(&to).cloned());
            rec.asset_moves.push((from, to.clone()));
            for ancestor in to.ancestors().skip(1) {
                if self.folders.insert(ancestor.to_owned()) {
                    rec.added_folders.push(ancestor.to_owned());
                }
            }
        }
        if let Some(entry) = moved {
            self.assets.insert(to, entry);
        }
        self.invalidate_references();
    }

    pub(super) fn record_permissions_from(&mut self, dest: PathBuf, src: PathBuf) {
        if let Some(rec) = &mut self.recorder.0 {
            rec.permissions_from.insert(dest, src);
        }
    }

    pub(super) fn record_verify(&mut self, path: PathBuf, expected: String) {
        if let Some(rec) = &mut self.recorder.0 {
            rec.verify.push((path, expected));
        }
    }

    pub(super) fn record_trash(&mut self, path: PathBuf, folder: bool, expected: Vec<(PathBuf, String)>) {
        if let Some(rec) = &mut self.recorder.0 {
            rec.trashed = Some(TrashOp {
                path: path.clone(),
                folder,
                expected,
            });
            if folder {
                let removed_entries: Vec<_> = self
                    .entries
                    .keys()
                    .filter(|file| file.starts_with(&path))
                    .cloned()
                    .collect();
                for file in removed_entries {
                    let entry = self.entries.remove(&file);
                    rec.orig_entries.entry(file).or_insert(entry);
                }
                let removed_folders: Vec<_> = self
                    .folders
                    .iter()
                    .filter(|f| f.starts_with(&path))
                    .cloned()
                    .collect();
                for f in removed_folders {
                    self.folders.remove(&f);
                    rec.removed_folders.push(f);
                }
                let removed_wiki: Vec<_> = self
                    .wiki_folders
                    .iter()
                    .filter(|f| f.starts_with(&path))
                    .cloned()
                    .collect();
                for f in removed_wiki {
                    self.wiki_folders.remove(&f);
                    rec.removed_wiki_folders.push(f);
                }
                let removed_cats: Vec<_> = self
                    .wiki_categories
                    .keys()
                    .filter(|f| f.starts_with(&path))
                    .cloned()
                    .collect();
                for f in removed_cats {
                    let cat = self.wiki_categories.remove(&f);
                    rec.orig_categories.entry(f).or_insert(cat);
                }
                let removed_moodboards: Vec<_> = self
                    .moodboards
                    .keys()
                    .filter(|f| f.starts_with(&path))
                    .cloned()
                    .collect();
                for f in removed_moodboards {
                    let board = self.moodboards.remove(&f);
                    rec.orig_moodboards.entry(f).or_insert(board);
                }
                let removed_kanbans: Vec<_> = self
                    .kanbans
                    .keys()
                    .filter(|f| f.starts_with(&path))
                    .cloned()
                    .collect();
                for f in removed_kanbans {
                    let board = self.kanbans.remove(&f);
                    rec.orig_kanbans.entry(f).or_insert(board);
                }
                let removed_assets: Vec<_> = self
                    .assets
                    .keys()
                    .filter(|f| f.starts_with(&path))
                    .cloned()
                    .collect();
                for f in removed_assets {
                    let asset = self.assets.remove(&f);
                    rec.orig_assets.entry(f).or_insert(asset);
                }
            } else if let Some(entry) = self.entries.remove(&path) {
                rec.orig_entries.entry(path).or_insert(Some(entry));
            }
            rec.reindexed_exports = true;
            rec.reindexed_wiki = true;
            rec.reindexed_boards = true;
        }
        self.index_boards();
        self.index_exports();
        self.index_wiki();
    }

    pub(super) fn reindex_boards_recorded(&mut self) {
        if let Some(rec) = &mut self.recorder.0 {
            rec.reindexed_boards = true;
        }
        self.index_boards();
    }

    pub(super) fn reindex_wiki_recorded(&mut self) {
        if let Some(rec) = &mut self.recorder.0 {
            rec.reindexed_wiki = true;
        }
        self.index_wiki();
        self.sync_wiki_category_kanban_cards_recorded();
    }

    pub(super) fn reindex_exports_recorded(&mut self) {
        if let Some(rec) = &mut self.recorder.0 {
            rec.reindexed_exports = true;
        }
        self.index_exports();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_leaves_vault_unchanged_until_applied_and_coalesces_edits() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();
        let note = vault.create(Kind::Text, "Draft").unwrap();
        let original = vault.entries[&note].text.clone();
        let revision = vault.reference_revision.clone();

        // A failed multi-step plan rolls back all intermediate mutations cleanly.
        let failed = vault.plan::<()>(|v| {
            v.save(&note, "# Draft\n\nTemporary.\n".into())?;
            v.create_folder("TempFolder")?;
            bail!("abort plan");
        });
        assert!(failed.is_err());
        assert_eq!(vault.entries[&note].text, original);
        assert!(!vault.folders.contains(Path::new("TempFolder")));
        assert!(std::rc::Rc::ptr_eq(&revision, &vault.reference_revision));

        // Multiple writes to the same file coalesce into one FileChange, and disk stays untouched.
        let (patch, created) = vault
            .plan(|v| {
                let extra = v.create(Kind::Text, "Second")?;
                v.save(&note, "# Draft\n\nFirst pass.\n".into())?;
                v.save(&note, "# Draft\n\nFinal pass.\n".into())?;
                Ok(extra)
            })
            .unwrap();
        assert_eq!(vault.entries[&note].text, original);
        assert!(!vault.entries.contains_key(&created));
        assert!(!dir.path().join(&created).exists());
        assert_eq!(patch.files.len(), 2);
        // Creates come before updates.
        assert_eq!(patch.files[0].path, created);
        assert!(patch.files[0].before.is_none());
        assert_eq!(patch.files[1].path, note);
        assert_eq!(patch.files[1].before.as_deref(), Some(original.as_str()));
        assert_eq!(
            patch.files[1].after.as_deref(),
            Some("# Draft\n\nFinal pass.\n")
        );

        LocalFsStore::new(&vault.root).commit(&patch).unwrap();
        patch.apply(&mut vault);
        assert_eq!(vault.entries[&note].text, "# Draft\n\nFinal pass.\n");
        assert!(vault.entries.contains_key(&created));
        assert!(dir.path().join(&created).exists());
    }

    #[test]
    fn local_store_rolls_back_created_assets_on_conflict() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();
        let page = vault.create(Kind::Wiki, "Harbor").unwrap();
        let (patch, ()) = vault
            .plan(|v| v.set_wiki_cover(&page, "png", b"fake-png"))
            .unwrap();
        assert_eq!(patch.assets.len(), 1);
        let asset_path = dir.path().join(&patch.assets[0].path);

        // Simulate an external edit before commit.
        fs::write(dir.path().join(&page), "# Harbor\n\nExternal edit\n").unwrap();
        assert!(LocalFsStore::new(&vault.root).commit(&patch).is_err());
        assert!(!asset_path.exists());
    }
}
