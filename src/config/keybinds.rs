use std::{borrow::Cow, collections::BTreeMap, fs, path::Path, sync::LazyLock};

use anyhow::{Context, Result, bail, ensure};
use gpui::Keystroke;
use toml::Table;

use super::{DEFAULT, write_toml};
use crate::actions::Action;

pub(super) fn initial_config() -> Cow<'static, str> {
    if cfg!(target_os = "macos") {
        DEFAULT
            .replace("\"Ctrl+", "\"Cmd+")
            .replace("\"Cmd+Space\"", "\"Ctrl+Space\"")
            .into()
    } else {
        DEFAULT.into()
    }
}

// One spelling for both recorded and hand-written keys, so that modifier order
// and aliases cannot silently give a shortcut two different owners.
pub(crate) fn shortcut(key: &Keystroke) -> Result<String> {
    let m = key.modifiers;
    let lower = key.key.to_lowercase();
    let function = lower
        .strip_prefix('f')
        .and_then(|n| n.parse::<u8>().ok())
        .filter(|n| (1..=24).contains(n));
    ensure!(
        m.control || m.alt || m.platform || function.is_some(),
        "Use Ctrl, Alt, Super, or a function key"
    );
    let mut keys = Vec::new();
    if m.control {
        keys.push("Ctrl");
    }
    if m.alt {
        keys.push("Alt");
    }
    if m.platform {
        keys.push(if cfg!(target_os = "macos") {
            "Cmd"
        } else {
            "Super"
        });
    }
    if m.shift {
        keys.push("Shift");
    }
    if m.function {
        keys.push("Fn");
    }
    let label = match lower.as_str() {
        " " | "space" => "Space".into(),
        "+" | "plus" => "Plus".into(),
        "return" => "Enter".into(),
        "esc" | "escape" => bail!("Escape is reserved for closing panels"),
        "enter" | "tab" | "backspace" | "delete" | "insert" | "home" | "end" | "left" | "right"
        | "up" | "down" => lower[..1].to_uppercase() + &lower[1..],
        "pageup" => "PageUp".into(),
        "pagedown" => "PageDown".into(),
        _ if function.is_some() => format!("F{}", function.unwrap()),
        _ if lower.chars().count() == 1 && !lower.contains(char::is_control) => {
            lower.to_ascii_uppercase()
        }
        _ => bail!("Unsupported key '{}'", key.key),
    };
    keys.push(&label);
    Ok(keys.join("+"))
}

fn normalize(source: &str) -> Result<String> {
    let mut stroke = Keystroke::default();
    let mut rest = source.trim();
    while let Some((modifier, tail)) = rest.split_once('+') {
        if rest == "+" {
            break;
        }
        let m = &mut stroke.modifiers;
        let flag = match modifier.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" => &mut m.control,
            "cmd" | "command" | "super" | "win" | "meta" => &mut m.platform,
            "alt" | "option" => &mut m.alt,
            "shift" => &mut m.shift,
            "fn" => &mut m.function,
            _ => bail!("Unknown modifier '{modifier}'"),
        };
        ensure!(!*flag, "Repeated modifier '{modifier}'");
        *flag = true;
        rest = tail.trim();
    }
    stroke.key = rest.into();
    shortcut(&stroke)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Keybinds(BTreeMap<String, Action>);

impl Default for Keybinds {
    fn default() -> Self {
        static DEFAULTS: LazyLock<Keybinds> = LazyLock::new(|| {
            let config: Table = toml::from_str(&initial_config()).expect("valid embedded config");
            Keybinds::parse(config.get("keybinds").expect("embedded shortcuts"))
                .expect("valid embedded shortcuts")
        });
        DEFAULTS.clone()
    }
}

impl Keybinds {
    pub(super) fn from_config(config: Option<&Table>) -> Result<Self> {
        match config.and_then(|table| table.get("keybinds")) {
            Some(value) => Self::parse(value),
            None => Ok(Self::default()),
        }
    }

    fn parse(value: &toml::Value) -> Result<Self> {
        let table = value
            .as_table()
            .context("Expected a [keybinds] table in config.toml")?;
        let mut keys = BTreeMap::new();
        for (key, value) in table {
            let stroke = normalize(key).with_context(|| format!("Invalid shortcut '{key}'"))?;
            let name = value
                .as_str()
                .with_context(|| format!("Expected an action name for {key}"))?;
            let action = Action::parse(name)
                .with_context(|| format!("Unknown action '{name}' for {key}"))?;
            ensure!(
                keys.insert(stroke.clone(), action).is_none(),
                "Duplicate shortcut {stroke}"
            );
        }
        Ok(Self(keys))
    }

    pub fn for_action<'a>(&'a self, action: &'a Action) -> impl Iterator<Item = &'a str> {
        self.0
            .iter()
            .filter_map(move |(key, value)| (action == value).then_some(key.as_str()))
    }

    pub fn hint(&self, action: &Action, label: &str) -> String {
        match self.for_action(action).next() {
            Some(key) => format!("{label} ({key})"),
            None => label.to_owned(),
        }
    }

    pub fn get(&self, key: &str) -> Option<&Action> {
        self.0.get(key)
    }

