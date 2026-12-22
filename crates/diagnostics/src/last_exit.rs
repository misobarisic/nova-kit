//! Why the application last closed on Android, for its About page.
//!
//! Android 11 and later keep a reason for every process death
//! (`ActivityManager.getHistoricalProcessExitReasons`). Older versions say
//! nothing, so a small `session.json` exists only while the app is in front (or
//! playing in picture-in-picture): finding one at the next start means the
//! process died there. Either way the finding goes to `last-exit.json`, with
//! the panic message when one was written just before, and into the saved log.
//!
//! About shows it for three days only. Device-local, never synced. On other
//! systems nothing is recorded and [`entry`] stays empty, so callers need no
//! platform check.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, Once, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How long About keeps mentioning a death.
const RECENT: Duration = Duration::from_secs(3 * 24 * 60 * 60);
/// A panic this close to the death is taken as its message.
const PANIC_WINDOW_MS: u64 = 15_000;

const SESSION_FILE: &str = "session.json";
const PANIC_FILE: &str = "last-panic.json";
const EXIT_FILE: &str = "last-exit.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Cause {
    /// A crash in the app or in a library it uses.
    Crash,
    /// Android stopped it for not responding.
    NotResponding,
    /// Android took the memory back.
    Memory,
    /// Android killed it without naming memory.
    Killed,
    /// Died in front on a version that keeps no reason.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct LastExit {
    /// Unix milliseconds.
    at: u64,
    cause: Cause,
    /// Untranslated facts for a report ("signal 11 · 412 MB in use").
    #[serde(default)]
    detail: String,
    /// The panic written just before, if any.
    #[serde(default)]
    error: String,
}

/// Present on disk only while the app is in front.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Session {
    /// Unix milliseconds at the last return to the front.
    at: u64,
    /// Milliseconds since the device booted, at the same moment.
    uptime: u64,
    #[serde(default)]
    low_memory: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Panic {
    at: u64,
    message: String,
}

/// One `ApplicationExitInfo`.
#[cfg(any(target_os = "android", test))]
#[derive(Clone, Debug, Default)]
struct Reported {
    at: u64,
    reason: i32,
    status: i32,
    importance: i32,
    /// Resident memory in KiB.
    rss_kb: u64,
    description: String,
}

#[cfg(any(target_os = "android", test))]
impl Reported {
    /// `None` for the ordinary ends: swiped away, updated, stopped by the
    /// user, or reclaimed while in the background.
    fn into_exit(self) -> Option<LastExit> {
        // RunningAppProcessInfo: foreground 100, foreground service 125,
        // visible (picture-in-picture) 200.
        let in_use = self.importance <= 200;
        let cause = match self.reason {
            // REASON_CRASH, REASON_CRASH_NATIVE, REASON_INITIALIZATION_FAILURE
            4 | 5 | 7 => Cause::Crash,
            // REASON_ANR
            6 => Cause::NotResponding,
            // REASON_LOW_MEMORY
            3 if in_use => Cause::Memory,
            // REASON_SIGNALED, REASON_EXCESSIVE_RESOURCE_USAGE
            2 | 9 if in_use => Cause::Killed,
            _ => return None,
        };
        let mut detail = Vec::new();
        if matches!(self.reason, 2 | 5) && self.status > 0 {
            detail.push(format!("signal {}", self.status));
        }
        if self.rss_kb > 0 {
            detail.push(format!("{} MB in use", self.rss_kb / 1024));
        }
        let description = self.description.trim();
        if !description.is_empty() {
            detail.push(description.chars().take(200).collect());
        }
        Some(LastExit {
            at: self.at,
            cause,
            detail: detail.join(" · "),
            error: String::new(),
        })
    }
}

impl Session {
    /// The device restarted since: wall clock and uptime moved apart. Also
    /// true after a clock change, where the truth is unknown.
    fn rebooted(&self, now: u64, uptime: u64) -> bool {
        let wall = now as i128 - self.at as i128;
        let up = uptime as i128 - self.uptime as i128;
        (wall - up).abs() > 60_000
    }

