//! Android's tree URIs are opaque. Keep relative names and provider access
//! separate from the private filesystem used by the shared editor.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    kanban::{KANBAN_FILE, KanbanBoard},
    moodboard::{MOODBOARD_FILE, Moodboard},
    templates,
    vault::{
        AssetEntry, Entry, Kind, Vault, WIKI_CATEGORY_FILE, WikiCategory, classify_asset,
        file_title, is_markdown, portable_path, visible_path, wiki_root,
    },
};

#[derive(Clone, Debug, Deserialize)]
pub struct FolderItem {
    pub name: String,
    pub folder: bool,
    pub version: Option<FileVersion>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct FileVersion {
    pub id: String,
    pub modified: u64,
    pub size: u64,
}

pub use crate::config::AndroidInstaller;

#[derive(Clone, Debug, Deserialize)]
pub struct InstallerApp {
    pub package: String,
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApkInstallStatus {
    /// Android's system package installer confirmation dialog was opened.
    Prompted,
    /// Opened Android's "Install unknown apps" permission page for Stwdiu.
    PermissionRequested,
}

/// Calls run on a worker. A write must reject an unexpected original. None
/// means create a new file without replacing anything at the same path.
pub trait VaultProvider: Send + Sync + 'static {
    fn check_access(&self, tree: &str) -> Result<()>;
    fn pick(&self) -> Result<Option<(String, String)>>;
    fn pick_template_folder(&self) -> Result<Option<String>>;
    fn pick_image(&self, destination: &Path) -> Result<bool>;
    fn read_image(&self, tree: &str, path: &Path, destination: &Path) -> Result<()>;
    fn create_image(&self, tree: &str, path: &Path, source: &Path) -> Result<()>;
    /// Write an exported document (PDF, EPUB, or Markdown) from a local cache file into the vault.
    fn export_file(&self, tree: &str, path: &Path, source: &Path, _mime: &str) -> Result<()> {
        let bytes = fs::read(source)?;
        let text = String::from_utf8(bytes)
            .context("This storage provider only supports UTF-8 exports")?;
        self.write(tree, path, None, &text)
    }
    fn list(&self, tree: &str, path: &Path) -> Result<Vec<FolderItem>>;
    /// List plugin asset files (`.toml`, `.md`, `.lua`, `.css`, `.txt`, `.json`) without
    /// polluting the vault Markdown index cache.
    fn list_plugin_files(&self, tree: &str, path: &Path) -> Result<Vec<FolderItem>> {
        self.list(tree, path)
    }
    fn read(&self, tree: &str, path: &Path) -> Result<String>;
    fn optional(&self, tree: &str, path: &Path) -> Result<Option<String>>;
    fn trash(&self, tree: &str, path: &Path) -> Result<()>;
    /// Read a child of the folder just listed by the indexer.
    fn read_listed(&self, tree: &str, path: &Path) -> Result<String> {
        self.read(tree, path)
    }
    fn write(&self, tree: &str, path: &Path, expected: Option<&str>, text: &str) -> Result<()>;
    fn remove(&self, tree: &str, path: &Path, expected: &str) -> Result<()>;
    fn create_folder(&self, tree: &str, path: &Path) -> Result<()>;
    fn forget(&self, tree: &str) -> Result<()>;
    /// Sync OS status/navigation bars with Stwdiu's active theme (`0xRRGGBB`).
    fn sync_system_bars(&self, _dark: bool, _bg_rgb: u32) {}
    /// Recover a pending SAF folder pick if Android killed the process while the picker was open.
    fn take_pending_pick(&self) -> Result<Option<(String, String)>> {
        Ok(None)
    }
    /// Whether a physical external keyboard is currently connected.
    fn has_hardware_keyboard(&self) -> bool {
        false
    }
    fn open_external_url(&self, _url: &str) -> Result<()> {
        anyhow::bail!("Cannot open this link")
    }
    /// HTTPS GET returning UTF-8/raw response bytes (used for GitHub Releases & checksums).
    fn http_get(&self, _url: &str, _max_bytes: usize) -> Result<Vec<u8>> {
        anyhow::bail!("HTTPS requests are unavailable on this provider")
    }
    /// Streams an HTTPS download directly to `destination` and returns its lowercase SHA-256 hex.
    fn download_file(&self, _url: &str, _destination: &Path, _max_bytes: usize) -> Result<String> {
        anyhow::bail!("File downloads are unavailable on this provider")
    }
    fn apk_installers(&self) -> Result<Vec<InstallerApp>> {
        Ok(Vec::new())
    }
    /// Opens the per-app permission screen if needed, before downloading the APK.
    fn request_install_permission(&self) -> Result<bool> {
        anyhow::bail!("APK installation is unavailable on this provider")
    }
    fn install_apk(
        &self,
        _apk: &Path,
        _version: &str,
        _mode: crate::config::AndroidInstaller,
    ) -> Result<()> {
        anyhow::bail!("APK installation is unavailable on this provider")
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct LinkedFolder {
    pub id: u64,
    pub name: String,
    pub tree: String,
}

mod changes;
mod index;
mod session;
mod templates_import;
pub(crate) use changes::SafStore;
pub(crate) use index::{Check, Index};
pub(crate) use session::Sessions;
pub(crate) use templates_import::import_template;

impl LinkedFolder {
    pub fn is_local(&self) -> bool {
        self.tree.is_empty()
    }

    pub fn cache(&self, files: &Path) -> PathBuf {
        files.join("linked").join(self.id.to_string())
    }

    pub fn root(&self, files: &Path) -> PathBuf {
        self.cache(files).join("work")
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "view")]
pub(crate) enum Location {
    #[default]
    Library,
    Home { id: u64 },
    Folder { id: u64, path: PathBuf },
    Overview { id: u64, path: PathBuf },
    Editor { id: u64, path: PathBuf },
    Moodboard { id: u64, path: PathBuf },
    Kanban { id: u64, path: PathBuf },
    PluginView {
        id: u64,
        plugin_id: String,
        view_id: String,
    },
}

impl Location {
    pub fn id(&self) -> Option<u64> {
        match self {
            Self::Library => None,
            Self::Home { id }
            | Self::Folder { id, .. }
            | Self::Editor { id, .. }
            | Self::Overview { id, .. }
            | Self::Moodboard { id, .. }
            | Self::Kanban { id, .. }
            | Self::PluginView { id, .. } => Some(*id),
        }
    }
}

#[derive(Clone, Default, Deserialize, Serialize)]
pub(crate) struct Library {
    next_id: u64,
    pub current: Location,
    #[serde(default)]
    pub trail: Vec<Location>,
    pub folders: Vec<LinkedFolder>,
}

impl Library {
    pub fn empty() -> Self {
        Self {
            current: Location::Library,
            ..Self::default()
        }
    }

    pub fn load(config: &Path) -> Result<Self> {
        match fs::read_to_string(config.join("mobile.toml")) {
            Ok(raw) => Ok(toml::from_str(&raw)?),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.into()),
        }
    }

    pub fn save(&self, config: &Path) -> Result<()> {
        replace(&config.join("mobile.toml"), &toml::to_string(self)?)
    }

    pub fn is_local(&self, id: u64) -> bool {
        id == 0 || self.folder(id).is_ok_and(LinkedFolder::is_local)
    }

    pub fn vault_root(&self, files: &Path, id: u64) -> Result<PathBuf> {
        if id == 0 {
            Ok(files.join("Vault"))
        } else {
            Ok(self.folder(id)?.root(files))
        }
    }

    pub fn create_local(&mut self, files: &Path, name: String) -> Result<u64> {
        let name = name.trim().to_owned();
        ensure!(!name.is_empty(), "Enter a vault name");
        let id = self.allocate_id(files)?;
        let folder = LinkedFolder {
            id,
            name,
            tree: String::new(),
        };
        fs::create_dir_all(folder.root(files)).context("Create the on-device vault")?;
        self.folders.push(folder);
        Ok(id)
    }

    pub fn ensure_recovery_vault(&mut self, files: &Path) -> Result<u64> {
        if let Some(existing) = self
            .folders
            .iter()
            .find(|folder| folder.is_local() && folder.name == "Recovered")
        {
            return Ok(existing.id);
        }
        self.create_local(files, "Recovered".into())
    }

    fn allocate_id(&mut self, files: &Path) -> Result<u64> {
        // Never reuse a removed vault's working directory.
        loop {
            self.next_id = self.next_id.checked_add(1).context("No free vault ID")?;
            if !self.folders.iter().any(|folder| folder.id == self.next_id)
                && !files
                    .join("linked")
                    .join(self.next_id.to_string())
                    .try_exists()?
            {
                return Ok(self.next_id);
            }
        }
    }

    pub fn link(&mut self, files: &Path, tree: String, name: String) -> Result<u64> {
        if let Some(existing) = self.folders.iter_mut().find(|f| f.tree == tree) {
            existing.name = name;
            return Ok(existing.id);
        }
        let id = self.allocate_id(files)?;
        self.folders.push(LinkedFolder { id, tree, name });
        Ok(id)
    }

    pub fn folder(&self, id: u64) -> Result<&LinkedFolder> {
        self.folders
            .iter()
            .find(|f| f.id == id)
            .context("Open the folder again")
    }
}

pub(crate) fn list(
    provider: &dyn VaultProvider,
    tree: &str,
    path: &Path,
) -> Result<Vec<FolderItem>> {
    list_items(provider, tree, path, false, false)
}

fn list_items(
    provider: &dyn VaultProvider,
    tree: &str,
    path: &Path,
    metadata: bool,
    index_extras: bool,
) -> Result<Vec<FolderItem>> {
    if !path.as_os_str().is_empty() {
        validate(path)?;
    }
    let mut items = provider.list(tree, path)?;
    items.retain(|entry| {
        if metadata && !entry.folder && entry.name == WIKI_CATEGORY_FILE {
            return true;
        }
        let path = Path::new(&entry.name);
        path.file_name() == Some(path.as_os_str())
            && validate(path).is_ok()
            && (entry.folder
                || is_markdown(path)
                || (index_extras
                    && (entry.name == MOODBOARD_FILE
                        || entry.name == KANBAN_FILE
                        || classify_asset(path).is_some())))
    });
    items.sort_by_cached_key(|entry| (!entry.folder, entry.name.to_lowercase()));
    items.dedup_by(|a, b| a.name == b.name && a.folder == b.folder);
    Ok(items)
}

fn validate(path: &Path) -> Result<()> {
    let name = path.to_str().context("Unsupported name")?;
    ensure!(
        visible_path(name)? == path && (cfg!(windows) || !name.contains('\\')),
        "Invalid vault path"
    );
    Ok(())
}

#[allow(dead_code)]
pub(crate) fn new_document(
    vault: &Vault,
    directory: &Path,
    name: &str,
    template: &templates::Template,
    initial: &str,
) -> Result<(PathBuf, String)> {
    new_document_with_vars(vault, directory, name, template, initial, &BTreeMap::new())
}

pub(crate) fn new_document_with_vars(
    vault: &Vault,
    directory: &Path,
    name: &str,
    template: &templates::Template,
    initial: &str,
    vars: &BTreeMap<String, String>,
) -> Result<(PathBuf, String)> {
    let filename = visible_path(name)?;
    ensure!(
        filename.file_name() == Some(filename.as_os_str()) && !name.contains('\\'),
        "Enter a filename without folders"
    );
    let (path, text) = vault.prepare_document_with_vars(template, directory, name, initial, vars)?;
    validate(&path)?;
    Ok((path, text))
}

/// Only opened Markdown files are staged. The last confirmed bytes live
/// outside the vault so the editor never indexes them. A difference survives
/// process death, even if Android interrupted an in-flight provider write.
#[derive(Clone)]
pub(crate) struct WorkingFile {
    pub root: PathBuf,
    pub path: PathBuf,
    pub(crate) tree: String,
    original: PathBuf,
}

impl WorkingFile {
    pub fn new(files: &Path, folder: &LinkedFolder, path: PathBuf) -> Result<Self> {
        validate(&path)?;
        ensure!(is_markdown(&path), "Choose a Markdown document");
        Ok(Self {
            root: folder.root(files),
            original: folder.cache(files).join("original").join(&path),
            path,
            tree: folder.tree.clone(),
        })
    }