    pub fn edit(&self, old: Option<&str>, new: Option<(String, Action)>) -> Self {
        let mut updated = self.clone();
        if let Some(old) = old {
            updated.0.remove(old);
        }
        if let Some((stroke, action)) = new {
            updated.0.insert(stroke, action);
        }
        updated
    }

    pub fn save(&self, directory: &Path, updated: &Self) -> Result<()> {
        let path = directory.join("config.toml");
        let source = fs::read_to_string(&path)?;
        let current = Self::from_config(Some(&toml::from_str(&source)?))?;
        ensure!(self == &current, "Shortcuts changed on disk. Try again.");
        let mut document: toml_edit::DocumentMut = source.parse()?;
        let table = document
            .entry("keybinds")
            .or_insert(toml_edit::Item::Table(toml_edit::Table::new()))
            .as_table_like_mut()
            .context("Expected a [keybinds] table")?;
        let mut pending = updated.0.clone();
        let existing: Vec<_> = table.iter().map(|(key, _)| key.to_string()).collect();
        for spelling in existing {
            let key = normalize(&spelling)?;
            match pending.remove(&key) {
                None => {
                    table.remove(&spelling);
                }
                Some(action) if self.get(&key) != Some(&action) => {
                    table.insert(&spelling, toml_edit::value(action.name()));
                }
                _ => {}
            }
        }
        for (key, action) in pending {
            table.insert(&key, toml_edit::value(action.name()));
        }
        let source = document.to_string();
        ensure!(
            &Self::from_config(Some(&toml::from_str(&source)?))? == updated,
            "Could not save shortcuts"
        );
        write_toml(directory, &path, &source, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(source: &str) -> Result<Keybinds> {
        Keybinds::from_config(Some(&toml::from_str(source)?))
    }

    #[test]
    fn shortcut_names_round_trip_and_aliases_cannot_collide() {
        for action in Action::ALL {
            assert_eq!(Action::parse(&action.name()).as_ref(), Some(action));
        }
        let keys = parse(
            "[keybinds]\n\
             'CTRL+Space'='open palette'\n\
             'shift + control + p'='open palette'\n\
             'F8'='new template local.notes'\n\
             'F9'='plugin command community.story-studio:check-echoes'\n\
             'F10'='open plugin view community.story-studio:dashboard'\n\
             'F11'='plugins'\n",
        )
        .unwrap();
        assert_eq!(keys.get("Ctrl+Shift+P"), Some(&Action::Palette));
        assert_eq!(
            keys.get("F8"),
            Some(&Action::Template("local.notes".into()))
        );
        assert_eq!(
            keys.get("F9"),
            Some(&Action::PluginCommand(
                "community.story-studio:check-echoes".into()
            ))
        );
        assert_eq!(
            keys.get("F10"),
            Some(&Action::PluginView(
                "community.story-studio:dashboard".into()
            ))
        );
        assert_eq!(keys.get("F11"), Some(&Action::Plugins));
        assert_eq!(keys.for_action(&Action::Palette).count(), 2);
        assert!(keys.get("Ctrl+B").is_none());
        assert_eq!(normalize("Ctrl++").unwrap(), "Ctrl+Plus");
        for bad in [
            "'ctrl+b'='bold'\n'Ctrl+B'='italic'",
            "'F5'='bolded'",
            "'a'='bold'",
            "'Shift+Space'='italic'",
            "'Ctrl+Ctrl+K'='insert link'",
            "'Ctrl+escape'='bold'",
            "'Alt+xx'='bold'",
            "'Ctrl+B'=8",
        ] {
            assert!(parse(&format!("[keybinds]\n{bad}")).is_err(), "{bad}");
        }
    }

    #[test]
    fn settings_preserve_config_and_removals_survive_reload() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config.toml");
        let source = "# generated palette\ninclude = [\"theme.toml\"]\n[updates]\ninclude_prereleases = true\n";
        fs::write(&file, source).unwrap();
        let original = parse(source).unwrap();
        assert_eq!(original, Keybinds::default());
        let keys = original.edit(None, Some(("F7".into(), Action::Palette)));
        original.save(dir.path(), &keys).unwrap();
        let saved = fs::read_to_string(&file).unwrap();
        assert!(saved.starts_with(source));
        assert!(saved.contains("\"Ctrl+Space\" = \"open palette\""));
        assert_eq!(parse(&saved).unwrap(), keys);
        let reduced = keys.edit(Some("Ctrl+Space"), None);
        keys.save(dir.path(), &reduced).unwrap();
        assert_eq!(super::super::preferences(dir.path()).1.unwrap(), reduced);
        fs::write(&file, "[keybinds]\n'ctrl+p'='new text' # keep this\n").unwrap();
        assert!(reduced.save(dir.path(), &original).is_err());
        let current = super::super::preferences(dir.path()).1.unwrap();
        let extra = current.edit(None, Some(("F8".into(), Action::Palette)));
        current.save(dir.path(), &extra).unwrap();
        assert!(
            fs::read_to_string(&file)
                .unwrap()
                .contains("'ctrl+p'='new text' # keep this")
        );
        let empty = Keybinds(BTreeMap::new());
        extra.save(dir.path(), &empty).unwrap();
        assert_eq!(super::super::preferences(dir.path()).1.unwrap(), empty);
    }
}