    /// `last_log`: when the saved log was last written, the closest thing to
    /// a time of death.
    fn into_exit(self, last_log: Option<u64>) -> LastExit {
        LastExit {
            at: last_log.unwrap_or(0).max(self.at),
            cause: if self.low_memory {
                Cause::Memory
            } else {
                Cause::Unknown
            },
            detail: String::new(),
            error: String::new(),
        }
    }
}

/// Add the panic message if it belongs to this death.
fn with_panic(mut exit: LastExit, panic: Option<Panic>) -> LastExit {
    if let Some(panic) = panic
        && panic.at.abs_diff(exit.at) <= PANIC_WINDOW_MS
    {
        exit.error = panic.message;
        if exit.cause == Cause::Unknown {
            exit.cause = Cause::Crash;
        }
    }
    exit
}

fn is_recent(exit: &LastExit, now: u64) -> bool {
    // A clock set back since then must not hide it: treat the future as now.
    now.saturating_sub(exit.at) <= RECENT.as_millis() as u64
}

/// The sentences About needs; the application words and translates them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Text {
    /// "{app} crashed"
    Crashed,
    /// "{app} stopped responding"
    NotResponding,
    /// "The device ran low on memory"
    LowMemory,
    /// "Android closed {app}"
    Killed,
    /// "{app} closed unexpectedly"
    Unknown,
    /// How long ago it happened, in seconds.
    Ago(u64),
}

/// What About shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub title: String,
    /// One fact per line: when, Android's details, the panic message.
    pub detail: String,
}

