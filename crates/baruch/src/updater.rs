//! Self-updater backed by GitHub Releases.
//!
//! Checks the latest GitHub Release, verifies SHA-256 checksums, atomically
//! swaps the running binary, optionally stages an updated SQLite library
//! database, and restarts the application.

use flate2::read::GzDecoder;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Set at build time (e.g. `BARUCH_PACKAGED=deb` or `BARUCH_PACKAGED=arch`) for
/// distro packages: the system package manager owns the binary, so updates open
/// the release page instead of self-replacing.
pub const PACKAGE_KIND: Option<&str> = option_env!("BARUCH_PACKAGED");
pub const PACKAGED: bool = PACKAGE_KIND.is_some();

pub fn install_kind() -> &'static str {
    match PACKAGE_KIND {
        Some(kind) if !kind.is_empty() => kind,
        Some(_) => "packaged",
        None => "standalone",
    }
}
pub const DEFAULT_REPO: &str = "timjonez/baruch";
const CHECKSUMS_ASSET: &str = "SHA256SUMS.txt";
const DB_ARCHIVE_ASSET: &str = "baruch.sqlite.gz";

/// Parsed semantic version (`MAJOR.MINOR.PATCH[-PRERELEASE]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
}

impl SemVer {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let without_v = trimmed
            .strip_prefix('v')
            .or_else(|| trimmed.strip_prefix('V'))
            .unwrap_or(trimmed);
        // Strip optional build metadata (+...)
        let without_build = without_v.split('+').next()?;
        let (core, pre) = match without_build.split_once('-') {
            Some((c, p)) if !p.is_empty() => (c, Some(p.to_string())),
            Some(_) => return None,
            None => (without_build, None),
        };
        let mut parts = core.split('.');
        let major = parts.next()?.parse::<u64>().ok()?;
        let minor = parts.next()?.parse::<u64>().ok()?;
        let patch = parts.next()?.parse::<u64>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
            pre,
        })
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => a.cmp(b),
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Metadata about an available GitHub Release update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub tag_name: String,
    pub html_url: String,
    pub binary_asset_name: String,
    pub binary_download_url: String,
    pub binary_sha256: Option<String>,
    pub db_download_url: Option<String>,
    pub db_sha256: Option<String>,
}

impl ReleaseInfo {
    pub fn has_db_update(&self) -> bool {
        self.db_download_url.is_some()
    }
}

/// Result of checking GitHub Releases for an update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckOutcome {
    UpToDate,
    UpdateAvailable(ReleaseInfo),
}

/// UI-facing state machine for the in-app updater banner and menu item.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    Available(ReleaseInfo),
    Downloading {
        version: String,
        stage: String,
    },
    ReadyToRestart {
        version: String,
    },
    Error {
        message: String,
        retry_install: Option<ReleaseInfo>,
    },
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
}

/// Returns the expected gzipped binary asset name for the current OS and CPU architecture.
pub fn target_asset_name() -> Option<&'static str> {
    target_asset_name_for(std::env::consts::OS, std::env::consts::ARCH)
}

pub fn target_asset_name_for(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("linux", "x86_64") => Some("baruch-linux-x86_64.gz"),
        ("linux", "aarch64") => Some("baruch-linux-aarch64.gz"),
        ("macos", "aarch64") => Some("baruch-macos-aarch64.gz"),
        ("macos", "x86_64") => Some("baruch-macos-x86_64.gz"),
        ("windows", "x86_64") => Some("baruch-windows-x86_64.exe.gz"),
        _ => None,
    }
}

/// Returns `true` when background auto-update checks are disabled via environment variable.
pub fn auto_update_disabled() -> bool {
    std::env::var("BARUCH_NO_AUTO_UPDATE")
        .or_else(|_| std::env::var("BIBLE_APP_NO_AUTO_UPDATE"))
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

fn update_repo() -> String {
    std::env::var("BARUCH_UPDATE_REPO")
        .or_else(|_| std::env::var("BIBLE_APP_UPDATE_REPO"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_REPO.to_string())
}

fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent(format!("baruch/{CURRENT_VERSION}"))
        .build()
        .into()
}

fn download_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(300)))
        .user_agent(format!("baruch/{CURRENT_VERSION}"))
        .build()
        .into()
}

