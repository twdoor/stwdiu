use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use chrono::Utc;
use serde::Serializer;

use super::{CursorPosition, DeviceSession, VaultActivity, VaultHistory, read_toml, write_toml};
use crate::vault::portable_path;

const SESSION_DIRECTORY: &str = ".twome";

pub(super) fn write_recent<S: Serializer>(paths: &[PathBuf], out: S) -> Result<S::Ok, S::Error> {
    out.collect_seq(paths.iter().map(|path| portable_path(path)))
}

pub(super) fn write_cursors<S: Serializer>(
    cursors: &BTreeMap<PathBuf, CursorPosition>,
    out: S,
) -> Result<S::Ok, S::Error> {
    out.collect_map(
        cursors
            .iter()
            .map(|(path, position)| (portable_path(path), position)),
    )
}

pub(super) fn write_editor<S: Serializer>(path: &Path, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_str(&portable_path(path))
}

#[derive(Clone)]
pub struct PortableSession {
    device: String,
    saved: Option<DeviceSession>,
    peers: BTreeMap<String, DeviceSession>,
}

pub fn device_id(directory: &Path) -> Result<String> {
    let path = directory.join("device-id");
    if !path.try_exists()? {
        let temporary = tempfile::Builder::new()
            .prefix("")
            .rand_bytes(24)
            .tempfile_in(directory)?;
        let name = temporary.path().file_name().unwrap().to_string_lossy();
        write_toml(directory, &path, &name, false)?;
    }
    let raw = fs::read_to_string(path)?;
    let id = raw.trim();
    ensure!(valid_id(id), "Invalid Stwdiu device ID");
    Ok(id.to_owned())
}

