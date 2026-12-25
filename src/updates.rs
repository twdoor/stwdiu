use std::cmp::Ordering;
#[cfg(target_os = "linux")]
use std::{
    env,
    fs::{self, File, Permissions},
    io::Read,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use anyhow::{Context, Result, ensure};
use semver::Version;
use serde::Deserialize;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const API: &str = "https://api.github.com/repos/twdoor/stwdiu/releases";
const RELEASE_PAGE: &str = "https://github.com/twdoor/stwdiu/releases/tag";
const DOWNLOAD: &str = "https://github.com/twdoor/stwdiu/releases/download";
const CHECKSUMS: &str = "SHA256SUMS";
pub const ANDROID_ASSET: &str = "Stwdiu-Android-arm64-v8a.apk";
#[cfg(target_os = "linux")]
const ASSET: &str = if cfg!(target_arch = "aarch64") {
    "Stwdiu-aarch64.AppImage"
} else if cfg!(target_arch = "x86_64") {
    "Stwdiu-x86_64.AppImage"
} else {
    ""
};
const PAGE_SIZE: usize = 100;

#[derive(Clone)]
pub struct Update {
    pub version: Version,
    pub url: String,
    pub can_verify: bool,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
}

pub fn check_with(
    include_prereleases: bool,
    asset: &str,
    mut fetch_json: impl FnMut(&str) -> Result<Vec<u8>>,
) -> Result<Option<Update>> {
    if asset.is_empty() {
        return Ok(None);
    }
    let installed = Version::parse(VERSION)?;
    let mut latest = None;
    for page in 1.. {
        let url = format!("{API}?per_page={PAGE_SIZE}&page={page}");
        let body = fetch_json(&url)?;
        let releases: Vec<Release> =
            serde_json::from_slice(&body).context("Invalid GitHub release data")?;
        let done = releases.len() < PAGE_SIZE;
        for release in releases {
            if let Some(update) = release.update_for_asset(&installed, include_prereleases, asset)
                && latest.as_ref().is_none_or(|previous: &Update| {
                    update.version.cmp_precedence(&previous.version).is_gt()
                })
            {
                latest = Some(update);
            }
        }
        if done {
            break;
        }
    }
    Ok(latest)
}

pub fn install_android(
    provider: &dyn crate::mobile_storage::VaultProvider,
    directory: &std::path::Path,
    update: &Update,
    mode: crate::config::AndroidInstaller,
) -> Result<crate::mobile_storage::ApkInstallStatus> {
    use crate::mobile_storage::ApkInstallStatus;
    ensure!(update.can_verify, "This release has no checksum");
    if mode == crate::config::AndroidInstaller::Session && !provider.request_install_permission()? {
        return Ok(ApkInstallStatus::PermissionRequested);
    }
    let (manifest, url) = android_download_urls(update);
    let bytes = provider.http_get(&manifest, 128 * 1024)?;
    let expected = expected_checksum_for(std::str::from_utf8(&bytes)?, ANDROID_ASSET)?;
    let staging = tempfile::tempdir_in(directory)?;
    let apk = staging.path().join(ANDROID_ASSET);
    let actual = provider.download_file(&url, &apk, 512 * 1024 * 1024)?;
    verify_sha256_hex(expected, &actual, ANDROID_ASSET)?;
    provider.install_apk(&apk, &update.version.to_string(), mode)?;
    Ok(ApkInstallStatus::Prompted)
}

fn android_download_urls(update: &Update) -> (String, String) {
    let base = format!("{DOWNLOAD}/v{}", update.version);
    (
        format!("{base}/{CHECKSUMS}"),
        format!("{base}/{ANDROID_ASSET}"),
    )
}

pub fn expected_checksum_for<'a>(checksums: &'a str, asset: &str) -> Result<&'a str> {
    checksums
        .lines()
        .find_map(|line| {
            let (hash, name) = line.split_once(char::is_whitespace)?;
            (name.trim_start().trim_start_matches('*') == asset
                && hash.len() == 64
                && hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .then_some(hash)
        })
        .with_context(|| format!("The release has no valid checksum for {asset}"))
}