const NETWORK_RETRY_DELAY: Duration = Duration::from_secs(1);
const OFFLINE_MESSAGE: &str =
    "Couldn't connect to GitHub. Check your internet connection or proxy settings.";

/// True for failures that mean we never reached the server (offline, DNS, refused, timed out).
fn is_connectivity_error(err: &ureq::Error) -> bool {
    match err {
        ureq::Error::HostNotFound | ureq::Error::ConnectionFailed | ureq::Error::Timeout(_) => true,
        ureq::Error::Io(e) => is_connectivity_io_error(e),
        _ => false,
    }
}

fn is_connectivity_io_error(e: &io::Error) -> bool {
    use io::ErrorKind::*;
    if matches!(
        e.kind(),
        ConnectionRefused
            | ConnectionReset
            | ConnectionAborted
            | NotConnected
            | TimedOut
            | NetworkUnreachable
            | HostUnreachable
            | NetworkDown
            | AddrNotAvailable
    ) {
        return true;
    }
    // WSAHOST_NOT_FOUND, WSATRY_AGAIN, WSANO_DATA
    if cfg!(windows) && matches!(e.raw_os_error(), Some(11001 | 11002 | 11004)) {
        return true;
    }
    // Unix getaddrinfo failures carry no errno/kind, only a message.
    let msg = e.to_string().to_ascii_lowercase();
    msg.contains("failed to lookup address") || msg.contains("name or service not known")
}

/// Issue a GET, retrying once after a short pause if the server couldn't be reached.
fn get_with_retry(
    agent: &ureq::Agent,
    url: &str,
    accept: Option<&str>,
) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    let send = || {
        let mut req = agent.get(url);
        if let Some(accept) = accept {
            req = req.header("Accept", accept);
        }
        req.call()
    };
    match send() {
        Err(e) if is_connectivity_error(&e) => {
            std::thread::sleep(NETWORK_RETRY_DELAY);
            send()
        }
        other => other,
    }
}

/// Parse standard `sha256sum` output (`<hex>  <filename>`) into a map of filename -> lowercase hex.
pub fn parse_sha256sums(contents: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else { continue };
        let Some(raw_name) = parts.next() else { continue };
        // Strip leading '*' used by sha256sum binary mode or './' path prefixes.
        let name = raw_name
            .trim_start_matches('*')
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(raw_name);
        if hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            map.insert(name.to_string(), hash.to_ascii_lowercase());
        }
    }
    map
}

/// Select the update info from a parsed GitHub release, comparing versions and assets.
fn evaluate_release(
    release: GitHubRelease,
    current_version: &str,
    asset_name: &str,
    checksums: &HashMap<String, String>,
    installed_db_sha256: Option<&str>,
) -> Result<CheckOutcome, String> {
    if release.draft || release.prerelease {
        return Ok(CheckOutcome::UpToDate);
    }

    let current = SemVer::parse(current_version)
        .ok_or_else(|| format!("Invalid current version: {current_version}"))?;
    let remote = SemVer::parse(&release.tag_name)
        .ok_or_else(|| format!("Unrecognized release tag: {}", release.tag_name))?;

    if remote <= current {
        return Ok(CheckOutcome::UpToDate);
    }

    let bin_asset = release
        .assets
        .iter()
        .find(|a| a.name == asset_name)
        .ok_or_else(|| {
            format!(
                "Release {} does not include a binary for this platform ({asset_name}).",
                release.tag_name
            )
        })?;

    let binary_sha256 = checksums.get(asset_name).cloned();

    let (db_download_url, db_sha256) = match release.assets.iter().find(|a| a.name == DB_ARCHIVE_ASSET)
    {
        Some(db_asset) => {
            let remote_db_hash = checksums.get(DB_ARCHIVE_ASSET).cloned();
            let needs_db = match (installed_db_sha256, remote_db_hash.as_deref()) {
                (Some(local), Some(remote)) => !local.eq_ignore_ascii_case(remote),
                _ => true,
            };
            if needs_db {
                (Some(db_asset.browser_download_url.clone()), remote_db_hash)
            } else {
                (None, None)
            }
        }
        None => (None, None),
    };

    let version = release
        .tag_name
        .strip_prefix('v')
        .or_else(|| release.tag_name.strip_prefix('V'))
        .unwrap_or(&release.tag_name)
        .to_string();

    Ok(CheckOutcome::UpdateAvailable(ReleaseInfo {
        version,
        tag_name: release.tag_name,
        html_url: release.html_url,
        binary_asset_name: bin_asset.name.clone(),
        binary_download_url: bin_asset.browser_download_url.clone(),
        binary_sha256,
        db_download_url,
        db_sha256,
    }))
}

