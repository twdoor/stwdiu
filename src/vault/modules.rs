use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use super::Vault;

pub const VAULT_MODULES_FILE: &str = ".twome/modules.toml";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum VaultModule {
    Moodboards,
    Kanban,
}

impl VaultModule {
    pub const ALL: [Self; 2] = [Self::Moodboards, Self::Kanban];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Moodboards => "moodboards",
            Self::Kanban => "kanban",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Moodboards => "Moodboards",
            Self::Kanban => "Kanban boards",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Moodboards => "Spatial reference boards with columns, connectors, and sketches",
            Self::Kanban => "Task boards backed by one Markdown file per card",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum VaultPreset {
    #[default]
    Writing,
    GameDev,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VaultModules {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moodboards: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kanban: Option<bool>,
}

impl VaultModules {
    pub const fn game_dev() -> Self {
        Self {
            moodboards: Some(true),
            kanban: Some(true),
        }
    }

    pub const fn is_empty(&self) -> bool {
        self.moodboards.is_none() && self.kanban.is_none()
    }

    pub fn set(&mut self, module: VaultModule, enabled: bool) {
        match module {
            VaultModule::Moodboards => self.moodboards = Some(enabled),
            VaultModule::Kanban => self.kanban = Some(enabled),
        }
    }

    pub fn is_enabled(&self, module: VaultModule, vault: &Vault) -> bool {
        match module {
            VaultModule::Moodboards => self.moodboards.unwrap_or(!vault.moodboards.is_empty()),
            VaultModule::Kanban => self.kanban.unwrap_or(!vault.kanbans.is_empty()),
        }
    }
}

pub fn vault_modules_config_path(vault_root: &Path) -> PathBuf {
    vault_root.join(VAULT_MODULES_FILE)
}

pub fn load_vault_modules(vault_root: &Path) -> VaultModules {
    let Ok(content) = fs::read_to_string(vault_modules_config_path(vault_root)) else {
        return VaultModules::default();
    };
    toml::from_str(&content).unwrap_or_default()
}

pub fn save_vault_modules(vault_root: &Path, config: &VaultModules) -> Result<()> {
    let path = vault_modules_config_path(vault_root);
    if config.is_empty() {
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| format!("Create {}", parent.display()))?;
    }
    let body = toml::to_string_pretty(config).context("Serialize modules.toml")?;
    fs::write(&path, body).with_context(|| format!("Write {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_auto_enables_only_when_boards_exist_and_overrides_win() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();
        let defaults = VaultModules::default();
        assert!(!defaults.is_enabled(VaultModule::Moodboards, &vault));
        assert!(!defaults.is_enabled(VaultModule::Kanban, &vault));

        vault.moodboards.insert(
            PathBuf::from("Boards/Art/board.toml"),
            (
                crate::moodboard::Moodboard::new("Art"),
                String::new(),
            ),
        );
        assert!(defaults.is_enabled(VaultModule::Moodboards, &vault));
        assert!(!defaults.is_enabled(VaultModule::Kanban, &vault));

        let mut explicit = VaultModules::default();
        explicit.set(VaultModule::Moodboards, false);
        explicit.set(VaultModule::Kanban, true);
        assert!(!explicit.is_enabled(VaultModule::Moodboards, &vault));
        assert!(explicit.is_enabled(VaultModule::Kanban, &vault));
    }

    #[test]
    fn load_save_and_remove_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = vault_modules_config_path(dir.path());
        assert_eq!(load_vault_modules(dir.path()), VaultModules::default());

        let cfg = VaultModules::game_dev();
        save_vault_modules(dir.path(), &cfg).unwrap();
        assert!(path.is_file());
        assert_eq!(load_vault_modules(dir.path()), cfg);
        assert!(!dir.path().join(".twome/plugins.toml").exists());

        save_vault_modules(dir.path(), &VaultModules::default()).unwrap();
        assert!(!path.exists());
    }
}
