//! Saved logs: a size-capped copy of the tracing output in the app data dir,
//! shown by the applications' Logs pages. stderr (desktop) and logcat (Android)
//! stay the primary sinks; this file is an extra, best-effort one.
//!
//! Layout: `<app data dir>/logs/<log_name>.log` plus one rotated `.log.1`, each
//! capped at 2 MB. Rotation renames the full file over the old `.1`.
//!
//! Writes never touch the disk per event: events append to an in-memory
//! buffer behind a mutex, which goes to the file once it grows past
//! 16 KB, on a warning or error, or from a background flusher every
//! two seconds. Nothing is fsynced. Any write failure (read-only dir,
//! full disk) disables the file for the rest of the session; the app keeps
//! running and keeps logging to stderr/logcat.
//!
//! [`init`](crate::init) installs the layer before the data dir is known (on
//! Android `android_main` sets the files dir afterwards), so events before
//! [`start`] wait in a bounded buffer and land after the session header.
use crate::Product;
use std::borrow::Cow;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, Once};
use std::time::Duration;
use tracing::{Level, Metadata};
use tracing_subscriber::fmt::MakeWriter;

/// Size cap of each of the two files.
const FILE_CAP: u64 = 2 * 1024 * 1024;
/// Events kept in memory before [`start`] opens the file; later ones drop.
const PENDING_CAP: usize = 256 * 1024;
/// Buffered bytes that trigger a write without waiting for the flusher.
const FLUSH_BYTES: usize = 16 * 1024;
const FLUSH_INTERVAL: Duration = Duration::from_secs(2);

fn log_name() -> &'static str {
    crate::product().map_or("nova", |product| product.log_name)
}

fn file_name() -> String {
    format!("{}.log", log_name())
}

fn rotated_name() -> String {
    format!("{}.log.1", log_name())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    /// Before [`start`]: buffer up to [`PENDING_CAP`].
    Pending,
    Open,
    /// Opening or writing failed; drop everything.
    Disabled,
}

struct Sink {
    state: State,
    buf: Vec<u8>,
    dir: Option<PathBuf>,
    file: Option<File>,
    /// Bytes already in the current file.
    written: u64,
}

static SINK: Mutex<Sink> = Mutex::new(Sink {
    state: State::Pending,
    buf: Vec::new(),
    dir: None,
    file: None,
    written: 0,
});

fn sink() -> MutexGuard<'static, Sink> {
    // A panic while holding the lock must not take logging down with it.
    SINK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The log folder: `<app data dir>/logs`.
pub fn dir() -> PathBuf {
    crate::product()
        // Nothing is ever written there: `start` needs a product.
        .map_or_else(std::env::temp_dir, |product| (product.data_dir)())
        .join("logs")
}

/// The current log file.
pub fn path() -> PathBuf {
    dir().join(file_name())
}

/// Directives for the file layer: info and above by default (with the
/// chattiest networking dependencies held to warnings), then `RUST_LOG`, so
/// its targets and debug filters apply here as well. A bare level in
/// `RUST_LOG` replaces the `info` default.
pub(crate) fn directives(rust_log: Option<&str>) -> String {
    let base = "info,iroh=warn,iroh_relay=warn,iroh_quinn=warn,iroh_quinn_proto=warn,\
                quinn=warn,quinn_proto=warn,netwatch=warn,portmapper=warn,\
                swarm_discovery=warn,librqbit_dht=warn,hickory_proto=warn,\
                hickory_resolver=warn";
    match rust_log.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => format!("{base},{value}"),
        None => base.into(),
    }
}

/// Open the file for this session: write the session header, then the
/// events buffered since process start. Idempotent; called once the app
/// data dir is known (foreground start and Android's job-only start). Does
/// nothing before [`init`](crate::init).
pub fn start() {
    let Some(product) = crate::product() else {
        return;
    };
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let dir = dir();
        {
            let mut sink = sink();
            let pending = std::mem::take(&mut sink.buf);
            sink.dir = Some(dir.clone());
            match open_current(&dir) {
                Ok((file, len)) => {
                    sink.file = Some(file);
                    sink.written = len;
                    sink.state = State::Open;
                    sink.buf
                        .extend_from_slice(session_header(product).as_bytes());
                    sink.buf.extend_from_slice(&pending);
                    sink.flush_locked();
                }
                Err(error) => {
                    sink.state = State::Disabled;
                    // Not tracing (it would re-enter the sink) and not fd 2
                    // directly: see `console_line`.
                    console_line(&format!(
                        "{}: log file unavailable in {}: {error}",
                        product.log_name,
                        dir.display()
                    ));
                    return;
                }
            }
        }
        // eprintln! and native libraries write to fd 2, not to tracing.
        stderr::capture();
        // Quiet stretches still reach the file within a couple of seconds.
        let _ = crate::thread("log-flush").spawn(|| {
            loop {
                std::thread::sleep(FLUSH_INTERVAL);
                let mut sink = sink();
                if sink.state == State::Disabled {
                    return;
                }
                sink.flush_locked();
            }
        });
    });
}

