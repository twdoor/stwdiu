use std::{
    fs::{self, File, Permissions},
    io::Write,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    time::SystemTime,
};

use anyhow::{Context, Result, ensure};

use crate::{APP_ID, updates};

const ENTRY: &str = include_str!("../packaging/org.twdoor.twome.desktop");
const LEGACY_APP_ID: &str = "org.twome.Twome";
const ICON: &[u8] = include_bytes!("../stwdiu_colored.svg");

pub fn install() -> Result<PathBuf> {
    let data = dirs::data_dir().context("Could not locate the user data directory")?;
    let executable = updates::executable_path()?;
    register(&data, &executable, false)
}

pub fn refresh() -> Result<()> {
    if let Some(data) = dirs::data_dir() {
        register(&data, &updates::executable_path()?, true)?;
    }
    Ok(())
}

fn register(data: &Path, executable: &Path, refresh: bool) -> Result<PathBuf> {
    let applications = data.join("applications");
    let desktop_file = applications.join(format!("{APP_ID}.desktop"));
    let legacy_desktop = applications.join(format!("{LEGACY_APP_ID}.desktop"));
    if !refresh {
        fs::create_dir_all(&applications)?;
    } else if !desktop_file.is_file() && !legacy_desktop.is_file() {
        return Ok(desktop_file);
    }
    let directory = File::open(&applications)?;
    directory.lock()?;

    let command = exec(executable)?;
    let exec_line = format!("Exec={command}");
    let icon_line = format!("Icon={APP_ID}");
    let existing = match fs::read_to_string(&desktop_file) {
        Ok(entry) => entry,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error.into()),
    };
    let legacy_matches = fs::read_to_string(&legacy_desktop)
        .is_ok_and(|legacy| legacy.lines().any(|line| line == exec_line));
    let current_matches = existing.lines().any(|line| line == exec_line)
        && existing.lines().any(|line| line == icon_line);
    if refresh && !current_matches && !legacy_matches {
        return Ok(desktop_file);
    }

    let theme = data.join("icons/hicolor");
    let icon_file = theme.join(format!("scalable/apps/{APP_ID}.svg"));
    // Install the icon before publishing the entry that refers to it.
    if fs::read(&icon_file).as_deref().ok() != Some(ICON) {
        write_asset(&icon_file, ICON)?;
        // The themed icon cache observes the theme directory, not its individual files.
        File::open(&theme)?.set_modified(SystemTime::now())?;
    }
    if refresh && current_matches && !legacy_matches {
        // Keep custom launcher options and the installed path during an in-place update.
        let renamed = existing.replace("\nName=Twome\n", "\nName=Stwdiu\n");
        if renamed != existing {
            write_asset(&desktop_file, renamed.as_bytes())?;
        }
    } else {
        let entry = ENTRY.replace("Exec=stwdiu\n", &format!("{exec_line}\n"));
        if entry != existing {
            write_asset(&desktop_file, entry.as_bytes())?;
        }
        // Clean up the pre-0.7 desktop entry if it pointed to this launcher.
        if legacy_matches {
            let _ = fs::remove_file(&legacy_desktop);
            let _ = fs::remove_file(theme.join(format!("scalable/apps/{LEGACY_APP_ID}.svg")));
        }
    }
    Ok(desktop_file)
}

fn write_asset(path: &Path, data: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .context("Desktop asset has no parent directory")?;
    fs::create_dir_all(parent)?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(data)?;
    temporary
        .as_file()
        .set_permissions(Permissions::from_mode(0o644))?;
    temporary
        .persist(path)
        .with_context(|| format!("Install {}", path.display()))?;
    Ok(())
}

fn exec_argument(argument: &str) -> String {
    if !argument.is_empty()
        && argument
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"/._-".contains(&byte))
    {
        return argument.to_owned();
    }
    let argument = argument.replace('%', "%%");
    let mut result = String::from("\"");
    for character in argument.chars() {
        if matches!(character, '"' | '`' | '$' | '\\') {
            result.push('\\');
        }
        result.push(character);
    }
    result.push('"');
    // Exec quoting is interpreted after the desktop-entry string escaping.
    result.replace('\\', "\\\\")
}

fn exec(executable: &Path) -> Result<String> {
    let executable = executable.to_str().context("Launcher path must be UTF-8")?;
    ensure!(
        !executable.contains(['=', '\n', '\r', '\t']),
        "Launcher path contains characters unsupported by .desktop files"
    );
    let mut words = Vec::new();
    // GIO checks the first word before expanding literal percent signs.
    if executable.contains('%') {
        words.extend(["env".into(), "--".into()]);
    }
    words.push(exec_argument(executable));
    Ok(words.join(" "))
}

#[test]
fn startup_refreshes_the_icon_for_its_registered_launcher() -> Result<()> {
    let data = tempfile::tempdir()?;
    let path = Path::new("/opt/Stwdiu.AppImage");
    let portable = Path::new("/tmp/Stwdiu.AppImage");
    let entry = register(data.path(), path, true)?;
    assert!(!entry.exists());

    register(data.path(), path, false)?;
    let entry_before = fs::read(&entry)?;
    let theme = data.path().join("icons/hicolor");
    let icon = theme.join(format!("scalable/apps/{APP_ID}.svg"));
    fs::write(&icon, b"old artwork")?;
    File::open(&theme)?.set_modified(SystemTime::UNIX_EPOCH)?;
    register(data.path(), portable, true)?;
    assert_eq!(fs::read(&icon)?, b"old artwork");

    register(data.path(), path, true)?;
    assert_eq!(fs::read(&icon)?, ICON);
    assert_eq!(fs::read(&entry)?, entry_before);
    assert!(fs::metadata(theme)?.modified()? > SystemTime::UNIX_EPOCH);

    let custom = String::from_utf8(entry_before)?.replace("Name=Stwdiu", "Name=Twome")
        + "Keywords=Writing;\n";
    fs::write(&entry, &custom)?;
    register(data.path(), path, true)?;
    assert_eq!(
        fs::read_to_string(&entry)?,
        custom.replace("Name=Twome", "Name=Stwdiu")
    );

    // Startup refresh also migrates a pre-0.7 org.twome.Twome entry pointing to this launcher.
    let migrated = tempfile::tempdir()?;
    let legacy_entry = migrated
        .path()
        .join(format!("applications/{LEGACY_APP_ID}.desktop"));
    let legacy_icon = migrated
        .path()
        .join(format!("icons/hicolor/scalable/apps/{LEGACY_APP_ID}.svg"));
    write_asset(
        &legacy_entry,
        format!(
            "[Desktop Entry]\nExec={}\nIcon={LEGACY_APP_ID}\n",
            path.display()
        )
        .as_bytes(),
    )?;
    write_asset(&legacy_icon, b"old artwork")?;
    let new_entry = register(migrated.path(), path, true)?;
    assert!(new_entry.is_file());
    assert!(!legacy_entry.exists());
    assert!(!legacy_icon.exists());
    assert_eq!(
        fs::read(
            migrated
                .path()
                .join(format!("icons/hicolor/scalable/apps/{APP_ID}.svg"))
        )?,
        ICON
    );
    Ok(())
}