    pub fn open(&self, provider: &dyn VaultProvider, create: Option<String>) -> Result<bool> {
        let local = self.root.join(&self.path);
        let cached = if local.try_exists()? {
            let text = fs::read_to_string(&local)?;
            if !self.original.try_exists()? || fs::read_to_string(&self.original)? != text {
                ensure!(create.is_none(), "This document has unsaved local edits");
                return Ok(true);
            }
            Some(text)
        } else {
            None
        };
        let create_new = create.is_some();
        let text = match create {
            Some(text) => {
                provider.write(&self.tree, &self.path, None, &text)?;
                text
            }
            None => provider.read(&self.tree, &self.path)?,
        };
        if cached.as_ref() != Some(&text) {
            replace(&local, &text)?;
            replace(&self.original, &text)?;
            if cached.is_some() || create_new {
                Index::new(&self.root, &self.tree)
                    .record([(self.path.as_path(), Some(text.as_str()))]);
            }
        }
        Ok(false)
    }

    /// Parse linked documents on the provider worker. Only the selected file
    /// has a working copy. A previous visit's cache cannot resurrect a removed
    /// chapter or overwrite an interrupted save while we build the index.
    pub fn index(
        &self,
        provider: &dyn VaultProvider,
        scan: Scan,
        cancel: &AtomicBool,
    ) -> Result<Documents> {
        let text = fs::read_to_string(self.root.join(&self.path))?;
        let current = Entry::read(&self.path, text);
        let mut documents = Documents::default();
        // An older compiled export looks like plain prose until its numbered
        // snapshots and chapter originals have been indexed.
        let possible_export = self.path.parent().and_then(Path::file_name) == self.path.file_stem();
        // Template views can show links even inside fenced drawing data.
        let linked_template = crate::templates::binding(&current.text).is_some()
            && (current.text.contains("[[") || current.text.contains("]("));
        if matches!(scan, Scan::Links)
            || (matches!(scan, Scan::Auto)
                && (current.kind != Kind::Text || possible_export || linked_template))
        {
            documents = Documents::scan(provider, &self.tree, Some(&self.path), cancel)?;
            ensure!(
                !cancel.load(Ordering::Relaxed),
                "Stopped loading linked documents"
            );
        }
        documents.entries.insert(self.path.clone(), current);
        // A selected file may be a recovered draft. It is never safe to
        // publish that draft into a provider snapshot before a confirmed save.
        if documents.scanned
            && fs::read_to_string(&self.original).ok().as_ref()
                == Some(&documents.entries[&self.path].text)
        {
            let _ = Index::new(&self.root, &self.tree).rebuild(&documents, cancel);
        }
        Ok(documents)
    }