/// Write buffered events now (before reading the file back).
pub fn flush() {
    sink().flush_locked();
}

/// The last `max_lines` lines of the saved log, oldest first, reaching into
/// the rotated file when the current one is shorter. Blocking file I/O: call
/// from a worker.
pub fn tail(max_lines: usize) -> io::Result<String> {
    flush();
    let dir = dir();
    // Each file holds at most FILE_CAP bytes, so reading the tail of both
    // is bounded; 512 KiB per file covers 500 typical lines.
    let current = read_tail(&dir.join(file_name()), 512 * 1024)?;
    let mut lines: Vec<&str> = current.lines().collect();
    let rotated;
    if lines.len() < max_lines {
        rotated = read_tail(&dir.join(rotated_name()), 512 * 1024).unwrap_or_default();
        let mut older: Vec<&str> = rotated.lines().collect();
        older.append(&mut lines);
        lines = older;
    }
    let start = lines.len().saturating_sub(max_lines);
    Ok(lines[start..].join("\n"))
}

/// The whole saved log, oldest first: the rotated file, then the current one
/// (at most about 4 MB). Blocking file I/O: call from a worker.
pub fn whole() -> io::Result<String> {
    flush();
    let dir = dir();
    let mut log = read_tail(&dir.join(rotated_name()), FILE_CAP * 2).unwrap_or_default();
    if !log.is_empty() && !log.ends_with('\n') {
        log.push('\n');
    }
    log.push_str(&read_tail(&dir.join(file_name()), FILE_CAP * 2)?);
    Ok(log)
}

/// Delete both files and start an empty log.
pub fn clear() -> io::Result<()> {
    let mut sink = sink();
    sink.buf.clear();
    sink.file = None;
    sink.written = 0;
    let dir = sink.dir.clone().unwrap_or_else(dir);
    if let Err(error) = fs::remove_file(dir.join(rotated_name()))
        && error.kind() != io::ErrorKind::NotFound
    {
        return Err(error);
    }
    fs::create_dir_all(&dir)?;
    let file = File::create(dir.join(file_name()))?;
    if sink.state == State::Open {
        sink.file = Some(file);
    }
    Ok(())
}

/// The tracing writer for the file layer (see [`init`](crate::init)).
pub(crate) struct LogFile;

pub(crate) struct Event {
    urgent: bool,
    bytes: Vec<u8>,
}

impl<'a> MakeWriter<'a> for LogFile {
    type Writer = Event;
    fn make_writer(&'a self) -> Event {
        Event {
            urgent: false,
            bytes: Vec::new(),
        }
    }
    fn make_writer_for(&'a self, metadata: &Metadata<'_>) -> Event {
        Event {
            urgent: *metadata.level() <= Level::WARN,
            bytes: Vec::new(),
        }
    }
}

impl Write for Event {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        if !self.bytes.is_empty() {
            append(&String::from_utf8_lossy(&self.bytes), self.urgent);
        }
    }
}

/// Redact `text` (one or more whole lines) and buffer it for the file.
/// `urgent` writes it out at once.
fn append(text: &str, urgent: bool) {
    let text = redact(text);
    let mut sink = sink();
    match sink.state {
        State::Disabled => {}
        State::Pending => {
            if sink.buf.len() + text.len() <= PENDING_CAP {
                sink.buf.extend_from_slice(text.as_bytes());
            }
        }
        State::Open => {
            sink.buf.extend_from_slice(text.as_bytes());
            // Warnings and errors go out at once: they are what a
            // shared log is for, and the process may be about to die.
            if urgent || sink.buf.len() >= FLUSH_BYTES {
                sink.flush_locked();
            }
        }
    }
}