pub(crate) fn valid_id(id: &str) -> bool {
    id.len() == 24 && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn check_directory(directory: &Path, create: bool) -> Result<bool> {
    match fs::symlink_metadata(directory) {
        Ok(info) => {
            ensure!(
                info.is_dir() && !info.is_symlink(),
                "Invalid vault session directory {}",
                directory.display()
            );
            Ok(true)
        }
        Err(error) if error.kind() == ErrorKind::NotFound && create => {
            match fs::create_dir(directory) {
                Ok(()) => Ok(true),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                    check_directory(directory, false)
                }
                Err(error) => Err(error.into()),
            }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn read_record(path: &Path) -> Result<Option<DeviceSession>> {
    match fs::symlink_metadata(path) {
        Ok(info) => ensure!(
            info.is_file() && !info.is_symlink(),
            "Invalid vault session file {}",
            path.display()
        ),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    read_toml(path, true)?
        .map(toml::Table::try_into)
        .transpose()
        .map_err(Into::into)
}

fn read_peers(directory: &Path, device: &str) -> Result<BTreeMap<String, DeviceSession>> {
    let mut peers = BTreeMap::new();
    if check_directory(directory, false)? {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let name = entry.file_name();
            if let Some(id) = name.to_str().and_then(|name| name.strip_suffix(".toml"))
                && id != device
                && valid_id(id)
                && let Some(record) = read_record(&entry.path())?
            {
                peers.insert(id.to_owned(), record);
            }
        }
    }
    Ok(peers)
}

impl VaultHistory {
    pub fn is_portable(&self) -> bool {
        self.portable.is_some()
    }

    pub fn load_portable(&mut self, device: &str) -> Result<()> {
        if self.portable.is_some() {
            return self.refresh_portable();
        }
        let directory = self.path.join(SESSION_DIRECTORY);
        check_directory(&directory, false)?;
        let path = directory.join(format!("{device}.toml"));
        let saved = read_record(&path)?;
        if let Some(saved) = &saved {
            self.local = saved.clone();
        } else if self.local != DeviceSession::default() {
            check_directory(&directory, true)?;
            write_toml(&directory, &path, &toml::to_string(&self.local)?, false)?;
            ensure!(
                read_record(&path)?.as_ref() == Some(&self.local),
                "Vault session changed during migration"
            );
        }
        let saved = if saved.is_none() && self.local != DeviceSession::default() {
            Some(self.local.clone())
        } else {
            saved
        };
        self.portable = Some(PortableSession {
            device: device.to_owned(),
            saved,
            peers: BTreeMap::new(),
        });
        self.refresh_portable()
    }

    pub fn refresh_portable(&mut self) -> Result<()> {
        if let Some(portable) = &mut self.portable {
            portable.peers = read_peers(&self.path.join(SESSION_DIRECTORY), &portable.device)?;
        }
        Ok(())
    }

    pub fn save_portable(&mut self) -> Result<()> {
        let Some(portable) = &mut self.portable else {
            return Ok(());
        };
        if portable.saved.as_ref() == Some(&self.local)
            || (portable.saved.is_none() && self.local == DeviceSession::default())
        {
            return Ok(());
        }
        let directory = self.path.join(SESSION_DIRECTORY);
        ensure!(
            check_directory(&directory, true)?,
            "Vault session directory disappeared"
        );
        let path = directory.join(format!("{}.toml", portable.device));
        ensure!(
            read_record(&path)? == portable.saved,
            "Vault session changed in another Stwdiu instance"
        );
        write_toml(
            &directory,
            &path,
            &toml::to_string(&self.local)?,
            portable.saved.is_some(),
        )
        .with_context(|| format!("Save vault session in {}", self.path.display()))?;
        ensure!(
            read_record(&path)?.as_ref() == Some(&self.local),
            "Vault session changed while saving"
        );
        portable.saved = Some(self.local.clone());
        Ok(())
    }

    fn records(&self) -> impl Iterator<Item = (&str, &DeviceSession)> {
        std::iter::once((
            self.portable
                .as_ref()
                .map_or("", |state| state.device.as_str()),
            &self.local,
        ))
        .chain(
            self.portable
                .iter()
                .flat_map(|state| state.peers.iter().map(|(id, record)| (id.as_str(), record))),
        )
    }

    pub fn recent_documents(&self) -> Vec<PathBuf> {
        let mut records: Vec<_> = self.records().collect();
        records.sort_by_key(|(id, record)| std::cmp::Reverse((record.navigation_at, *id)));
        let mut seen = HashSet::new();
        records
            .into_iter()
            .flat_map(|(_, record)| &record.recent)
            .filter(|path| seen.insert(*path))
            .take(20)
            .cloned()
            .collect()
    }

    pub fn cursor(&self, path: &Path) -> Option<&CursorPosition> {
        self.records()
            .filter_map(|(id, record)| {
                record
                    .cursors
                    .get(path)
                    .map(|cursor| ((cursor.updated_at, id), cursor))
            })
            .max_by_key(|(order, _)| *order)
            .map(|(_, cursor)| cursor)
    }

    pub fn record_cursor(&mut self, document: &Path, editor: &Path, offset: usize) -> bool {
        let saved = self.cursor(document);
        if saved.is_some_and(|position| position.editor == editor && position.offset == offset) {
            return false;
        }
        let updated_at = next_stamp(saved.map_or(0, |position| position.updated_at));
        self.local.cursors.insert(
            document.to_owned(),
            CursorPosition {
                editor: editor.to_owned(),
                offset,
                updated_at,
            },
        );
        true
    }

    pub fn touch_navigation(&mut self) {
        let latest = self
            .records()
            .map(|(_, record)| record.navigation_at)
            .max()
            .unwrap_or(0);
        self.local.navigation_at = next_stamp(latest);
    }

    pub fn activity_summary(&self) -> VaultActivity {
        let mut total = VaultActivity::default();
        for activity in self
            .records()
            .filter_map(|(_, record)| record.activity.as_ref())
        {
            total.focused_millis = total.focused_millis.saturating_add(activity.focused_millis);
            for (day, words) in &activity.days {
                total.record(*day, *words);
            }
        }
        total.daily_goal = self.daily_goal();
        total
    }

    pub fn focused_millis(&self) -> u64 {
        self.records()
            .filter_map(|(_, record)| record.activity.as_ref())
            .fold(0, |total, activity| {
                u64::saturating_add(total, activity.focused_millis)
            })
    }

    pub fn daily_goal(&self) -> Option<u32> {
        self.records()
            .filter_map(|(id, record)| {
                let goal = record
                    .activity
                    .as_ref()
                    .and_then(|activity| activity.daily_goal);
                (record.goal_at != 0 || goal.is_some()).then_some(((record.goal_at, id), goal))
            })
            .max_by_key(|(order, _)| *order)
            .and_then(|(_, goal)| goal)
    }

    pub fn set_daily_goal(&mut self, goal: Option<u32>) {
        let latest = self
            .records()
            .map(|(_, record)| record.goal_at)
            .max()
            .unwrap_or(0);
        self.local.goal_at = next_stamp(latest);
        self.local
            .activity
            .get_or_insert_with(Default::default)
            .daily_goal = goal;
    }

    fn cover(&self) -> Option<&DeviceSession> {
        self.records()
            .filter(|(_, record)| record.cover_at != 0 || record.cover_color.is_some())
            .max_by_key(|(id, record)| (record.cover_at, *id))
            .map(|(_, record)| record)
    }

    pub fn cover_color(&self) -> Option<u32> {
        self.cover()?.cover_color
    }

    pub fn cover_image(&self) -> Option<PathBuf> {
        let name = self.cover()?.cover_image.as_deref()?;
        // A synced session may only name a cover inside this vault's .twome folder.
        (name.starts_with("cover-") && Path::new(name).file_name()? == name)
            .then(|| self.path.join(SESSION_DIRECTORY).join(name))
    }

    pub fn import_cover(&mut self, extension: &str, bytes: &[u8]) -> Result<PathBuf> {
        let directory = self.path.join(SESSION_DIRECTORY);
        check_directory(&directory, true)?;
        let mut file = tempfile::Builder::new()
            .prefix("cover-")
            .suffix(&format!(".{extension}"))
            .tempfile_in(directory)?;
        file.write_all(bytes)?;
        let (_, path) = file.keep()?;
        self.set_cover_color(self.cover_color());
        self.local.cover_image = Some(path.file_name().unwrap().to_string_lossy().into_owned());
        Ok(path)
    }

    pub fn set_cover_color(&mut self, color: Option<u32>) {
        let latest = self
            .records()
            .map(|(_, record)| record.cover_at)
            .max()
            .unwrap_or(0);
        self.local.cover_at = next_stamp(latest);
        self.local.cover_color = color;
        self.local.cover_image = None;
    }
}

fn next_stamp(latest: i64) -> i64 {
    Utc::now().timestamp_micros().max(latest.saturating_add(1))
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::config::Session;

    #[test]
    fn synced_session_uses_the_same_paths_on_windows_and_linux() {
        let book = Path::new("Manuscripts").join("Novel.md");
        let chapter = Path::new("Texts").join("Act I").join("Dawn.md");
        let mut library = Session::default();
        library.visit(PathBuf::from("Vault"), Some(book.clone()));
        let history = &mut library.vaults[0];
        history.record_cursor(&book, &chapter, 8);
        let data = toml::to_string(&history.local).unwrap();
        assert_eq!(data.matches("Manuscripts/Novel.md").count(), 2);
        assert!(data.contains("Texts/Act I/Dawn.md"));
        assert_eq!(
            toml::from_str::<DeviceSession>(&data).unwrap(),
            history.local
        );
    }

    #[test]
    fn legacy_state_moves_into_the_vault_and_device_activity_merges() {
        let config_a = tempfile::tempdir().unwrap();
        let config_b = tempfile::tempdir().unwrap();
        let original = tempfile::tempdir().unwrap();
        let synced = tempfile::tempdir().unwrap();
        let device_a = device_id(config_a.path()).unwrap();
        let device_b = device_id(config_b.path()).unwrap();
        assert_ne!(device_a, device_b);

        let day = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        let first = PathBuf::from("Texts/First.md");
        let second = PathBuf::from("Texts/Second.md");
        let mut library = Session::default();
        library.visit(original.path().to_owned(), Some(first.clone()));
        let history = &mut library.vaults[0];
        history.local.cover_color = Some(0x668ac3);
        history.local.cursors.insert(
            first.clone(),
            CursorPosition {
                editor: first.clone(),
                offset: 12,
                updated_at: 0,
            },
        );
        history.local.activity = Some(VaultActivity {
            daily_goal: Some(50),
            focused_millis: 1_000,
            ..Default::default()
        });
        history.local.activity.as_mut().unwrap().record(day, 20);
        library.save(config_a.path()).unwrap();

        let mut library = Session::load(config_a.path()).unwrap();
        library.vaults[0].load_portable(&device_a).unwrap();
        library.save(config_a.path()).unwrap();
        let stored = Session::load(config_a.path()).unwrap();
        assert_eq!(stored.vaults[0].local, DeviceSession::default());

        let sync = |source: &Path, target: &Path, id: &str| {
            let from = source.join(SESSION_DIRECTORY);
            let to = target.join(SESSION_DIRECTORY);
            fs::create_dir_all(&to).unwrap();
            let file = format!("{id}.toml");
            fs::copy(from.join(&file), to.join(file)).unwrap();
        };
        sync(original.path(), synced.path(), &device_a);

        let mut other = Session::default();
        other.visit(synced.path().to_owned(), None);
        let remote = &mut other.vaults[0];
        remote.load_portable(&device_b).unwrap();
        assert_eq!(remote.daily_goal(), Some(50));
        assert_eq!(remote.cover_color(), Some(0x668ac3));
        assert_eq!(remote.recent_documents(), std::slice::from_ref(&first));
        assert_eq!(remote.cursor(&first).unwrap().offset, 12);
        assert_eq!(remote.activity_summary().words_on(day), 20);
        remote.set_daily_goal(None);
        remote.set_cover_color(None);
        assert!(remote.record_cursor(&first, &first, 30));
        let activity = remote.local.activity.as_mut().unwrap();
        activity.focused_millis = 4_000;
        activity.record(day.succ_opt().unwrap(), 10);
        remote.save_portable().unwrap();
        other.visit(synced.path().to_owned(), Some(second.clone()));
        other.vaults[0].save_portable().unwrap();
        sync(synced.path(), original.path(), &device_b);

        let local = &mut library.vaults[0];
        local.refresh_portable().unwrap();
        assert_eq!(local.daily_goal(), None);
        assert_eq!(local.cover_color(), None);
        assert_eq!(local.recent_documents(), [second, first]);
        local.touch_navigation();
        assert_eq!(
            local.cursor(Path::new("Texts/First.md")).unwrap().offset,
            30
        );
        let total = local.activity_summary();
        assert_eq!(total.words_on(day), 20);
        assert_eq!(total.words_on(day.succ_opt().unwrap()), 10);
        assert_eq!(total.focused_millis, 5_000);
        assert_eq!(total.streak(day.succ_opt().unwrap()), 2);
    }
}