impl LastExit {
    fn entry(self, now: u64, text: impl Fn(Text) -> String) -> Entry {
        let title = match self.cause {
            Cause::Crash => Text::Crashed,
            Cause::NotResponding => Text::NotResponding,
            Cause::Memory => Text::LowMemory,
            Cause::Killed => Text::Killed,
            Cause::Unknown => Text::Unknown,
        };
        let mut lines = vec![text(Text::Ago(now.saturating_sub(self.at) / 1000))];
        lines.extend(
            [self.detail, self.error]
                .into_iter()
                .filter(|line| !line.is_empty()),
        );
        Entry {
            title: text(title),
            detail: lines.join("\n"),
        }
    }
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn write<T: Serialize>(path: &Path, value: &T) {
    if let Ok(bytes) = serde_json::to_vec(value) {
        let _ = std::fs::write(path, bytes);
    }
}

fn millis(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn lock<T>(mutex: &'static Mutex<T>) -> MutexGuard<'static, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Set by [`begin`]: the panic hook writes here directly, since an abort right
/// after it loses the buffered log.
static DIR: OnceLock<PathBuf> = OnceLock::new();
/// This process's marker while in front; only on versions without reasons.
static SESSION: Mutex<Option<Session>> = Mutex::new(None);
static MARKERS: OnceLock<bool> = OnceLock::new();
static LAST: Mutex<Option<LastExit>> = Mutex::new(None);

/// Settle how the previous process ended. Runs once per process, after the app
/// context is retained (`nova_android::context`) and before
/// [`log_file::start`](crate::log_file::start) reopens the saved log (its last
/// write dates the death on old Android versions).
pub fn begin() {
    if !cfg!(target_os = "android") {
        return;
    }
    let Some(product) = crate::product() else {
        return;
    };
    static BEGIN: Once = Once::new();
    BEGIN.call_once(|| {
        let dir = DIR.get_or_init(product.data_dir);
        let marker = dir.join(SESSION_FILE);
        let session: Option<Session> = read(&marker);
        let _ = std::fs::remove_file(&marker);
        // 30 is Android 11; 0 means the version is unknown.
        let sdk = platform::sdk();
        let _ = MARKERS.set((1..30).contains(&sdk));
        if sdk >= 30 {
            // A binder call that can take a moment; nothing waits for it.
            let _ = crate::thread("last-exit").spawn(|| {
                let exit = settle(dir, platform::reported());
                *lock(&LAST) = exit;
            });
            return;
        }
        let last_log = std::fs::metadata(crate::log_file::path())
            .and_then(|meta| meta.modified())
            .ok()
            .map(millis);
        let now = millis(SystemTime::now());
        let found = session
            .filter(|session| platform::uptime().is_some_and(|up| !session.rebooted(now, up)))
            .map(|session| session.into_exit(last_log));
        *lock(&LAST) = settle(dir, found);
    });
}

/// Keep a newly found death, or the one already on file.
fn settle(dir: &Path, found: Option<LastExit>) -> Option<LastExit> {
    let saved: Option<LastExit> = read(&dir.join(EXIT_FILE));
    match (found, saved) {
        // Android lists the same death at every start; the saved copy still
        // has its panic message.
        (Some(found), Some(saved)) if found.at == saved.at => Some(saved),
        (Some(found), _) => {
            let exit = with_panic(found, read(&dir.join(PANIC_FILE)));
            write(&dir.join(EXIT_FILE), &exit);
            tracing::warn!(
                cause = ?exit.cause,
                at = exit.at,
                detail = %exit.detail,
                error = %exit.error,
                "the previous session ended unexpectedly"
            );
            Some(exit)
        }
        (None, saved) => saved,
    }
}

/// The app came to the front, or left it for good (not into
/// picture-in-picture, where it is still playing).
pub fn in_front(front: bool) {
    if MARKERS.get() != Some(&true) {
        return;
    }
    let Some(dir) = DIR.get() else { return };
    let mut session = lock(&SESSION);
    if !front {
        if session.take().is_some() {
            let _ = std::fs::remove_file(dir.join(SESSION_FILE));
        }
        return;
    }
    let Some(uptime) = platform::uptime() else {
        return;
    };
    let next = Session {
        at: millis(SystemTime::now()),
        uptime,
        low_memory: false,
    };
    write(&dir.join(SESSION_FILE), &next);
    *session = Some(next);
}

/// Android warned that the whole device is short of memory.
pub fn low_memory() {
    tracing::warn!("Android reports low memory");
    if let (Some(session), Some(dir)) = (lock(&SESSION).as_mut(), DIR.get())
        && !session.low_memory
    {
        session.low_memory = true;
        write(&dir.join(SESSION_FILE), session);
    }
}

/// Remember a panic message for the next start. [`init`](crate::init)'s panic
/// hook calls it on Android; nothing is written before [`begin`].
pub fn note_panic(message: &str) {
    static WRITTEN: Mutex<u64> = Mutex::new(0);
    let Some(dir) = DIR.get() else { return };
    // Never block or panic inside the hook.
    let Ok(mut written) = WRITTEN.try_lock() else {
        return;
    };
    write_panic(dir, message, millis(SystemTime::now()), &mut written);
}

/// The first message wins: the panics that follow it within seconds are its
/// consequences.
fn write_panic(dir: &Path, message: &str, at: u64, written: &mut u64) {
    if *written != 0 && at.abs_diff(*written) < PANIC_WINDOW_MS {
        return;
    }
    *written = at;
    let panic = Panic {
        at,
        message: message.chars().take(600).collect(),
    };
    write(&dir.join(PANIC_FILE), &panic);
}

/// About's entry, or `None` once the death is no longer recent.
pub fn entry(text: impl Fn(Text) -> String) -> Option<Entry> {
    let now = millis(SystemTime::now());
    lock(&LAST)
        .clone()
        .filter(|exit| is_recent(exit, now))
        .map(|exit| exit.entry(now, text))
}

/// What only Android knows.
#[cfg(target_os = "android")]
mod platform {
    use super::Reported;
    use jni::objects::{JObject, JString, JValue};
    use nova_android::context::with_app_context;

    pub(super) fn sdk() -> i32 {
        with_app_context(|env, _| {
            env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?
                .i()
        })
        .unwrap_or(0)
    }

    /// Milliseconds since the device booted.
    pub(super) fn uptime() -> Option<u64> {
        with_app_context(|env, _| {
            env.call_static_method("android/os/SystemClock", "elapsedRealtime", "()J", &[])?
                .j()
        })
        .map(|ms| ms.max(0) as u64)
    }

    /// The newest unexpected death Android has on record.
    pub(super) fn reported() -> Option<super::LastExit> {
        with_app_context(|env, raw| {
            // SAFETY: the retained application context outlives the call.
            let context = unsafe { JObject::from_raw(raw) };
            let name = env.new_string("activity")?;
            let manager = env
                .call_method(
                    &context,
                    "getSystemService",
                    "(Ljava/lang/String;)Ljava/lang/Object;",
                    &[JValue::Object(&name)],
                )?
                .l()?;
            let list = env
                .call_method(
                    &manager,
                    "getHistoricalProcessExitReasons",
                    "(Ljava/lang/String;II)Ljava/util/List;",
                    &[
                        JValue::Object(&JObject::null()),
                        JValue::Int(0),
                        JValue::Int(8),
                    ],
                )?
                .l()?;
            let count = env.call_method(&list, "size", "()I", &[])?.i()?;
            // Newest first.
            for index in 0..count {
                let info = env
                    .call_method(&list, "get", "(I)Ljava/lang/Object;", &[JValue::Int(index)])?
                    .l()?;
                let description = env
                    .call_method(&info, "getDescription", "()Ljava/lang/String;", &[])?
                    .l()?;
                let description: String = if description.is_null() {
                    String::new()
                } else {
                    env.get_string(&JString::from(description))?.into()
                };
                let report = Reported {
                    at: env
                        .call_method(&info, "getTimestamp", "()J", &[])?
                        .j()?
                        .max(0) as u64,
                    reason: env.call_method(&info, "getReason", "()I", &[])?.i()?,
                    status: env.call_method(&info, "getStatus", "()I", &[])?.i()?,
                    importance: env.call_method(&info, "getImportance", "()I", &[])?.i()?,
                    rss_kb: env.call_method(&info, "getRss", "()J", &[])?.j()?.max(0) as u64,
                    description,
                };
                if let Some(exit) = report.into_exit() {
                    return Ok(Some(exit));
                }
            }
            Ok(None)
        })
        .flatten()
    }
}

#[cfg(not(target_os = "android"))]
mod platform {
    pub(super) fn sdk() -> i32 {
        0
    }
    pub(super) fn uptime() -> Option<u64> {
        None
    }
    pub(super) fn reported() -> Option<super::LastExit> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(reason: i32, importance: i32) -> Option<Cause> {
        Reported {
            reason,
            importance,
            ..Reported::default()
        }
        .into_exit()
        .map(|exit| exit.cause)
    }

    #[test]
    fn only_unexpected_deaths_are_kept() {
        // Crashes and hangs count wherever they happen.
        assert_eq!(report(4, 400), Some(Cause::Crash));
        assert_eq!(report(5, 100), Some(Cause::Crash));
        assert_eq!(report(6, 100), Some(Cause::NotResponding));
        // A kill counts in front, not while the app sits in the background.
        assert_eq!(report(3, 100), Some(Cause::Memory));
        assert_eq!(report(2, 200), Some(Cause::Killed));
        assert_eq!(report(3, 400), None);
        assert_eq!(report(2, 400), None);
        // Exit, user stop, swipe, app update.
        for reason in [1, 10, 11, 16] {
            assert_eq!(report(reason, 100), None);
        }
    }

    #[test]
    fn details_name_the_signal_and_memory() {
        let exit = Reported {
            reason: 5,
            status: 11,
            rss_kb: 412 * 1024,
            description: "crash".into(),
            ..Reported::default()
        }
        .into_exit()
        .unwrap();
        assert_eq!(exit.detail, "signal 11 · 412 MB in use · crash");
    }

    #[test]
    fn a_restarted_device_is_not_a_death() {
        let session = Session {
            at: 1_000_000,
            uptime: 500_000,
            low_memory: false,
        };
        assert!(!session.rebooted(1_600_000, 1_100_000));
        assert!(session.rebooted(1_600_000, 20_000));
        // Booted long ago enough for the uptime to pass the old one.
        assert!(session.rebooted(90_000_000, 600_000));
    }

    #[test]
    fn old_android_dates_the_death_by_the_log_and_names_memory() {
        let session = Session {
            at: 1_000,
            uptime: 0,
            low_memory: false,
        };
        let exit = session.clone().into_exit(Some(9_000));
        assert_eq!((exit.at, exit.cause), (9_000, Cause::Unknown));
        let exit = Session {
            low_memory: true,
            ..session
        }
        .into_exit(None);
        assert_eq!((exit.at, exit.cause), (1_000, Cause::Memory));
    }

    #[test]
    fn only_a_panic_at_the_time_of_death_is_attached() {
        let exit = LastExit {
            at: 100_000,
            cause: Cause::Unknown,
            detail: String::new(),
            error: String::new(),
        };
        let panic = |at| {
            Some(Panic {
                at,
                message: "boom".into(),
            })
        };
        let near = with_panic(exit.clone(), panic(99_000));
        assert_eq!((near.cause, near.error.as_str()), (Cause::Crash, "boom"));
        assert_eq!(with_panic(exit.clone(), panic(10_000)), exit);
        assert_eq!(with_panic(exit.clone(), None), exit);
    }

    #[test]
    fn a_death_is_mentioned_for_three_days() {
        let exit = LastExit {
            at: 1_000,
            cause: Cause::Crash,
            detail: String::new(),
            error: String::new(),
        };
        let day = 24 * 60 * 60 * 1000;
        assert!(is_recent(&exit, 1_000 + 3 * day));
        assert!(!is_recent(&exit, 1_001 + 3 * day));
        // The clock moved back since.
        assert!(is_recent(&exit, 0));
    }

    #[test]
    fn unreadable_files_read_as_nothing() {
        assert_eq!(
            read::<Session>(Path::new("/nonexistent/session.json")),
            None
        );
    }

    fn folder(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("nova-last-exit-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_death_is_settled_once_and_keeps_its_panic_message() {
        let dir = folder("settle");
        let found = |at| LastExit {
            at,
            cause: Cause::Crash,
            detail: "signal 6".into(),
            error: String::new(),
        };
        assert_eq!(settle(&dir, None), None);
        write_panic(&dir, "boom", 100_000, &mut 0);
        let first = settle(&dir, Some(found(101_000))).unwrap();
        assert_eq!(first.error, "boom");
        // A later panic belongs to a later death, not to the one on file.
        write_panic(&dir, "later", 900_000, &mut 0);
        assert_eq!(settle(&dir, Some(found(101_000))), Some(first.clone()));
        // Nothing new: the last one stays.
        assert_eq!(settle(&dir, None), Some(first));
        let second = settle(&dir, Some(found(901_000))).unwrap();
        assert_eq!((second.at, second.error.as_str()), (901_000, "later"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_first_panic_of_a_burst_is_the_one_on_file() {
        let dir = folder("panic");
        let mut written = 0;
        write_panic(&dir, "cause", 50_000, &mut written);
        write_panic(&dir, "consequence", 51_000, &mut written);
        let message = || read::<Panic>(&dir.join(PANIC_FILE)).unwrap().message;
        assert_eq!(message(), "cause");
        write_panic(&dir, "x".repeat(700).as_str(), 90_000, &mut written);
        assert_eq!(message().len(), 600);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Files the applications wrote before this crate existed.
    #[test]
    fn files_written_by_earlier_versions_still_read() {
        let exit: LastExit = serde_json::from_str(
            r#"{"at":7,"cause":"not_responding","detail":"412 MB in use","error":""}"#,
        )
        .unwrap();
        assert_eq!((exit.at, exit.cause), (7, Cause::NotResponding));
        assert_eq!(
            serde_json::to_string(&exit).unwrap(),
            r#"{"at":7,"cause":"not_responding","detail":"412 MB in use","error":""}"#
        );
        let session: Session =
            serde_json::from_str(r#"{"at":1,"uptime":2,"low_memory":true}"#).unwrap();
        assert!(session.low_memory);
        let panic: Panic = serde_json::from_str(r#"{"at":3,"message":"boom"}"#).unwrap();
        assert_eq!((panic.at, panic.message.as_str()), (3, "boom"));
        assert_eq!(
            (SESSION_FILE, PANIC_FILE, EXIT_FILE),
            ("session.json", "last-panic.json", "last-exit.json")
        );
    }

    #[test]
    fn the_entry_lists_age_details_and_panic() {
        let entry = LastExit {
            at: 10_000,
            cause: Cause::Killed,
            detail: "signal 9".into(),
            error: "boom".into(),
        }
        .entry(75_000, |text| format!("{text:?}"));
        assert_eq!(entry.title, "Killed");
        assert_eq!(entry.detail, "Ago(65)\nsignal 9\nboom");
    }

    #[test]
    fn nothing_is_recorded_outside_android() {
        begin();
        in_front(true);
        note_panic("boom");
        assert!(DIR.get().is_none());
        assert_eq!(entry(|_| String::new()), None);
    }
}