impl Sink {
    fn flush_locked(&mut self) {
        if self.state != State::Open || self.buf.is_empty() {
            return;
        }
        if self.written > 0
            && self.written + self.buf.len() as u64 > FILE_CAP
            && let Err(error) = self.rotate()
        {
            self.disable(&error);
            return;
        }
        if self.file.is_none() {
            // A failed `clear` left no file: reopen lazily.
            match self.dir.as_deref().map(open_current) {
                Some(Ok((file, len))) => {
                    self.file = Some(file);
                    self.written = len;
                }
                Some(Err(error)) => return self.disable(&error),
                None => return,
            }
        }
        let Some(file) = self.file.as_mut() else {
            return;
        };
        match file.write_all(&self.buf) {
            Ok(()) => self.written += self.buf.len() as u64,
            Err(error) => return self.disable(&error),
        }
        self.buf.clear();
    }

    fn rotate(&mut self) -> io::Result<()> {
        let Some(dir) = self.dir.clone() else {
            return Ok(());
        };
        self.file = None;
        let rotated = dir.join(rotated_name());
        // Windows cannot rename over an existing file.
        let _ = fs::remove_file(&rotated);
        fs::rename(dir.join(file_name()), &rotated)?;
        let (file, len) = open_current(&dir)?;
        self.file = Some(file);
        self.written = len;
        Ok(())
    }

    fn disable(&mut self, error: &io::Error) {
        self.state = State::Disabled;
        self.file = None;
        self.buf = Vec::new();
        // Called with the sink locked: fd 2 may be the capture pipe, whose
        // reader waits for this lock, so never write there.
        console_line(&format!("{}: log file disabled: {error}", log_name()));
    }
}

fn open_current(dir: &Path) -> io::Result<(File, u64)> {
    fs::create_dir_all(dir)?;
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(file_name()))?;
    let len = file.metadata().map(|meta| meta.len()).unwrap_or(0);
    Ok((file, len))
}

/// Up to the last `limit` bytes of `path`, starting at a line boundary.
fn read_tail(path: &Path, limit: u64) -> io::Result<String> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
        Err(error) => return Err(error),
    };
    let len = file.metadata()?.len();
    let skip = len.saturating_sub(limit);
    file.seek(SeekFrom::Start(skip))?;
    let mut bytes = Vec::with_capacity((len - skip) as usize);
    file.read_to_end(&mut bytes)?;
    if skip > 0 {
        // Drop the partial first line.
        let cut = bytes.iter().position(|&b| b == b'\n').map_or(0, |i| i + 1);
        bytes.drain(..cut);
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn session_header(product: &Product) -> String {
    format!(
        "==== {} {} · {}/{} · {} ====\n",
        product.name,
        product.version,
        std::env::consts::OS,
        std::env::consts::ARCH,
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S %:z"),
    )
}

/// Strip what could carry credentials from URLs before they reach a file the
/// user may share: user info, query strings and fragments, and path segments
/// that look like addon configuration (Stremio addons keep API keys in the
/// path, e.g. `/realdebrid=KEY/manifest.json` or a long base64 blob). Also
/// masks `Bearer` tokens.
pub(crate) fn redact(text: &str) -> Cow<'_, str> {
    if !text.contains("://") && !text.contains("Bearer ") {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = next_url(rest) {
        out.push_str(&rest[..start]);
        let url = &rest[start..];
        let end = url
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '`'))
            .unwrap_or(url.len());
        // Trailing punctuation belongs to the sentence, not the URL.
        let trimmed = url[..end].trim_end_matches(['.', ',', ';', ':', ')', ']', '}']);
        redact_url(trimmed, &mut out);
        rest = &url[trimmed.len()..];
    }
    out.push_str(rest);
    redact_bearer(&mut out);
    Cow::Owned(out)
}

/// Byte offset of the next `scheme://` in `text`, including the scheme.
fn next_url(text: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(found) = text[from..].find("://") {
        let at = from + found;
        let scheme_start = text[..at]
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))
            .map_or(0, |i| i + 1);
        if scheme_start < at {
            return Some(scheme_start);
        }
        from = at + 3;
    }
    None
}

