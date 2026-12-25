//! A disposable, per-grant index. Only provider-confirmed content belongs
//! here. The work and original directories remain the authority for recovery.
use super::*;
use rusqlite::{Connection, OpenFlags, Transaction, params};

pub(crate) type Versions = BTreeMap<PathBuf, Option<FileVersion>>;

pub(crate) struct Index {
    path: PathBuf,
    tree: String,
}
pub(crate) struct Check {
    index: Index,
    versions: Versions,
    folders: BTreeSet<PathBuf>,
}

impl Check {
    pub fn run(
        self,
        provider: &dyn VaultProvider,
        cancel: &AtomicBool,
    ) -> Result<Option<Documents>> {
        self.index
            .refresh(provider, self.versions, self.folders, cancel)
    }
}

// Bump when parsed Entry data or its meaning changes.
const FORMAT: i64 = 2;

impl Index {
    pub fn new(root: &Path, tree: &str) -> Self {
        Self {
            path: root.with_file_name("index.sqlite"),
            tree: tree.to_owned(),
        }
    }

    fn connect(&self) -> Result<Connection> {
        let db = Connection::open_with_flags(&self.path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        let valid: bool = db.query_row(
            "SELECT tree = ? AND format = ? FROM vault",
            params![self.tree, FORMAT],
            |row| row.get(0),
        )?;
        ensure!(valid, "Index belongs to another folder or format");
        Ok(db)
    }

    pub fn cached(self) -> Result<(Documents, Check)> {
        let db = self.connect()?;
        let mut query = db.prepare("SELECT path, version, data FROM files")?;
        let mut rows = query.query([])?;
        let mut docs = Documents {
            scanned: true,
            ..Default::default()
        };
        while let Some(row) = rows.next()? {
            let path = PathBuf::from(row.get::<_, String>(0)?);
            let Some(data) = row.get_ref(2)?.as_blob_or_null()? else {
                if !path.as_os_str().is_empty() {
                    validate(&path)?;
                }
                docs.folders.insert(path);
                continue;
            };
            let version = row
                .get_ref(1)?
                .as_blob_or_null()?
                .map(serde_json::from_slice)
                .transpose()?;
            if path
                .file_name()
                .is_some_and(|name| name == WIKI_CATEGORY_FILE)
            {
                let folder = path.parent().context("Missing wiki category")?;
                validate(folder)?;
                ensure!(wiki_root(folder).is_some(), "Invalid wiki category");
                docs.categories
                    .insert(folder.to_owned(), serde_json::from_slice(data)?);
            } else if path
                .file_name()
                .is_some_and(|name| name == MOODBOARD_FILE)
            {
                validate(&path)?;
                docs.moodboards
                    .insert(path.clone(), serde_json::from_slice(data)?);
            } else if path
                .file_name()
                .is_some_and(|name| name == KANBAN_FILE)
            {
                validate(&path)?;
                docs.kanbans
                    .insert(path.clone(), serde_json::from_slice(data)?);
            } else if classify_asset(&path).is_some() {
                validate(&path)?;
                docs.assets
                    .insert(path.clone(), serde_json::from_slice(data)?);
            } else {
                validate(&path)?;
                ensure!(is_markdown(&path), "Invalid document");
                docs.entries
                    .insert(path.clone(), serde_json::from_slice(data)?);
            }
            docs.versions.insert(path, version);
        }
        ensure!(docs.folders.contains(Path::new("")), "Incomplete index");
        let check = Check {
            index: self,
            versions: std::mem::take(&mut docs.versions),
            folders: docs.folders.clone(),
        };
        Ok((docs, check))
    }

    // Publish a complete scan atomically. A stopped scan, provider failure or
    // lack of private storage must never destroy the last usable snapshot.
    pub fn rebuild(&self, docs: &Documents, cancel: &AtomicBool) -> Result<()> {
        if docs.skipped != 0 || !docs.scanned || cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        let temp = tempfile::NamedTempFile::new_in(self.path.parent().unwrap())?;
        let mut db = Connection::open(temp.path())?;
        let tx = db.transaction()?;
        tx.execute_batch(
            "CREATE TABLE vault(tree TEXT, format INTEGER);
             CREATE TABLE files(path TEXT PRIMARY KEY, version BLOB, data BLOB);",
        )?;
        tx.execute("INSERT INTO vault VALUES (?,?)", params![self.tree, FORMAT])?;
        Self::store(&tx, docs)?;
        tx.commit()?;
        drop(db);
        if !cancel.load(Ordering::Relaxed) {
            temp.persist(&self.path)?;
        }
        Ok(())
    }

    fn store(tx: &Transaction<'_>, docs: &Documents) -> Result<()> {
        let mut put = tx.prepare_cached("INSERT OR REPLACE INTO files VALUES (?,?,?)")?;
        let mut save = |path: &Path, data: Vec<u8>| -> Result<()> {
            let stamp = docs
                .versions
                .get(path)
                .and_then(Option::as_ref)
                .map(serde_json::to_vec)
                .transpose()?;
            put.execute(params![portable_path(path).as_ref(), stamp, data])?;
            Ok(())
        };
        for (path, entry) in &docs.entries {
            save(path, serde_json::to_vec(entry)?)?;
        }
        for (folder, category) in &docs.categories {
            save(
                &folder.join(WIKI_CATEGORY_FILE),
                serde_json::to_vec(category)?,
            )?;
        }
        for (path, board) in &docs.moodboards {
            save(path, serde_json::to_vec(board)?)?;
        }
        for (path, board) in &docs.kanbans {
            save(path, serde_json::to_vec(board)?)?;
        }
        for (path, asset) in &docs.assets {
            save(path, serde_json::to_vec(asset)?)?;
        }
        let mut folder = tx.prepare_cached("INSERT OR IGNORE INTO files(path) VALUES (?)")?;
        for path in &docs.folders {
            folder.execute([portable_path(path).as_ref()])?;
        }
        Ok(())
    }

    fn refresh(
        &self,
        provider: &dyn VaultProvider,
        versions: Versions,
        folders: BTreeSet<PathBuf>,
        cancel: &AtomicBool,
    ) -> Result<Option<Documents>> {
        let delta = Documents::scan_changes(provider, &self.tree, None, cancel, &versions)?;
        ensure!(
            delta.skipped == 0,
            "Some items could not be checked. Refresh the vault to retry."
        );
        if delta.entries.is_empty()
            && delta.categories.is_empty()
            && delta.moodboards.is_empty()
            && delta.kanbans.is_empty()
            && delta.assets.is_empty()
            && delta.versions.len() == versions.len()
            && delta.folders == folders
        {
            return Ok(None);
        }
        let mut db = self.connect()?;
        let tx = db.transaction()?;
        {
            let mut remove = tx.prepare("DELETE FROM files WHERE path = ?")?;
            for path in versions
                .keys()
                .filter(|p| !delta.versions.contains_key(*p))
                .chain(folders.difference(&delta.folders))
            {
                remove.execute([portable_path(path).as_ref()])?;
            }
        }
        Self::store(&tx, &delta)?;
        ensure!(
            !cancel.load(Ordering::Relaxed),
            "Stopped refreshing the vault"
        );
        tx.commit()?;
        Ok(Some(delta))
    }

    // Local writes touch only their own rows. Leave the version unknown until
    // the provider supplies a fresh listing. A cache error is not a failed save.
    pub fn record<'a>(&self, writes: impl IntoIterator<Item = (&'a Path, Option<&'a str>)>) {
        self.update(|tx, docs| {
            for (path, text) in writes {
                if let Some(text) = text {
                    if path
                        .file_name()
                        .is_some_and(|name| name == WIKI_CATEGORY_FILE)
                    {
                        docs.categories.insert(
                            path.parent().unwrap().into(),
                            (toml::from_str(text)?, text.into()),
                        );
                    } else if path
                        .file_name()
                        .is_some_and(|name| name == MOODBOARD_FILE)
                    {
                        docs.moodboards
                            .insert(path.into(), (Moodboard::parse(text)?, text.into()));
                    } else if path
                        .file_name()
                        .is_some_and(|name| name == KANBAN_FILE)
                    {
                        docs.kanbans
                            .insert(path.into(), (KanbanBoard::parse(text)?, text.into()));
                    } else {
                        docs.entries
                            .insert(path.into(), Entry::read(path, text.into()));
                    }
                    docs.folders
                        .extend(path.ancestors().skip(1).map(Path::to_owned));
                } else {
                    tx.execute(
                        "DELETE FROM files WHERE path = ?1 OR substr(path,1,length(?1)+1) = ?1 || '/'",
                        [portable_path(path).as_ref()],
                    )?;
                }
            }
            Ok(())
        });
    }

    pub fn record_folder(&self, path: &Path) {
        self.update(|_, docs| {
            docs.folders.extend(path.ancestors().map(Path::to_owned));
            Ok(())
        });
    }

    fn update(&self, edit: impl FnOnce(&Transaction<'_>, &mut Documents) -> Result<()>) {
        if !self.path.exists() {
            return;
        }
        let update = || -> Result<()> {
            let mut db = self.connect()?;
            let tx = db.transaction()?;
            let mut docs = Documents::default();
            edit(&tx, &mut docs)?;
            Self::store(&tx, &docs)?;
            tx.commit()?;
            Ok(())
        };
        if update().is_err() {
            let _ = fs::remove_file(&self.path);
        }
    }
}
