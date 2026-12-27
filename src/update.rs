use std::env;
use std::fs;
use std::io::{Cursor, Read as _};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail};
use rust_i18n::t;
use semver::Version;
use serde::Deserialize;

const RELEASES_URL: &str = "https://api.github.com/repos/Gakusyun/Glass/releases?per_page=30";
const USER_AGENT: &str = concat!("glass/", env!("CARGO_PKG_VERSION"));
const MAX_RELEASE_BYTES: u64 = 1024 * 1024;
const MAX_DOWNLOAD_BYTES: u64 = 100 * 1024 * 1024;
const EXE_NAME: &str = "glass.exe";

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// The version compiled into this binary.
pub fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("CARGO_PKG_VERSION is valid semver")
}

/// Downloads the latest stable release and replaces the running executable
/// with its `glass.exe`.
pub fn update(report: &mut dyn FnMut(&str)) -> Result<()> {
    report(&t!("update.checking"));
    let agent = agent();
    let Some((version, release)) = latest_stable_release(&agent)? else {
        report(&t!("update.none"));
        return Ok(());
    };
    let current = current_version();
    if version <= current {
        report(&t!("update.up_to_date", version = current.to_string()));
        return Ok(());
    }
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name.to_ascii_lowercase().ends_with(".zip"))
        .ok_or_else(|| anyhow!(t!("update.no_asset", version = version.to_string())))?;
    report(&t!(
        "update.downloading",
        name = asset.name.clone(),
        version = version.to_string()
    ));
    let archive = fetch_bytes(&agent, &asset.browser_download_url, MAX_DOWNLOAD_BYTES)?;
    let exe = extract_exe(&archive)?;
    replace_current_exe(&exe)?;
    report(&t!("update.installed", version = version.to_string()));
    Ok(())
}

fn agent() -> ureq::Agent {
    // Use Windows' own TLS stack (SChannel) so system certificates and proxies
    // keep working without bundling a TLS implementation.
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(120)))
        .tls_config(tls)
        .build()
        .into()
}