/// Query GitHub Releases API for the latest release and compare against `CURRENT_VERSION`.
pub fn check_for_update(installed_db_sha256: Option<&str>) -> Result<CheckOutcome, String> {
    let asset_name = target_asset_name().ok_or_else(|| {
        format!(
            "Self-update is not supported on {}-{}.",
            std::env::consts::OS,
            std::env::consts::ARCH
        )
    })?;

    let repo = update_repo();
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let agent = http_agent();

    let mut resp = match get_with_retry(&agent, &url, Some("application/vnd.github+json")) {
        Ok(r) => r,
        Err(ureq::Error::StatusCode(404)) => return Ok(CheckOutcome::UpToDate),
        Err(e) if is_connectivity_error(&e) => return Err(OFFLINE_MESSAGE.into()),
        Err(e) => return Err(format!("Could not reach GitHub Releases: {e}")),
    };

    let body = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("Could not read release metadata: {e}"))?;
    let release: GitHubRelease = serde_json::from_str(&body)
        .map_err(|e| format!("Could not parse release metadata: {e}"))?;

    let checksums = if let Some(sum_asset) =
        release.assets.iter().find(|a| a.name == CHECKSUMS_ASSET)
    {
        match get_with_retry(&agent, &sum_asset.browser_download_url, None) {
            Ok(mut r) => r
                .body_mut()
                .read_to_string()
                .map(|s| parse_sha256sums(&s))
                .unwrap_or_default(),
            Err(_) => HashMap::new(),
        }
    } else {
        HashMap::new()
    };

    evaluate_release(
        release,
        CURRENT_VERSION,
        asset_name,
        &checksums,
        installed_db_sha256,
    )
}

/// Remove any leftover `<exe>.old` binary from a previous Windows self-update.
pub fn cleanup_old_binary() {
    if let Ok(exe) = std::env::current_exe() {
        let old = append_suffix(&exe, ".old");
        if old.is_file() {
            let _ = fs::remove_file(&old);
        }
    }
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

fn download_and_hash(agent: &ureq::Agent, url: &str, dest: &Path) -> Result<String, String> {
    let mut resp = get_with_retry(agent, url, None).map_err(|e| {
        if is_connectivity_error(&e) {
            OFFLINE_MESSAGE.to_string()
        } else {
            format!("Download failed: {e}")
        }
    })?;
    let mut reader = resp.body_mut().as_reader();
    let mut out = File::create(dest).map_err(|e| {
        if e.kind() == io::ErrorKind::PermissionDenied {
            format!(
                "Cannot write to {} (permission denied). Download the release manually.",
                dest.display()
            )
        } else {
            format!("Could not create temporary file {}: {e}", dest.display())
        }
    })?;

    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Error reading download stream: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n])
            .map_err(|e| format!("Error writing temporary file: {e}"))?;
    }
    out.flush()
        .map_err(|e| format!("Error flushing temporary file: {e}"))?;

    let digest = hasher.finalize();
    Ok(hex_lower(&digest))
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn decompress_gzip_file(src: &Path, dest: &Path) -> Result<(), String> {
    let input = File::open(src).map_err(|e| format!("Could not open downloaded archive: {e}"))?;
    let mut decoder = GzDecoder::new(input);
    let mut out =
        File::create(dest).map_err(|e| format!("Could not create {}: {e}", dest.display()))?;
    io::copy(&mut decoder, &mut out)
        .map_err(|e| format!("Could not decompress update archive: {e}"))?;
    out.flush()
        .map_err(|e| format!("Could not flush {}: {e}", dest.display()))?;
    Ok(())
}

