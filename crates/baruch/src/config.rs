use crate::layout;
use crate::nav::Ref;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const APP_DIR: &str = "baruch";
const DB_NAME: &str = "baruch.sqlite";
const PENDING_DB_NAME: &str = "baruch.sqlite.pending";
const DB_SHA_NAME: &str = "baruch.sqlite.sha256";
const PENDING_DB_SHA_NAME: &str = "baruch.sqlite.pending.sha256";
const ARCHIVE_NAME: &str = "baruch.sqlite.gz";
const STATE_NAME: &str = "state.toml";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct State {
    pub book: u8,
    pub chapter: u8,
    pub verse: u8,
    #[serde(default = "default_font_size")]
    pub font_size: i32,
    #[serde(default)]
    pub interlinear: bool,
    #[serde(default = "default_true")]
    pub paragraphs: bool,
    /// Keep reading into the next chapter as the passage scrolls.
    #[serde(default)]
    pub continuous: bool,
    #[serde(default)]
    pub search_mode: u32,
    #[serde(default)]
    pub search_match_case: bool,
    /// Older Exact word flag. `1` loads as Exact word in the match menu.
    #[serde(default)]
    pub search_words: u32,
    /// Reading-column width in logical pixels. `0` keeps the automatic measure.
    /// Shared by a chapter, commentary, the Treasury, a library article, and a note.
    #[serde(default)]
    pub column_width: i32,
    /// Anonymous usage stats consent. `None` until the first-launch prompt is answered.
    #[serde(default)]
    pub analytics: Option<bool>,
}

fn default_font_size() -> i32 {
    layout::DEFAULT_FONT
}

fn default_true() -> bool {
    true
}

impl Default for State {
    fn default() -> Self {
        Self {
            book: 1,
            chapter: 1,
            verse: 1,
            font_size: layout::DEFAULT_FONT,
            interlinear: false,
            paragraphs: true,
            continuous: false,
            search_mode: 0,
            search_match_case: false,
            search_words: 0,
            column_width: 0,
            analytics: None,
        }
    }
}

impl From<State> for Ref {
    fn from(s: State) -> Self {
        Ref {
            book: s.book,
            chapter: s.chapter,
            verse: s.verse,
        }
    }
}

impl State {
    pub fn from_ref(r: Ref, font_size: i32, paragraphs: bool) -> Self {
        Self {
            book: r.book,
            chapter: r.chapter,
            verse: r.verse,
            font_size,
            interlinear: false,
            paragraphs,
            continuous: false,
            search_mode: 0,
            search_match_case: false,
            search_words: 0,
            column_width: 0,
            analytics: None,
        }
    }
}

pub fn locate_database() -> Result<PathBuf, String> {
    apply_pending_db_update();
    if let Ok(p) = std::env::var("BARUCH_DB").or_else(|_| std::env::var("BIBLE_APP_DB")) {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Ok(p);
        }
    }
    let local = find_data_file(DB_NAME);
    if let Some(local) = local {
        return Ok(local);
    }
    let gz = find_data_file(ARCHIVE_NAME);
    // One unpack at a time: windows (and parallel tests) share a single `.partial`
    // file, so a second unpacker would truncate or rename it out from under the first.
    static UNPACK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _unpacking = UNPACK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(dest) = xdg_db_path() {
        if dest.is_file() && !archive_newer(gz.as_deref(), &dest) {
            return Ok(dest);
        }
        if let Some(gz) = gz {
            extract_gzip(&gz, &dest).map_err(|e| {
                format!(
                    "Could not unpack {} to {}:\n{e}",
                    gz.display(),
                    dest.display()
                )
            })?;
            return Ok(dest);
        }
        if dest.is_file() {
            return Ok(dest);
        }
    } else if gz.is_some() {
        return Err(
            "Found a shipped database archive but could not determine a writable data directory."
                .into(),
        );
    }
    Err(database_hint())
}

fn archive_newer(gz: Option<&Path>, dest: &Path) -> bool {
    let Some(gz) = gz else {
        return false;
    };
    let Ok(gz_time) = fs::metadata(gz).and_then(|m| m.modified()) else {
        return false;
    };
    let Ok(dest_time) = fs::metadata(dest).and_then(|m| m.modified()) else {
        return true;
    };
    gz_time > dest_time
}

fn xdg_db_path() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join(APP_DIR).join(DB_NAME))
}

pub fn pending_db_path() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join(APP_DIR).join(PENDING_DB_NAME))
}

pub fn pending_db_sha_path() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join(APP_DIR).join(PENDING_DB_SHA_NAME))
}

fn installed_db_sha_path() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join(APP_DIR).join(DB_SHA_NAME))
}