    pub fn sync(&self, provider: &dyn VaultProvider) -> Result<()> {
        let text = fs::read_to_string(self.root.join(&self.path))?;
        let original =
            fs::read_to_string(&self.original).context("Cannot verify the original file")?;
        // A previous write may have succeeded just before the process stopped.
        provider.write(&self.tree, &self.path, Some(&original), &text)?;
        replace(&self.original, &text)?;
        Index::new(&self.root, &self.tree).record([(self.path.as_path(), Some(text.as_str()))]);
        Ok(())
    }

    /// Keep a private recovery document before detaching a conflicting copy.
    /// No operation here changes the provider's original.
    pub fn recover(&self, private: &Path) -> Result<PathBuf> {
        let source = self.root.join(&self.path);
        let text = fs::read_to_string(&source)?;
        let folder = private.join("Texts");
        fs::create_dir_all(&folder)?;
        let mut copy = tempfile::Builder::new()
            .prefix(&format!("{} - local ", file_title(&self.path)))
            .suffix(".md")
            .tempfile_in(&folder)?;
        copy.write_all(text.as_bytes())?;
        let (_, path) = copy.keep()?;
        fs::remove_file(source)?;
        Ok(path.strip_prefix(private)?.to_owned())
    }
}

pub(crate) enum Scan {
    Auto,
    Links,
    Reuse,
}

#[derive(Default)]
pub(crate) struct Documents {
    pub entries: BTreeMap<PathBuf, Entry>,
    skipped: usize,
    pub scanned: bool,
    folders: BTreeSet<PathBuf>,
    categories: BTreeMap<PathBuf, (WikiCategory, String)>,
    moodboards: BTreeMap<PathBuf, (Moodboard, String)>,
    kanbans: BTreeMap<PathBuf, (KanbanBoard, String)>,
    assets: BTreeMap<PathBuf, AssetEntry>,
    versions: index::Versions,
}

impl Documents {
    // The background scan only contains parsed bodies for new or changed
    // files. Keep the editor's verified copy, including any pending draft.
    pub fn reconcile(mut self, vault: &mut Vault, open: &[&Path]) {
        vault
            .entries
            .retain(|path, _| self.versions.contains_key(path) || open.contains(&path.as_path()));
        for &path in open {
            self.entries.remove(path);
            self.folders
                .extend(path.ancestors().skip(1).map(Path::to_owned));
        }
        vault
            .wiki_categories
            .retain(|folder, _| self.versions.contains_key(&folder.join(WIKI_CATEGORY_FILE)));
        vault
            .moodboards
            .retain(|path, _| self.versions.contains_key(path));
        vault
            .kanbans
            .retain(|path, _| self.versions.contains_key(path));
        vault
            .assets
            .retain(|path, _| self.versions.contains_key(path));
        vault.entries.append(&mut self.entries);
        vault.wiki_categories.append(&mut self.categories);
        vault.moodboards.append(&mut self.moodboards);
        vault.kanbans.append(&mut self.kanbans);
        vault.assets.append(&mut self.assets);
        vault.folders = self.folders;
        vault.skipped = self.skipped;
        Self::reindex(vault);
    }