fn redact_url(url: &str, out: &mut String) {
    let Some(scheme_end) = url.find("://") else {
        out.push_str(url);
        return;
    };
    let (scheme, after) = url.split_at(scheme_end + 3);
    out.push_str(scheme);
    let authority_end = after.find(['/', '?', '#']).unwrap_or(after.len());
    let authority = &after[..authority_end];
    // `user:password@host` keeps only the host.
    out.push_str(
        authority
            .rsplit_once('@')
            .map_or(authority, |(_, host)| host),
    );
    let rest = &after[authority_end..];
    let path_end = rest.find(['?', '#']).unwrap_or(rest.len());
    for (i, segment) in rest[..path_end].split('/').enumerate() {
        if i > 0 {
            out.push('/');
        }
        if secret_segment(segment) {
            out.push_str("[redacted]");
        } else {
            out.push_str(segment);
        }
    }
    if path_end < rest.len() {
        out.push_str(if rest[path_end..].starts_with('?') {
            "?[redacted]"
        } else {
            "#[redacted]"
        });
    }
}

fn secret_segment(segment: &str) -> bool {
    segment.len() >= 24
        || segment.contains('=')
        || segment.contains('|')
        || segment.contains("%7B")
        || segment.contains("%7b")
        || segment.contains('{')
}

fn redact_bearer(text: &mut String) {
    let mut from = 0;
    while let Some(found) = text[from..].find("Bearer ") {
        let start = from + found + "Bearer ".len();
        let end = text[start..]
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ','))
            .map_or(text.len(), |i| start + i);
        text.replace_range(start..end, "[redacted]");
        from = start + "[redacted]".len();
    }
}

/// The tracing console writer on desktop (see [`init`](crate::init)): the
/// process's original stderr. Once fd 2 is captured that is the saved copy,
/// so console events never loop back into the file (it has its own layer).
/// Android's console is logcat instead.
#[cfg(not(target_os = "android"))]
pub(crate) struct Console;

#[cfg(not(target_os = "android"))]
pub(crate) struct ConsoleWriter;

#[cfg(not(target_os = "android"))]
impl<'a> MakeWriter<'a> for Console {
    type Writer = ConsoleWriter;
    fn make_writer(&'a self) -> ConsoleWriter {
        ConsoleWriter
    }
}

#[cfg(not(target_os = "android"))]
impl Write for ConsoleWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        stderr::write_original(bytes)?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// One diagnostic line from the sink itself, straight to the original stderr.
fn console_line(message: &str) {
    let _ = stderr::write_original(format!("{message}\n").as_bytes());
}

/// A captured stderr line as a log line: a UTC time like tracing's, `STDERR`
/// where tracing puts the level, the text and a newline.
fn stderr_line(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    format!(
        "{} STDERR {}\n",
        // tracing's own UTC format: `2026-12-15T19:40:00.123456Z`.
        chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.6fZ"),
        text.trim_end_matches('\r')
    )
}

/// Captured lines longer than this are cut.
const LINE_CAP: usize = 8 * 1024;

/// Bytes read from the capture pipe: passed through to the original stderr,
/// then split into lines for the file. A panic message is written out at
/// once (the process may be ending).
struct LineSplitter {
    line: Vec<u8>,
}

impl LineSplitter {
    fn feed(&mut self, bytes: &[u8]) {
        let _ = stderr::write_original(bytes);
        for &byte in bytes {
            if byte == b'\n' {
                self.emit();
            } else if self.line.len() < LINE_CAP {
                self.line.push(byte);
            }
        }
    }
    fn emit(&mut self) {
        if !self.line.is_empty() {
            let urgent = self.line.windows(8).any(|w| w == b"panicked");
            append(&stderr_line(&self.line), urgent);
            self.line.clear();
        }
    }
}

/// Unix and Android: fd 2 goes through a pipe whose reader thread passes
/// everything to the original stderr (on Android that is /dev/null, as
/// before) and copies each line into the saved log. Any setup failure
/// leaves stderr untouched.
#[cfg(unix)]
mod stderr {
    use std::fs::File;
    use std::io::{self, Read, Write};
    use std::mem::ManuallyDrop;
    use std::os::fd::FromRawFd;
    use std::sync::atomic::{AtomicI32, Ordering};

    /// The saved original fd 2 once captured, else -1.
    static ORIGINAL: AtomicI32 = AtomicI32::new(-1);