/// Atomically replace `target_exe` with `staged_new`.
fn replace_executable(staged_new: &Path, target_exe: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o755);
        fs::set_permissions(staged_new, perms)
            .map_err(|e| format!("Could not mark updated binary executable: {e}"))?;
        fs::rename(staged_new, target_exe).map_err(|e| {
            format!(
                "Could not replace {} with updated binary: {e}",
                target_exe.display()
            )
        })?;
        Ok(())
    }

    #[cfg(windows)]
    {
        let backup = append_suffix(target_exe, ".old");
        if backup.exists() {
            let _ = fs::remove_file(&backup);
        }
        fs::rename(target_exe, &backup)
            .map_err(|e| format!("Could not move current binary aside: {e}"))?;
        if let Err(e) = fs::rename(staged_new, target_exe) {
            let _ = fs::rename(&backup, target_exe);
            return Err(format!("Could not install updated binary: {e}"));
        }
        Ok(())
    }
}

/// Download, verify, and atomically install the update binary (and optional library database).
pub fn install_update(
    release: &ReleaseInfo,
    mut on_stage: impl FnMut(&str),
) -> Result<(), String> {
    if PACKAGED {
        return Err("This copy is managed by your package manager.".into());
    }
    let raw_exe = std::env::current_exe()
        .map_err(|e| format!("Could not determine current executable path: {e}"))?;
    let current_exe = fs::canonicalize(&raw_exe).unwrap_or(raw_exe);

    let agent = download_agent();

    // 1. Download and verify binary archive into the same directory as current_exe
    let dl_gz = append_suffix(&current_exe, ".update.gz");
    let staged_new = append_suffix(&current_exe, ".update.new");

    on_stage("Downloading update…");
    let actual_hash = match download_and_hash(&agent, &release.binary_download_url, &dl_gz) {
        Ok(h) => h,
        Err(e) => {
            let _ = fs::remove_file(&dl_gz);
            return Err(e);
        }
    };

    if let Some(expected) = &release.binary_sha256 {
        on_stage("Verifying checksum…");
        if !actual_hash.eq_ignore_ascii_case(expected) {
            let _ = fs::remove_file(&dl_gz);
            return Err(format!(
                "Checksum mismatch for {} (expected {}, got {}).",
                release.binary_asset_name, expected, actual_hash
            ));
        }
    }

    on_stage("Unpacking binary…");
    if let Err(e) = decompress_gzip_file(&dl_gz, &staged_new) {
        let _ = fs::remove_file(&dl_gz);
        let _ = fs::remove_file(&staged_new);
        return Err(e);
    }
    let _ = fs::remove_file(&dl_gz);

    // 2. Optionally download and stage an updated SQLite library database
    if let Some(db_url) = &release.db_download_url {
        if let Some(pending_db) = crate::config::pending_db_path() {
            if let Some(parent) = pending_db.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Could not create data directory: {e}"))?;
            }
            let db_gz = append_suffix(&pending_db, ".gz");
            on_stage("Downloading library update…");
            let db_hash = match download_and_hash(&agent, db_url, &db_gz) {
                Ok(h) => h,
                Err(e) => {
                    let _ = fs::remove_file(&db_gz);
                    let _ = fs::remove_file(&staged_new);
                    return Err(e);
                }
            };
            if let Some(expected_db) = &release.db_sha256 {
                on_stage("Verifying library checksum…");
                if !db_hash.eq_ignore_ascii_case(expected_db) {
                    let _ = fs::remove_file(&db_gz);
                    let _ = fs::remove_file(&staged_new);
                    return Err(format!(
                        "Checksum mismatch for {DB_ARCHIVE_ASSET} (expected {expected_db}, got {db_hash})."
                    ));
                }
            }
            on_stage("Unpacking library update…");
            if let Err(e) = decompress_gzip_file(&db_gz, &pending_db) {
                let _ = fs::remove_file(&db_gz);
                let _ = fs::remove_file(&pending_db);
                let _ = fs::remove_file(&staged_new);
                return Err(e);
            }
            let _ = fs::remove_file(&db_gz);
            if let Some(sha_path) = crate::config::pending_db_sha_path() {
                let _ = fs::write(sha_path, format!("{db_hash}\n"));
            }
        }
    }

    // 3. Atomically swap the executable
    on_stage("Installing update…");
    if let Err(e) = replace_executable(&staged_new, &current_exe) {
        let _ = fs::remove_file(&staged_new);
        return Err(e);
    }

    Ok(())
}