    pub fn apply(self, vault: &mut Vault) {
        if self.scanned {
            vault.entries = self.entries;
            vault.folders = self.folders;
            vault.wiki_categories = self.categories;
            vault.moodboards = self.moodboards;
            vault.kanbans = self.kanbans;
            vault.assets = self.assets;
            vault.skipped = self.skipped;
        } else {
            // Opening an indexed file still verifies its contents with the
            // provider. Keep parsed references and layouts when nothing changed.
            if self.entries.iter().all(|(path, entry)| {
                vault
                    .entries
                    .get(path)
                    .is_some_and(|old| old.text == entry.text)
            }) {
                return;
            }
            for path in self.entries.keys() {
                vault
                    .folders
                    .extend(path.ancestors().skip(1).map(Path::to_owned));
            }
            vault.entries.extend(self.entries);
        }
        Self::reindex(vault);
    }

    fn reindex(vault: &mut Vault) {
        vault.wiki_folders = vault
            .folders
            .iter()
            .filter(|p| wiki_root(p).is_some())
            .cloned()
            .collect();
        vault.index_boards();
        vault.index_wiki();
        vault.index_exports();
    }

    pub fn scan(
        provider: &dyn VaultProvider,
        tree: &str,
        selected: Option<&Path>,
        cancel: &AtomicBool,
    ) -> Result<Self> {
        Self::scan_changes(provider, tree, selected, cancel, &Default::default())
    }