    pub(super) fn write_original(bytes: &[u8]) -> io::Result<()> {
        let fd = ORIGINAL.load(Ordering::Acquire);
        if fd < 0 {
            return io::stderr().write_all(bytes);
        }
        // SAFETY: a published fd is never closed; ManuallyDrop keeps this
        // borrow from closing it.
        let mut file = ManuallyDrop::new(unsafe { File::from_raw_fd(fd) });
        file.write_all(bytes)
    }

    pub(super) fn capture() {
        // SAFETY: plain fd syscalls on fds this function owns. fd 2 is
        // replaced (atomically, by dup2) only once the reader and the saved
        // original exist, so no write is lost or sent to a closed fd.
        unsafe {
            let mut fds: [libc::c_int; 2] = [0; 2];
            if libc::pipe(fds.as_mut_ptr()) != 0 {
                return;
            }
            let (read_end, write_end) = (fds[0], fds[1]);
            let original = libc::dup(2);
            if original < 0 {
                libc::close(read_end);
                libc::close(write_end);
                return;
            }
            // Child processes (xdg-open, wl-copy) inherit fd 2 by design,
            // but not the reader or the saved original.
            libc::fcntl(read_end, libc::F_SETFD, libc::FD_CLOEXEC);
            libc::fcntl(original, libc::F_SETFD, libc::FD_CLOEXEC);
            let reader = crate::thread("stderr").spawn(move || read_loop(read_end, original));
            if reader.is_err() {
                libc::close(read_end);
                libc::close(write_end);
                libc::close(original);
                return;
            }
            ORIGINAL.store(original, Ordering::Release);
            // On failure fd 2 is unchanged; closing the write end below
            // gives the reader EOF and it exits.
            libc::dup2(write_end, 2);
            libc::close(write_end);
        }
    }

    fn read_loop(read_end: libc::c_int, original: libc::c_int) {
        // SAFETY: the reader owns the pipe's read end.
        let mut pipe = unsafe { File::from_raw_fd(read_end) };
        let mut splitter = super::LineSplitter { line: Vec::new() };
        let mut buf = [0u8; 8192];
        loop {
            match pipe.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => splitter.feed(&buf[..n]),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        splitter.emit();
        // Without a reader, writes to fd 2 would fail (or raise SIGPIPE
        // where it is not ignored, as in Android's process): hand fd 2 back.
        // SAFETY: `original` stays open; dup2 is atomic.
        unsafe {
            libc::dup2(original, 2);
        }
    }
}

/// Windows: the same through `CreatePipe` + `SetStdHandle`. Rust's std looks
/// the stderr handle up on every write, so `eprintln!` follows the switch;
/// the C runtime's fd 2 (native libraries such as mpv) is not redirected.
/// GUI-subsystem builds have no original stderr: lines go to the file only.
#[cfg(windows)]
mod stderr {
    use std::ffi::c_void;
    use std::fs::File;
    use std::io::{self, Read, Write};
    use std::mem::ManuallyDrop;
    use std::os::windows::io::FromRawHandle;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

    type Handle = *mut c_void;
    /// `STD_ERROR_HANDLE`, `(DWORD)-12`.
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;
    const INVALID_HANDLE_VALUE: isize = -1;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreatePipe(
            read: *mut Handle,
            write: *mut Handle,
            attributes: *const c_void,
            size: u32,
        ) -> i32;
        fn GetStdHandle(id: u32) -> Handle;
        fn SetStdHandle(id: u32, handle: Handle) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
    }

    static CAPTURED: AtomicBool = AtomicBool::new(false);
    /// The original stderr handle (0 or -1 when there was none).
    static ORIGINAL: AtomicIsize = AtomicIsize::new(0);

    pub(super) fn write_original(bytes: &[u8]) -> io::Result<()> {
        if !CAPTURED.load(Ordering::Acquire) {
            return io::stderr().write_all(bytes);
        }
        let handle = ORIGINAL.load(Ordering::Acquire);
        if handle == 0 || handle == INVALID_HANDLE_VALUE {
            // No console; std's stderr would be the pipe itself.
            return Ok(());
        }
        // SAFETY: the original handle is never closed; ManuallyDrop keeps
        // this borrow from closing it.
        let mut file = ManuallyDrop::new(unsafe { File::from_raw_handle(handle as Handle) });
        file.write_all(bytes)
    }