pub fn verify_sha256_hex(expected: &str, actual: &str, asset: &str) -> Result<()> {
    ensure!(
        actual.len() == 64 && actual.eq_ignore_ascii_case(expected),
        "The downloaded {asset} checksum did not match"
    );
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn check(include_prereleases: bool) -> Result<Option<Update>> {
    check_with(include_prereleases, ASSET, |url| {
        let output = Command::new("curl")
            .args([
                "--disable",
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--max-time",
                "8",
                "--max-filesize",
                "8388608",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--header",
                "Accept: application/vnd.github+json",
                "--user-agent",
                "Stwdiu",
                url,
            ])
            .stdin(Stdio::null())
            .output()
            .context("Could not run curl")?;
        ensure!(output.status.success(), "Could not reach GitHub Releases");
        Ok(output.stdout)
    })
}

#[cfg(target_os = "linux")]
pub fn executable_path() -> Result<PathBuf> {
    let executable = env::current_exe()?;
    if let (Some(app_dir), Some(app_image)) = (env::var_os("APPDIR"), env::var_os("APPIMAGE"))
        && Path::new(&app_image).is_absolute()
        && let Ok(app_dir) = fs::canonicalize(app_dir)
        && executable.starts_with(app_dir)
    {
        return Ok(app_image.into());
    }
    Ok(executable)
}

#[cfg(target_os = "linux")]
pub fn is_appimage(path: &Path) -> bool {
    let mut header = [0; 11];
    path.is_file()
        && File::open(path)
            .and_then(|mut file| file.read_exact(&mut header))
            .is_ok()
        && header.starts_with(b"\x7fELF")
        && &header[8..] == b"AI\x02"
}

#[cfg(target_os = "linux")]
pub fn install(update: &Update, appimage: &Path) -> Result<()> {
    ensure!(update.can_verify, "This release has no checksum");
    let target = appimage
        .canonicalize()
        .context("Could not locate the running AppImage")?;
    ensure!(
        is_appimage(&target),
        "In-app updates require the Stwdiu AppImage"
    );
    let parent = target
        .parent()
        .context("The AppImage has no parent directory")?;
    let staging = tempfile::tempdir_in(parent)
        .with_context(|| format!("Could not write to {}", parent.display()))?;
    let checksums = staging.path().join(CHECKSUMS);
    let candidate = staging.path().join(ASSET);
    let base = format!("{DOWNLOAD}/v{}", update.version);

    download(&base, CHECKSUMS, &checksums, "16384")?;
    download(&base, ASSET, &candidate, "536870912")?;
    verify_checksum(&candidate, &fs::read_to_string(checksums)?)?;
    ensure!(is_appimage(&candidate), "The download is not an AppImage");
    fs::set_permissions(&candidate, Permissions::from_mode(0o755))?;
    ensure!(
        appimage_version(&candidate)? == update.version,
        "The downloaded AppImage version does not match the selected release"
    );
    File::open(&candidate)?.sync_all()?;

    // Use the same directory lock as install.sh before replacing the launcher in place.
    let directory = File::open(parent)?;
    directory.lock()?;
    ensure!(
        appimage.canonicalize()? == target && is_appimage(&target),
        "The Stwdiu AppImage moved or changed during the update"
    );
    match appimage_version(&target)?.cmp_precedence(&update.version) {
        Ordering::Greater => {
            anyhow::bail!("A newer Stwdiu version is already installed. Restart Stwdiu.")
        }
        Ordering::Equal => return Ok(()),
        Ordering::Less => {}
    }
    fs::rename(candidate, &target).context("Could not replace the Stwdiu AppImage")?;
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn restart(appimage: &Path, vault: Option<&Path>) -> Result<()> {
    let mut command = appimage_command(appimage);
    if let Some(vault) = vault {
        command.arg("--").arg(vault);
    }
    command.spawn().context("Could not restart Stwdiu")?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn appimage_command(path: &Path) -> Command {
    let mut command = Command::new(path);
    command
        .env_remove("APPDIR")
        .env_remove("APPIMAGE")
        .env_remove("ARGV0")
        .env_remove("OWD")
        .stdin(Stdio::null());
    command
}

#[cfg(target_os = "linux")]
fn appimage_version(path: &Path) -> Result<Version> {
    let output = appimage_command(path)
        .env("APPIMAGE_EXTRACT_AND_RUN", "1")
        .arg("--version")
        .output()
        .context("Could not run the Stwdiu AppImage")?;
    ensure!(output.status.success(), "The Stwdiu AppImage failed to run");
    let reported = std::str::from_utf8(&output.stdout)?.trim();
    let version = reported
        .strip_prefix("stwdiu ")
        .or_else(|| reported.strip_prefix("twome "))
        .context("The AppImage did not report a Stwdiu version")?;
    Ok(Version::parse(version)?)
}

#[cfg(target_os = "linux")]
fn download(base: &str, asset: &str, path: &Path, max_size: &str) -> Result<()> {
    let output = Command::new("curl")
        .args([
            "--disable",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "15",
            "--max-time",
            "300",
            "--retry",
            "2",
            "--max-filesize",
            max_size,
            "--output",
        ])
        .arg(path)
        .arg(format!("{base}/{asset}"))
        .stdin(Stdio::null())
        .output()
        .context("Could not run curl")?;
    ensure!(
        output.status.success(),
        "Could not download {asset}: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
fn verify_checksum(candidate: &Path, checksums: &str) -> Result<()> {
    let expected = expected_checksum_for(checksums, ASSET)?;
    let output = Command::new("sha256sum")
        .arg("--")
        .arg(candidate)
        .stdin(Stdio::null())
        .output()
        .context("Could not run sha256sum")?;
    let actual = std::str::from_utf8(&output.stdout)?
        .split_whitespace()
        .next();
    ensure!(
        output.status.success() && actual.is_some_and(|hash| hash.eq_ignore_ascii_case(expected)),
        "The AppImage checksum did not match"
    );
    Ok(())
}

impl Release {
    #[cfg(all(test, target_os = "linux"))]
    fn update(self, installed: &Version, include_prereleases: bool) -> Option<Update> {
        self.update_for_asset(installed, include_prereleases, ASSET)
    }

    fn update_for_asset(
        self,
        installed: &Version,
        include_prereleases: bool,
        expected_asset: &str,
    ) -> Option<Update> {
        let version = Version::parse(self.tag_name.strip_prefix('v')?).ok()?;
        if self.draft
            || (!include_prereleases && (self.prerelease || !version.pre.is_empty()))
            || version.cmp_precedence(installed) != Ordering::Greater
            || !self
                .assets
                .iter()
                .any(|asset| asset.name == expected_asset && asset.state == "uploaded")
        {
            return None;
        }
        Some(Update {
            version,
            url: format!("{RELEASE_PAGE}/{}", self.tag_name),
            can_verify: self
                .assets
                .iter()
                .any(|asset| asset.name == CHECKSUMS && asset.state == "uploaded"),
        })
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    fn release(tag: &str, prerelease: bool) -> Release {
        Release {
            tag_name: tag.into(),
            draft: false,
            prerelease,
            assets: vec![Asset {
                name: ASSET.into(),
                state: "uploaded".into(),
            }],
        }
    }

    #[test]
    fn skips_downloads_for_other_architectures() -> Result<()> {
        let installed = Version::parse("1.0.0")?;
        for asset in [
            "Stwdiu-x86_64.AppImage",
            "Stwdiu-aarch64.AppImage",
            "Stwdiu-Windows-x64.zip",
            "Stwdiu-Windows-ARM64.zip",
        ] {
            let mut candidate = release("v2.0.0", false);
            candidate.assets[0].name = asset.into();
            let expected = match std::env::consts::ARCH {
                "x86_64" => asset == "Stwdiu-x86_64.AppImage",
                "aarch64" => asset == "Stwdiu-aarch64.AppImage",
                _ => false,
            };
            assert_eq!(candidate.update(&installed, false).is_some(), expected);
        }
        Ok(())
    }

    #[test]
    fn only_offers_newer_versions_in_the_selected_channel() -> Result<()> {
        let installed = Version::parse("1.2.9")?;
        assert!(
            release("v1.2.10", false)
                .update(&installed, false)
                .is_some()
        );
        assert!(
            release("v1.2.9+rebuilt", false)
                .update(&installed, true)
                .is_none()
        );
        assert!(release("v1.2.8", false).update(&installed, true).is_none());
        assert!(
            release("v1.3.0-rc.1", true)
                .update(&installed, false)
                .is_none()
        );
        assert!(release("v1.3.0", true).update(&installed, false).is_none());
        assert!(
            release("v1.3.0-rc.1", false)
                .update(&installed, false)
                .is_none()
        );
        assert_eq!(
            release("v1.3.0-rc.1", true)
                .update(&installed, true)
                .map(|update| update.url),
            Some(format!("{RELEASE_PAGE}/v1.3.0-rc.1"))
        );
        let installed = Version::parse("1.3.0-rc.1")?;
        assert!(release("v1.3.0", false).update(&installed, false).is_some());
        Ok(())
    }

    #[test]
    fn only_enables_install_for_releases_with_uploaded_checksums() -> Result<()> {
        let installed = Version::parse("1.0.0")?;
        assert!(
            !release("v2.0.0", false)
                .update(&installed, false)
                .unwrap()
                .can_verify
        );

        let mut candidate = release("v2.0.0", false);
        candidate.assets.push(Asset {
            name: CHECKSUMS.into(),
            state: "uploaded".into(),
        });
        assert!(candidate.update(&installed, false).unwrap().can_verify);
        Ok(())
    }

    #[test]
    fn verifies_the_checksum_for_the_appimage_asset() -> Result<()> {
        let file = tempfile::NamedTempFile::new()?;
        fs::write(file.path(), b"abc")?;
        let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let checksums = format!("{hash}  other-file\n{hash}  {ASSET}\n");
        verify_checksum(file.path(), &checksums)?;
        assert!(verify_checksum(file.path(), &format!("{hash}  other-file")).is_err());
        fs::write(file.path(), b"changed")?;
        assert!(verify_checksum(file.path(), &checksums).is_err());
        Ok(())
    }

    #[test]
    fn skips_drafts_invalid_tags_and_releases_without_uploaded_appimages() -> Result<()> {
        let installed = Version::parse("1.0.0")?;
        assert!(release("vnightly", true).update(&installed, true).is_none());
        let mut candidate = release("v2.0.0", false);
        candidate.draft = true;
        assert!(candidate.update(&installed, true).is_none());
        let mut candidate = release("v2.0.0", false);
        candidate.assets[0].state = "new".into();
        assert!(candidate.update(&installed, true).is_none());
        let mut candidate = release("v2.0.0", false);
        candidate.assets.clear();
        assert!(candidate.update(&installed, true).is_none());
        Ok(())
    }
}
