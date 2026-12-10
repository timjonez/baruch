//! Anonymous, opt-in usage analytics sent to Aptabase.
//!
//! Nothing is sent unless the build carries an Aptabase app key
//! (`BARUCH_APTABASE_KEY` at compile time) and the user said yes on first launch
//! or in the menu. Events carry no identifiers, only a random per-launch session
//! id, and never include reading positions, search text, notes, or other content.
//! `BARUCH_NO_ANALYTICS=1` or `DO_NOT_TRACK=1` turns it off entirely.

use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const APP_KEY: Option<&str> = option_env!("BARUCH_APTABASE_KEY");
/// Required only for a self-hosted Aptabase (`A-SH-…` keys).
const SELF_HOSTED_URL: Option<&str> = option_env!("BARUCH_APTABASE_HOST");
const SDK_VERSION: &str = concat!("baruch-rs@", env!("CARGO_PKG_VERSION"));

/// Wait for the first frame (and its resolved theme) before reporting the launch.
const LAUNCH_DELAY: Duration = Duration::from_secs(3);
const FLUSH_INTERVAL: Duration = Duration::from_secs(10);
const BATCH_SIZE: usize = 25;
/// Events kept while offline; older ones are dropped first.
const MAX_QUEUED: usize = 200;

static ENABLED: AtomicBool = AtomicBool::new(false);
/// 0 = not rendered yet, 1 = light, 2 = dark.
static THEME: AtomicU8 = AtomicU8::new(0);
static WORKER: OnceLock<Sender<Event>> = OnceLock::new();
static SEEN: Mutex<Option<HashSet<String>>> = Mutex::new(None);