    fn scan_changes(
        provider: &dyn VaultProvider,
        tree: &str,
        selected: Option<&Path>,
        cancel: &AtomicBool,
        known: &index::Versions,
    ) -> Result<Self> {
        let mut documents = Self {
            scanned: true,
            ..Self::default()
        };
        // A tree can be a whole cloud drive or contain cyclic aliases. Bound
        // the optional index independently of opening the user's chosen file.
        documents.folders.insert(PathBuf::new());
        let mut folders = vec![PathBuf::new()];
        let mut remaining = 10_000usize;
        let mut bytes = 64 * 1024 * 1024usize;
        while let Some(folder) = folders.pop() {
            ensure!(!cancel.load(Ordering::Relaxed), "Stopped opening the vault");
            let items =
                match list_items(provider, tree, &folder, wiki_root(&folder).is_some(), true) {
                Ok(items) => items,
                // A failed root listing must not look like an empty vault.
                // A directly opened file is still usable without its links.
                Err(error) if folder.as_os_str().is_empty() && selected.is_none() => {
                    return Err(error.context("Open vault"));
                }
                Err(_) => {
                    documents.skipped += 1;
                    continue;
                }
            };
            for item in items {
                ensure!(!cancel.load(Ordering::Relaxed), "Stopped opening the vault");
                let path = folder.join(item.name);
                if Some(path.as_path()) == selected {
                    continue;
                }
                if remaining == 0 || bytes == 0 {
                    documents.skipped += 1 + folders.len();
                    return Ok(documents);
                }
                remaining -= 1;
                if item.folder {
                    if path.components().count() < 32 {
                        documents.folders.insert(path.clone());
                        folders.push(path);
                    } else {
                        documents.skipped += 1;
                    }
                    continue;
                }
                if let Some(kind) = classify_asset(&path) {
                    if item.version.is_some() && known.get(&path) == Some(&item.version) {
                        documents.versions.insert(path, item.version);
                        continue;
                    }
                    let size = item.version.as_ref().map_or(0, |v| v.size);
                    documents.versions.insert(path.clone(), item.version);
                    documents.assets.insert(path, AssetEntry { kind, size });
                    continue;
                }
                if let Some(version) = &item.version
                    && version.size <= bytes as u64
                    && known.get(&path) == Some(&item.version)
                {
                    bytes -= version.size as usize;
                    documents.versions.insert(path, item.version);
                    continue;
                }
                match provider.read_listed(tree, &path) {
                    Ok(text) if text.len() <= bytes => {
                        bytes -= text.len();
                        // A file can change between listing and reading it.
                        let version = item.version.filter(|v| v.size == text.len() as u64);
                        documents.versions.insert(path.clone(), version);
                        if path
                            .file_name()
                            .is_some_and(|name| name == WIKI_CATEGORY_FILE)
                        {
                            match toml::from_str(&text) {
                                Ok(category) => {
                                    documents
                                        .categories
                                        .insert(folder.clone(), (category, text));
                                }
                                Err(_) => documents.skipped += 1,
                            }
                            continue;
                        }
                        if path
                            .file_name()
                            .is_some_and(|name| name == MOODBOARD_FILE)
                        {
                            match Moodboard::parse(&text) {
                                Ok(board) => {
                                    documents.moodboards.insert(path, (board, text));
                                }
                                Err(_) => documents.skipped += 1,
                            }
                            continue;
                        }
                        if path
                            .file_name()
                            .is_some_and(|name| name == KANBAN_FILE)
                        {
                            match KanbanBoard::parse(&text) {
                                Ok(board) => {
                                    documents.kanbans.insert(path, (board, text));
                                }
                                Err(_) => documents.skipped += 1,
                            }
                            continue;
                        }
                        let entry = Entry::read(&path, text);
                        documents.entries.insert(path, entry);
                    }
                    _ => documents.skipped += 1,
                }
            }
        }
        Ok(documents)
    }
}

pub(crate) fn save_category(
    provider: &dyn VaultProvider,
    root: &Path,
    tree: &str,
    folder: &Path,
    expected: Option<&str>,
    category: WikiCategory,
) -> Result<(WikiCategory, String)> {
    validate(folder)?;
    ensure!(wiki_root(folder).is_some(), "Choose a wiki category");
    let raw = toml::to_string(&category)?;
    let path = folder.join(WIKI_CATEGORY_FILE);
    provider.write(tree, &path, expected, &raw)?;
    Index::new(root, tree).record([(path.as_path(), Some(raw.as_str()))]);
    Ok((category, raw))
}

/// Move the complete provider object, including non-Markdown contents, only
/// after checking that no interrupted saves would become unreachable.
pub(crate) fn trash(
    provider: &dyn VaultProvider,
    files: &Path,
    folder: &LinkedFolder,
    path: &Path,
    expected: &[(PathBuf, String)],
) -> Result<()> {
    validate(path)?;
    let root = folder.root(files);
    let source = root.join(path);
    if source.try_exists()? {
        for item in walkdir::WalkDir::new(&source) {
            let item = item?;
            if !item.file_type().is_file() {
                continue;
            }
            let relative = item.path().strip_prefix(&root)?;
            let original = folder.cache(files).join("original").join(relative);
            ensure!(
                original.try_exists()? && fs::read(item.path())? == fs::read(original)?,
                "{} has unsaved local edits",
                relative.display()
            );
        }
    }
    for (file, before) in expected {
        ensure!(
            provider.read(&folder.tree, file)? == *before,
            "{} changed elsewhere. Refresh the vault before moving it to trash.",
            file.display()
        );
    }
    provider.trash(&folder.tree, path)?;
    Index::new(&root, &folder.tree).record([(path, None)]);
    Ok(())
}

fn replace(path: &Path, text: &str) -> Result<()> {
    let parent = path.parent().context("Missing working folder")?;
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(text.as_bytes())?;
    file.persist(path)?;
    Ok(())
}