fn fetch_bytes(agent: &ureq::Agent, url: &str, limit: u64) -> Result<Vec<u8>> {
    let mut response = agent
        .get(url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/vnd.github+json")
        .call()
        .with_context(|| format!("GET {url}"))?;
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .with_context(|| format!("failed to read {url}"))
}

fn latest_stable_release(agent: &ureq::Agent) -> Result<Option<(Version, Release)>> {
    let bytes = fetch_bytes(agent, RELEASES_URL, MAX_RELEASE_BYTES)?;
    let releases: Vec<Release> =
        serde_json::from_slice(&bytes).context("failed to parse the release list")?;
    Ok(pick_latest_stable(releases))
}

/// Picks the highest semver tag among published, non-prerelease releases.
fn pick_latest_stable(releases: Vec<Release>) -> Option<(Version, Release)> {
    releases
        .into_iter()
        .filter(|release| !release.draft && !release.prerelease)
        .filter_map(|release| {
            let tag = release.tag_name.trim_start_matches(['v', 'V']);
            let version = Version::parse(tag).ok()?;
            version.pre.is_empty().then_some((version, release))
        })
        .max_by(|(left, _), (right, _)| left.cmp(right))
}

/// Reads the `glass.exe` entry from a release zip archive.
fn extract_exe(archive: &[u8]) -> Result<Vec<u8>> {
    let mut archive =
        zip::ZipArchive::new(Cursor::new(archive)).context("invalid release archive")?;
    let index = (0..archive.len()).find(|&index| {
        archive
            .by_index(index)
            .ok()
            .and_then(|file| file.enclosed_name())
            .and_then(|path| {
                path.file_name()
                    .map(|name| name.eq_ignore_ascii_case(EXE_NAME))
            })
            .unwrap_or(false)
    });
    let Some(index) = index else {
        bail!("the release archive does not contain {EXE_NAME}");
    };
    let mut file = archive
        .by_index(index)
        .context("failed to read from the release archive")?;
    let mut exe = Vec::with_capacity(file.size() as usize);
    file.read_to_end(&mut exe)
        .context("failed to extract glass.exe")?;
    Ok(exe)
}

/// Replaces the executable that is currently running. The running image is
/// first renamed aside (Windows allows renaming but not deleting it), then
/// removed by [`cleanup_leftovers`] on the next start.
pub fn replace_current_exe(new_exe: &[u8]) -> Result<()> {
    let current = env::current_exe().context("failed to locate the running executable")?;
    replace_executable(&current, new_exe)?;
    cleanup_leftovers();
    Ok(())
}

fn replace_executable(current: &Path, new_exe: &[u8]) -> Result<()> {
    let dir = current
        .parent()
        .context("the executable has no parent directory")?;
    let name = current
        .file_name()
        .and_then(|name| name.to_str())
        .context("the executable name is not valid UTF-8")?;
    let staged = dir.join(format!("{name}.new"));
    let old = dir.join(format!("{name}.old{}", std::process::id()));

    fs::write(&staged, new_exe).with_context(|| format!("failed to write {}", staged.display()))?;
    if let Err(err) = fs::rename(current, &old) {
        let _ = fs::remove_file(&staged);
        return Err(err).with_context(|| format!("failed to move {} aside", current.display()));
    }
    if let Err(err) = fs::rename(&staged, current) {
        // Put the original executable back so the app stays runnable.
        let _ = fs::rename(&old, current);
        let _ = fs::remove_file(&staged);
        return Err(err).with_context(|| format!("failed to replace {}", current.display()));
    }
    let _ = fs::remove_file(&old);
    Ok(())
}

/// Removes `.old*` and `.new` copies an earlier update left next to the
/// executable. Errors are ignored: a leftover may still be in use.
pub fn cleanup_leftovers() {
    let Ok(current) = env::current_exe() else {
        return;
    };
    let (Some(dir), Some(name)) = (
        current.parent(),
        current.file_name().and_then(|name| name.to_str()),
    ) else {
        return;
    };
    cleanup_in(dir, name);
}

fn cleanup_in(dir: &Path, name: &str) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(file_name) = file_name.to_str() else {
            continue;
        };
        let is_leftover = file_name
            .strip_prefix(name)
            .is_some_and(|suffix| suffix == ".new" || suffix.starts_with(".old"));
        if is_leftover {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, draft: bool, prerelease: bool) -> Release {
        Release {
            tag_name: tag.into(),
            draft,
            prerelease,
            assets: Vec::new(),
        }
    }

    #[test]
    fn picks_the_highest_stable_semver_release() {
        let releases = vec![
            release("0.0.2", false, true),
            release("v0.2.0", false, false),
            release("0.10.0", false, false),
            release("0.3.0", true, false),
            release("0.4.0-rc1", false, false),
            release("nightly-083c28c", false, true),
            release("not-a-version", false, false),
        ];
        let (version, picked) = pick_latest_stable(releases).unwrap();
        assert_eq!(version, Version::new(0, 10, 0));
        assert_eq!(picked.tag_name, "0.10.0");
        assert!(pick_latest_stable(vec![release("0.0.1", false, true)]).is_none());
    }

    #[test]
    fn parses_the_github_release_payload() {
        let releases: Vec<Release> = serde_json::from_str(
            r#"[
                {"tag_name": "nightly-083c28c", "draft": false, "prerelease": true, "assets": []},
                {"tag_name": "0.0.4", "draft": false, "prerelease": false,
                 "assets": [{"name": "glass-0.0.4.zip", "browser_download_url": "https://example.test/a.zip"}]}
            ]"#,
        )
        .unwrap();
        let (version, release) = pick_latest_stable(releases).unwrap();
        assert_eq!(version, Version::new(0, 0, 4));
        assert_eq!(release.assets[0].name, "glass-0.0.4.zip");
    }

    fn zip_with_entries(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, contents) in entries {
            writer.start_file(*name, options).unwrap();
            std::io::Write::write_all(&mut writer, contents).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn extracts_glass_exe_from_the_release_zip() {
        let archive = zip_with_entries(&[("readme.txt", b"hi"), ("Glass.EXE", b"binary")]);
        assert_eq!(extract_exe(&archive).unwrap(), b"binary");

        let archive = zip_with_entries(&[("bin/glass.exe", b"nested")]);
        assert_eq!(extract_exe(&archive).unwrap(), b"nested");

        let archive = zip_with_entries(&[("readme.txt", b"hi")]);
        assert!(extract_exe(&archive).is_err());
    }

    #[test]
    fn replaces_an_executable_and_leaves_no_leftovers() {
        let dir = env::temp_dir().join(format!("glass-update-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("glass.exe");
        fs::write(&exe, b"old").unwrap();

        replace_executable(&exe, b"new").unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        assert!(!dir.join("glass.exe.new").exists());
        assert!(
            fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .all(|entry| !entry.file_name().to_string_lossy().contains(".old"))
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cleans_up_old_and_staged_copies() {
        let dir = env::temp_dir().join(format!("glass-cleanup-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for name in [
            "glass.exe",
            "glass.exe.old123",
            "glass.exe.old",
            "glass.exe.new",
            "other.old",
        ] {
            fs::write(dir.join(name), b"x").unwrap();
        }
        cleanup_in(&dir, "glass.exe");
        assert!(dir.join("glass.exe").exists());
        assert!(dir.join("other.old").exists());
        assert!(!dir.join("glass.exe.old123").exists());
        assert!(!dir.join("glass.exe.old").exists());
        assert!(!dir.join("glass.exe.new").exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