    pub(super) fn capture() {
        // SAFETY: Win32 calls on handles this function owns; the std handle
        // is switched only after the reader thread exists.
        unsafe {
            let original = GetStdHandle(STD_ERROR_HANDLE) as isize;
            let mut read: Handle = std::ptr::null_mut();
            let mut write: Handle = std::ptr::null_mut();
            if CreatePipe(&mut read, &mut write, std::ptr::null(), 64 * 1024) == 0 {
                return;
            }
            let read_handle = read as isize;
            let reader = crate::thread("stderr").spawn(move || read_loop(read_handle, original));
            if reader.is_err() {
                CloseHandle(read);
                CloseHandle(write);
                return;
            }
            ORIGINAL.store(original, Ordering::Release);
            CAPTURED.store(true, Ordering::Release);
            if SetStdHandle(STD_ERROR_HANDLE, write) == 0 {
                CAPTURED.store(false, Ordering::Release);
                // The reader sees the pipe close and exits.
                CloseHandle(write);
            }
            // On success the write end stays open as the process's stderr.
        }
    }

    fn read_loop(read: isize, original: isize) {
        // SAFETY: the reader owns the pipe's read end.
        let mut pipe = unsafe { File::from_raw_handle(read as Handle) };
        let mut splitter = super::LineSplitter { line: Vec::new() };
        let mut buf = [0u8; 8192];
        loop {
            match pipe.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => splitter.feed(&buf[..n]),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        splitter.emit();
        if CAPTURED.swap(false, Ordering::AcqRel) {
            // SAFETY: restores the handle that was current before capture.
            unsafe {
                SetStdHandle(STD_ERROR_HANDLE, original as Handle);
            }
        }
    }
}

/// Other targets: tracing only.
#[cfg(not(any(unix, windows)))]
mod stderr {
    use std::io::{self, Write};
    pub(super) fn write_original(bytes: &[u8]) -> io::Result<()> {
        io::stderr().write_all(bytes)
    }
    pub(super) fn capture() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_addon_configuration_queries_and_user_info() {
        let line = "fetch failed for url (https://torrentio.strem.fun/realdebrid=ABC123/manifest.json): 500";
        assert_eq!(
            redact(line),
            "fetch failed for url (https://torrentio.strem.fun/[redacted]/manifest.json): 500"
        );
        assert_eq!(
            redact("GET https://user:pw@api.example.com/v1/items?api_key=SECRET#frag done"),
            "GET https://api.example.com/v1/items?[redacted] done"
        );
        assert_eq!(
            redact(
                "see https://addon.example/eyJhbGciOiJIUzI1NiJ9eyJhbGciOiJ/stream/movie/tt1234567.json."
            ),
            "see https://addon.example/[redacted]/stream/movie/tt1234567.json."
        );
    }

    #[test]
    fn leaves_plain_text_and_short_paths_alone() {
        let line = "sync finished: 3 records";
        assert!(matches!(redact(line), Cow::Borrowed(_)));
        assert_eq!(
            redact("open https://v3-cinemeta.strem.io/manifest.json"),
            "open https://v3-cinemeta.strem.io/manifest.json"
        );
    }

    #[test]
    fn stderr_lines_get_a_timestamp_and_lose_carriage_returns() {
        let line = stderr_line(b"nova: clipboard: failed\r");
        assert!(
            line.ends_with(" STDERR nova: clipboard: failed\n"),
            "{line}"
        );
        assert!(line.starts_with("20"), "{line}");
    }

    #[test]
    fn masks_bearer_tokens() {
        assert_eq!(
            redact("header Authorization: Bearer abc.def.ghi, retry"),
            "header Authorization: Bearer [redacted], retry"
        );
    }

    #[test]
    fn file_directives_default_to_info_and_append_rust_log() {
        assert!(directives(None).starts_with("info,"));
        assert!(directives(Some("warn,nova_sync=debug")).ends_with(",warn,nova_sync=debug"));
        assert_eq!(directives(Some("  ")), directives(None));
    }

    #[test]
    fn read_tail_starts_at_a_line_boundary() {
        let dir = std::env::temp_dir().join(format!("nova-log-tail-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("t.log");
        fs::write(&file, "first line\nsecond line\nthird\n").unwrap();
        assert_eq!(read_tail(&file, 10).unwrap(), "third\n");
        assert_eq!(
            read_tail(&file, 1024).unwrap(),
            "first line\nsecond line\nthird\n"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