pub fn installed_db_sha256() -> Option<String> {
    let path = installed_db_sha_path()?;
    let text = fs::read_to_string(path).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Promote a staged database update (`bible-app.sqlite.pending`) before SQLite opens it.
fn apply_pending_db_update() {
    let (Some(pending), Some(dest)) = (pending_db_path(), xdg_db_path()) else {
        return;
    };
    if !pending.is_file() {
        return;
    }
    if fs::rename(&pending, &dest).is_ok() {
        if let (Some(pending_sha), Some(dest_sha)) = (pending_db_sha_path(), installed_db_sha_path())
        {
            if pending_sha.is_file() {
                let _ = fs::rename(pending_sha, dest_sha);
            }
        }
    }
}

fn find_data_file(name: &str) -> Option<PathBuf> {
    if let Ok(cwd) = std::env::current_dir() {
        let mut dir = Some(cwd);
        for _ in 0..6 {
            let Some(current) = dir else {
                break;
            };
            let nested = current.join("data").join(name);
            if nested.is_file() {
                return Some(nested);
            }
            dir = current.parent().map(Path::to_path_buf);
        }
    }
    let Ok(exe) = std::env::current_exe() else {
        return None;
    };
    let mut dir = exe.parent().map(Path::to_path_buf);
    for _ in 0..10 {
        let Some(current) = dir else {
            break;
        };
        let beside = current.join(name);
        if beside.is_file() {
            return Some(beside);
        }
        let nested = current.join("data").join(name);
        if nested.is_file() {
            return Some(nested);
        }
        dir = current.parent().map(Path::to_path_buf);
    }
    // macOS .app bundle: <App>.app/Contents/MacOS/baruch with <App>.app/Contents/Resources/<name>.
    let resources = exe.parent()?.parent()?.join("Resources").join(name);
    if resources.is_file() {
        return Some(resources);
    }
    // Installed layout: <prefix>/bin/baruch with <prefix>/share/baruch/<name>.
    let shared = exe.parent()?.parent()?.join("share").join(APP_DIR).join(name);
    shared.is_file().then_some(shared)
}

fn extract_gzip(src: &Path, dest: &Path) -> io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dest.with_extension(format!("sqlite.partial.{}.{n}", std::process::id()));
    {
        let input = fs::File::open(src)?;
        let mut decoder = flate2::read::GzDecoder::new(input);
        let mut output = fs::File::create(&tmp)?;
        io::copy(&mut decoder, &mut output)?;
    }
    fs::rename(tmp, dest)?;
    Ok(())
}

pub fn database_hint() -> String {
    "No baruch.sqlite found.\n\n\
     Expected data/baruch.sqlite.gz in this checkout (unpacked on first run to \
     ~/.local/share/baruch/), data/baruch.sqlite, or BARUCH_DB."
        .into()
}

pub fn load_state() -> State {
    let Some(path) = state_path() else {
        return State::default();
    };
    let Ok(text) = fs::read_to_string(&path) else {
        return State::default();
    };
    toml::from_str(&text).unwrap_or_default()
}

pub fn save_state(state: &State) {
    let Some(path) = state_path() else { return };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let text = toml::to_string_pretty(state).unwrap_or_default();
    let _ = fs::write(path, text);
}

fn state_path() -> Option<PathBuf> {
    #[cfg(test)]
    {
        Some(test_dir().join(STATE_NAME))
    }
    #[cfg(not(test))]
    {
        Some(dirs::config_dir()?.join(APP_DIR).join(STATE_NAME))
    }
}

/// Per-process scratch directory that stands in for the user's config and data
/// directories under `cargo test`, so tests never read or overwrite real reading
/// position, settings, bookmarks, notes, or highlights.
#[cfg(test)]
pub fn test_dir() -> PathBuf {
    std::env::temp_dir().join(format!("baruch-test-{}", std::process::id()))
}

pub fn database_missing_title() -> &'static str {
    "No Bible database"
}

#[allow(dead_code)]
pub fn path_display(path: &Path) -> String {
    path.display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn tests_never_touch_the_real_state_file() {
        let path = state_path().unwrap();
        assert!(path.starts_with(test_dir()), "{path:?}");
        if let Some(real) = dirs::config_dir() {
            assert!(!path.starts_with(real.join(APP_DIR)), "{path:?}");
        }
    }

    #[test]
    fn old_state_defaults_paragraphs_on() {
        let s: State = toml::from_str("book = 1\nchapter = 1\nverse = 1\n").unwrap();
        assert!(s.paragraphs);
        assert!(!s.continuous);
        assert!(!s.interlinear);
        assert_eq!(s.font_size, layout::DEFAULT_FONT);
        assert_eq!(s.column_width, 0);
        assert!(!s.search_match_case);
        assert_eq!(s.analytics, None);
    }

    #[test]
    fn analytics_consent_round_trips_in_state() {
        for consent in [Some(true), Some(false), None] {
            let state = State {
                analytics: consent,
                ..State::default()
            };
            let restored: State = toml::from_str(&toml::to_string(&state).unwrap()).unwrap();
            assert_eq!(restored.analytics, consent);
        }
    }

    #[test]
    fn search_match_case_round_trips_in_state() {
        let state = State {
            search_mode: 3,
            search_match_case: true,
            ..State::default()
        };
        let serialized = toml::to_string(&state).unwrap();
        let restored: State = toml::from_str(&serialized).unwrap();
        assert!(restored.search_match_case);
        assert_eq!(restored.search_mode, 3);
    }

    #[test]
    fn extract_gzip_roundtrip() {
        let dir = std::env::temp_dir().join(format!("baruch-gz-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("t.sqlite.gz");
        let dest = dir.join("t.sqlite");
        {
            let file = fs::File::create(&src).unwrap();
            let mut enc = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
            enc.write_all(b"sqlite-payload").unwrap();
            enc.finish().unwrap();
        }
        extract_gzip(&src, &dest).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"sqlite-payload");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_extracts_never_interleave() {
        let dir = std::env::temp_dir().join(format!("baruch-gz-par-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("t.sqlite.gz");
        let dest = dir.join("t.sqlite");
        let payload: Vec<u8> = (0..4_000_000u32).flat_map(|i| i.to_le_bytes()).collect();
        {
            let file = fs::File::create(&src).unwrap();
            let mut enc = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
            enc.write_all(&payload).unwrap();
            enc.finish().unwrap();
        }
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| extract_gzip(&src, &dest).unwrap());
            }
        });
        assert!(fs::read(&dest).unwrap() == payload, "extracted database was corrupted");
        let _ = fs::remove_dir_all(&dir);
    }
}