/// Open the release's GitHub page in the desktop's default browser.
pub fn open_release_page(release: &ReleaseInfo) -> Result<(), String> {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener)
        .arg(&release.html_url)
        .spawn()
        .map(drop)
        .map_err(|e| format!("Could not open {}: {e}", release.html_url))
}

/// Spawn the newly installed executable and exit the current process.
pub fn restart_self() -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("Could not locate executable to restart: {e}"))?;
    std::process::Command::new(&exe)
        .spawn()
        .map_err(|e| format!("Could not launch updated binary {}: {e}", exe.display()))?;
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;

    #[test]
    fn semver_parsing_and_ordering() {
        assert_eq!(
            SemVer::parse("v0.1.0"),
            Some(SemVer {
                major: 0,
                minor: 1,
                patch: 0,
                pre: None,
            })
        );
        assert_eq!(SemVer::parse("1.2.3+build.4"), SemVer::parse("v1.2.3"));
        assert!(SemVer::parse("0.1.0") < SemVer::parse("0.1.1"));
        assert!(SemVer::parse("0.1.9") < SemVer::parse("0.2.0"));
        assert!(SemVer::parse("0.2.0-rc.1") < SemVer::parse("0.2.0"));
        assert!(SemVer::parse("not-a-version").is_none());
        assert!(SemVer::parse("1.2").is_none());
    }

    #[test]
    fn parse_sha256sums_handles_standard_and_binary_mode() {
        let h1 = "a".repeat(64);
        let h2 = "B".repeat(64);
        let text = format!(
            "# comment\n{h1}  baruch-linux-x86_64.gz\n{h2} *dist/baruch.sqlite.gz\ninvalid line\n"
        );
        let map = parse_sha256sums(&text);
        assert_eq!(map.get("baruch-linux-x86_64.gz"), Some(&h1));
        assert_eq!(map.get("baruch.sqlite.gz"), Some(&"b".repeat(64)));
        assert_eq!(map.len(), 2);
    }

    #[test]
    fn evaluate_release_skips_same_or_older_version() {
        let rel = GitHubRelease {
            tag_name: "v0.1.0".into(),
            html_url: "https://example.com".into(),
            draft: false,
            prerelease: false,
            assets: vec![GitHubAsset {
                name: "baruch-linux-x86_64.gz".into(),
                browser_download_url: "https://example.com/bin.gz".into(),
            }],
        };
        let out = evaluate_release(
            rel,
            "0.1.0",
            "baruch-linux-x86_64.gz",
            &HashMap::new(),
            None,
        )
        .unwrap();
        assert_eq!(out, CheckOutcome::UpToDate);
    }

    #[test]
    fn evaluate_release_detects_binary_and_optional_db_update() {
        let bin_sha = "1".repeat(64);
        let db_sha = "2".repeat(64);
        let mut sums = HashMap::new();
        sums.insert("baruch-linux-x86_64.gz".into(), bin_sha.clone());
        sums.insert("baruch.sqlite.gz".into(), db_sha.clone());

        let make_rel = || GitHubRelease {
            tag_name: "v0.2.0".into(),
            html_url: "https://github.com/timjonez/baruch/releases/tag/v0.2.0".into(),
            draft: false,
            prerelease: false,
            assets: vec![
                GitHubAsset {
                    name: "baruch-linux-x86_64.gz".into(),
                    browser_download_url: "https://example.com/bin.gz".into(),
                },
                GitHubAsset {
                    name: "baruch.sqlite.gz".into(),
                    browser_download_url: "https://example.com/db.gz".into(),
                },
            ],
        };

        // Different installed DB hash -> includes DB update
        let out = evaluate_release(
            make_rel(),
            "0.1.0",
            "baruch-linux-x86_64.gz",
            &sums,
            Some(&"0".repeat(64)),
        )
        .unwrap();
        match out {
            CheckOutcome::UpdateAvailable(info) => {
                assert_eq!(info.version, "0.2.0");
                assert_eq!(info.binary_sha256.as_deref(), Some(bin_sha.as_str()));
                assert!(info.has_db_update());
                assert_eq!(info.db_sha256.as_deref(), Some(db_sha.as_str()));
            }
            other => panic!("expected update, got {other:?}"),
        }

        // Same installed DB hash -> skips DB update
        let out_same = evaluate_release(
            make_rel(),
            "0.1.0",
            "baruch-linux-x86_64.gz",
            &sums,
            Some(&db_sha),
        )
        .unwrap();
        match out_same {
            CheckOutcome::UpdateAvailable(info) => {
                assert!(!info.has_db_update());
            }
            other => panic!("expected update, got {other:?}"),
        }
    }

    #[test]
    fn decompress_and_replace_executable_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "baruch-updater-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let target = dir.join("baruch");
        fs::write(&target, b"old-binary").unwrap();

        let gz_path = dir.join("baruch.update.gz");
        {
            let f = File::create(&gz_path).unwrap();
            let mut enc = GzEncoder::new(f, Compression::fast());
            enc.write_all(b"new-binary-payload").unwrap();
            enc.finish().unwrap();
        }

        let staged = dir.join("baruch.update.new");
        decompress_gzip_file(&gz_path, &staged).unwrap();
        replace_executable(&staged, &target).unwrap();

        assert_eq!(fs::read(&target).unwrap(), b"new-binary-payload");
        assert!(!staged.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn connectivity_errors_are_classified() {
        assert!(is_connectivity_error(&ureq::Error::HostNotFound));
        assert!(is_connectivity_error(&ureq::Error::ConnectionFailed));
        assert!(is_connectivity_error(&ureq::Error::Io(io::Error::from(
            io::ErrorKind::ConnectionRefused
        ))));
        assert!(is_connectivity_error(&ureq::Error::Io(io::Error::other(
            "failed to lookup address information: Name or service not known"
        ))));
        assert!(!is_connectivity_error(&ureq::Error::StatusCode(500)));
        assert!(!is_connectivity_error(&ureq::Error::Io(io::Error::from(
            io::ErrorKind::PermissionDenied
        ))));
    }

    #[test]
    fn target_asset_names_cover_supported_platforms() {
        assert_eq!(
            target_asset_name_for("linux", "x86_64"),
            Some("baruch-linux-x86_64.gz")
        );
        assert_eq!(
            target_asset_name_for("macos", "aarch64"),
            Some("baruch-macos-aarch64.gz")
        );
        assert_eq!(
            target_asset_name_for("windows", "x86_64"),
            Some("baruch-windows-x86_64.exe.gz")
        );
        assert_eq!(target_asset_name_for("freebsd", "riscv64"), None);
    }
}
