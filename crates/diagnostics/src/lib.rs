//! Diagnostics shared by Nova and Nova Reader.
//!
//! - [`init`]: the process-wide tracing setup (stderr or logcat, plus the saved
//!   log) and, on Android, the panic hook. Kit and leaf crates only emit
//!   events; this is the one place that installs a subscriber.
//! - [`log_file`]: the saved, size-capped log and its credential redaction.
//! - [`last_exit`]: why the app last closed on Android.
//! - [`startup_trace`]: the cold-start timeline.
//! - [`connectivity`]: the "you're offline" probe.
//!
//! An application describes itself once in a [`Product`]. File names, formats
//! and folders are what both applications already have on disk.
//!
//! Order at start: [`startup_trace::begin`] (first line of the entry point),
//! [`init`] (before anything can log or panic), then, once the data folder is
//! known, [`last_exit::begin`] and only after it [`log_file::start`]: on older
//! Android versions the age of the previous log dates the previous death.
use std::ffi::CStr;
use std::path::PathBuf;
use std::sync::OnceLock;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt;
use tracing_subscriber::prelude::*;

pub mod connectivity;
pub mod last_exit;
pub mod log_file;
#[cfg(target_os = "android")]
mod logcat;
pub mod startup_trace;

/// What differs between the applications.
#[derive(Clone, Copy, Debug)]
pub struct Product {
    /// Display name in the saved log's session header, e.g. `Nova Reader`.
    pub name: &'static str,
    /// Version in the same header.
    pub version: &'static str,
    /// File name of the saved log without `.log`, e.g. `nova-reader`; also the
    /// prefix of this crate's own stderr lines.
    pub log_name: &'static str,
    /// Prefix of worker thread names, e.g. `reader`.
    pub thread_prefix: &'static str,
    /// Logcat tag of events and panics (`adb logcat -s NovaReader`).
    pub logcat_tag: &'static CStr,
    /// Logcat tag of the cold-start timeline.
    pub startup_tag: &'static CStr,
    /// Environment variable that turns the timeline on outside Android.
    pub startup_env: &'static str,
    /// The application's data folder: `logs/` goes in it, and the files of
    /// [`last_exit`]. Asked for on demand, so it may depend on what Android
    /// tells the entry point after [`init`].
    pub data_dir: fn() -> PathBuf,
}

/// Console directives without `RUST_LOG`.
const DEFAULT_FILTER: &str = "warn,nova_sync=info";

static PRODUCT: OnceLock<Product> = OnceLock::new();

/// The first product wins; a process is one application.
pub(crate) fn configure(product: &Product) {
    let _ = PRODUCT.set(*product);
}

/// `None` before [`init`] or [`startup_trace::begin`].
pub(crate) fn product() -> Option<&'static Product> {
    PRODUCT.get()
}

pub(crate) fn thread(role: &str) -> std::thread::Builder {
    let prefix = product().map_or("nova", |product| product.thread_prefix);
    std::thread::Builder::new().name(format!("{prefix}-{role}"))
}

fn filter(value: &str) -> EnvFilter {
    // Environment filters are operator configuration, not payload matchers.
    EnvFilter::builder().with_regex(false).parse_lossy(value)
}

/// Install tracing (and the panic hook on Android) for this process. Shared by
/// foreground and Android job-only starts; later calls do nothing.
pub fn init(product: &Product) {
    configure(product);
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        let rust_log = std::env::var("RUST_LOG").ok();
        // The original stderr even after `log_file` captures fd 2, so these
        // events do not reach the file twice.
        #[cfg(not(target_os = "android"))]
        let writer = log_file::Console;
        #[cfg(target_os = "android")]
        let writer = logcat::Logcat;
        // Rust's default panic hook writes to stderr, which Android discards:
        // without this a crashing panic only leaves a bare SIGABRT in logcat.
        #[cfg(target_os = "android")]
        logcat::install_panic_hook();
        let console = fmt::layer()
            .with_ansi(false)
            .with_writer(writer)
            .with_filter(filter(rust_log.as_deref().unwrap_or(DEFAULT_FILTER)));
        // The saved log gets its own filter: info and above plus RUST_LOG's
        // directives. stderr/logcat keep theirs.
        let file = fmt::layer()
            .with_ansi(false)
            .with_writer(log_file::LogFile)
            .with_filter(filter(&log_file::directives(rust_log.as_deref())));
        // Respect an embedding application's existing global subscriber.
        let _ = tracing_subscriber::registry()
            .with(console)
            .with(file)
            .try_init();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{self, Write};
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    struct Buffer(Arc<Mutex<Vec<u8>>>);
    impl Write for Buffer {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn rust_log_filters_sync_events_and_preserves_structured_fields() {
        let bytes = Arc::new(Mutex::new(Vec::new()));
        let writer = Buffer(bytes.clone());
        let subscriber = tracing_subscriber::fmt()
            .with_env_filter(filter("warn,nova_sync=debug"))
            .with_ansi(false)
            .without_time()
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            tracing::debug!(target: "nova_sync", trigger = "explicit", record_count = 3, "sync event");
            tracing::debug!(target: "unrelated", "hidden debug event");
            tracing::trace!(target: "nova_sync", "hidden trace event");
            tracing::warn!(target: "unrelated", "visible warning");
        });
        let output = String::from_utf8(bytes.lock().unwrap().clone()).unwrap();
        assert!(output.contains("trigger=\"explicit\""));
        assert!(output.contains("record_count=3"));
        assert!(output.contains("visible warning"));
        assert!(!output.contains("hidden"));
    }
}