pub type Props = Vec<(&'static str, Value)>;

struct Event {
    name: &'static str,
    timestamp: String,
    props: Map<String, Value>,
}

/// Whether this build can send analytics at all. When false the consent prompt
/// and menu toggle stay hidden.
pub fn available() -> bool {
    if cfg!(test) || endpoint().is_none() {
        return false;
    }
    !env_flag("BARUCH_NO_ANALYTICS") && !env_flag("DO_NOT_TRACK")
}

fn env_flag(name: &str) -> bool {
    std::env::var(name)
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

/// `(events URL, app key)` for the compiled-in key.
fn endpoint() -> Option<(String, &'static str)> {
    let key = APP_KEY.map(str::trim).filter(|k| !k.is_empty())?;
    let host = match key.split('-').nth(1)? {
        "EU" => "https://eu.aptabase.com".to_string(),
        "US" => "https://us.aptabase.com".to_string(),
        "DEV" => "http://localhost:3000".to_string(),
        "SH" => SELF_HOSTED_URL?.trim_end_matches('/').to_string(),
        _ => return None,
    };
    Some((format!("{host}/api/v0/events"), key))
}

/// Turn sending on or off. The first time it is turned on in a process, the
/// launch event is reported with `launch` (settings snapshot) after a short delay.
pub fn set_enabled(on: bool, launch: impl FnOnce() -> Props) {
    if !available() {
        return;
    }
    ENABLED.store(on, Ordering::Relaxed);
    if on && WORKER.get().is_none() {
        let props = launch();
        let (tx, rx) = mpsc::channel();
        if WORKER.set(tx).is_ok() {
            std::thread::spawn(move || run_worker(rx, props));
        }
    }
}

/// Remember the theme the window resolved to, for the launch event.
pub fn observe_theme(dark: bool) {
    THEME.store(if dark { 2 } else { 1 }, Ordering::Relaxed);
}

/// Record that a feature was used. Each distinct event is sent once per launch,
/// so dashboard counts read as "launches that used this feature".
pub fn track(name: &'static str) {
    track_with(name, Vec::new());
}

pub fn track_with(name: &'static str, props: Props) {
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let Some(tx) = WORKER.get() else { return };
    let props: Map<String, Value> = props.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    let key = format!("{name}{}", Value::Object(props.clone()));
    {
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        if !seen.get_or_insert_with(HashSet::new).insert(key) {
            return;
        }
    }
    let _ = tx.send(Event {
        name,
        timestamp: iso8601_now(),
        props,
    });
}

fn run_worker(rx: Receiver<Event>, launch_props: Props) {
    let Some((url, key)) = endpoint() else { return };
    let session_id = new_session_id();
    let system = system_props();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .user_agent(format!("baruch/{}", env!("CARGO_PKG_VERSION")))
        .http_status_as_error(false)
        .build()
        .into();

    std::thread::sleep(LAUNCH_DELAY);
    let mut props: Map<String, Value> = launch_props
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
    match THEME.load(Ordering::Relaxed) {
        1 => props.insert("theme".into(), "light".into()),
        2 => props.insert("theme".into(), "dark".into()),
        _ => None,
    };
    let mut queue = vec![Event {
        name: "app_started",
        timestamp: iso8601_now(),
        props,
    }];

    loop {
        while let Ok(ev) = rx.try_recv() {
            queue.push(ev);
        }
        if ENABLED.load(Ordering::Relaxed) {
            flush(&agent, &url, key, &session_id, &system, &mut queue);
        } else {
            queue.clear();
        }
        let deadline = Instant::now() + FLUSH_INTERVAL;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match rx.recv_timeout(left) {
                Ok(ev) => queue.push(ev),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

fn flush(
    agent: &ureq::Agent,
    url: &str,
    key: &str,
    session_id: &str,
    system: &Value,
    queue: &mut Vec<Event>,
) {
    while !queue.is_empty() {
        let n = queue.len().min(BATCH_SIZE);
        let body = Value::Array(
            queue[..n]
                .iter()
                .map(|ev| {
                    json!({
                        "timestamp": ev.timestamp,
                        "sessionId": session_id,
                        "eventName": ev.name,
                        "systemProps": system,
                        "props": ev.props,
                    })
                })
                .collect(),
        );
        let sent = agent
            .post(url)
            .header("App-Key", key)
            .header("Content-Type", "application/json")
            .send(body.to_string());
        match sent {
            // A 4xx means the batch itself is bad; retrying would never succeed.
            Ok(resp) if resp.status().as_u16() < 500 => {
                queue.drain(..n);
            }
            _ => {
                if queue.len() > MAX_QUEUED {
                    queue.drain(..queue.len() - MAX_QUEUED);
                }
                return;
            }
        }
    }
}

fn system_props() -> Value {
    let (os_name, os_version) = os_info();
    let mut props = json!({
        "isDebug": cfg!(debug_assertions),
        "osName": truncate(&os_name, 30),
        "osVersion": truncate(&os_version, 100),
        "deviceModel": std::env::consts::ARCH,
        "appVersion": env!("CARGO_PKG_VERSION"),
        "sdkVersion": SDK_VERSION,
    });
    if let Some(locale) = locale() {
        props["locale"] = locale.into();
    }
    props
}

fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// Distro name and version on Linux (`Ubuntu`, `22.04`), else the OS and its version.
fn os_info() -> (String, String) {
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/etc/os-release")
            .or_else(|_| std::fs::read_to_string("/usr/lib/os-release"))
            .unwrap_or_default();
        let field = |key: &str| {
            text.lines()
                .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
                .map(|v| v.trim().trim_matches('"').to_string())
                .filter(|v| !v.is_empty())
        };
        (
            field("NAME").unwrap_or_else(|| "Linux".into()),
            field("VERSION_ID").unwrap_or_default(),
        )
    }
    #[cfg(target_os = "macos")]
    {
        let version = std::process::Command::new("sw_vers")
            .arg("-productVersion")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        ("macOS".into(), version)
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // "Microsoft Windows [Version 10.0.22631.4460]"
        let version = std::process::Command::new("cmd")
            .args(["/C", "ver"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()
            .and_then(|o| {
                let out = String::from_utf8_lossy(&o.stdout).to_string();
                let start = out.find("Version ")? + "Version ".len();
                let end = out[start..].find(']')? + start;
                Some(out[start..end].trim().to_string())
            })
            .unwrap_or_default();
        ("Windows".into(), version)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        (std::env::consts::OS.to_string(), String::new())
    }
}

/// `en-US` from `LANG`-style variables (or the macOS AppleLocale setting).
fn locale() -> Option<String> {
    let raw = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.trim().is_empty()));
    #[cfg(target_os = "macos")]
    let raw = raw.or_else(|| {
        std::process::Command::new("defaults")
            .args(["read", "-g", "AppleLocale"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    });
    normalize_locale(&raw?)
}

fn normalize_locale(raw: &str) -> Option<String> {
    let tag = raw.split(['.', '@']).next()?.trim().replace('_', "-");
    if tag.is_empty() || tag == "C" || tag == "POSIX" || tag.len() > 10 {
        return None;
    }
    Some(tag)
}

/// Aptabase's session id format: epoch seconds followed by 8 random digits.
fn new_session_id() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut h = RandomState::new().build_hasher();
    h.write_u128(SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    h.write_u32(std::process::id());
    format!("{secs}{:08}", h.finish() % 100_000_000)
}

fn iso8601_now() -> String {
    let d = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    iso8601(d.as_secs() as i64, d.subsec_millis())
}

/// UTC timestamp (`2026-12-08T14:03:09.120Z`) from Unix seconds.
fn iso8601(secs: i64, millis: u32) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_available_under_test() {
        assert!(!available());
    }

    #[test]
    fn formats_utc_timestamps() {
        assert_eq!(iso8601(0, 0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso8601(951_782_400, 5), "2000-02-29T00:00:00.005Z");
        assert_eq!(iso8601(1_796_738_589, 120), "2026-12-08T14:03:09.120Z");
    }

    #[test]
    fn session_id_is_epoch_seconds_and_eight_digits() {
        let id = new_session_id();
        assert!(id.bytes().all(|b| b.is_ascii_digit()), "{id}");
        let secs: u64 = id[..id.len() - 8].parse().unwrap();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        assert!(now.abs_diff(secs) < 5);
    }

    #[test]
    fn normalizes_posix_locales() {
        assert_eq!(normalize_locale("en_US.UTF-8").as_deref(), Some("en-US"));
        assert_eq!(normalize_locale("pt_BR@euro").as_deref(), Some("pt-BR"));
        assert_eq!(normalize_locale("de").as_deref(), Some("de"));
        assert_eq!(normalize_locale("C.UTF-8"), None);
        assert_eq!(normalize_locale("POSIX"), None);
    }
}
