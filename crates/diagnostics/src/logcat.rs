//! Android's console: logcat through liblog, and the panic hook that uses it.
use std::ffi::{CStr, CString, c_char, c_int};
use std::io::{self, Write};
use tracing::{Level, Metadata};
use tracing_subscriber::fmt::MakeWriter;

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

pub(crate) const DEBUG: c_int = 3;
const INFO: c_int = 4;
const FATAL: c_int = 7;

fn tag() -> &'static CStr {
    crate::product().map_or(c"Nova", |product| product.logcat_tag)
}

/// Keep each line below logcat's limit, including on UTF-8 text.
pub(crate) fn write_lines(priority: c_int, tag: &CStr, text: &str) {
    for line in text.lines() {
        let mut end = line.len().min(3500);
        while !line.is_char_boundary(end) {
            end -= 1;
        }
        let Ok(line) = CString::new(line[..end].replace('\0', "\\0")) else {
            continue;
        };
        // SAFETY: both strings remain NUL-terminated and live for the
        // synchronous liblog call; no pointer is retained by Android.
        unsafe {
            __android_log_write(priority, tag.as_ptr(), line.as_ptr());
        }
    }
}

pub(crate) struct Logcat;
pub(crate) struct Event {
    priority: c_int,
    bytes: Vec<u8>,
}

impl<'a> MakeWriter<'a> for Logcat {
    type Writer = Event;
    fn make_writer(&'a self) -> Event {
        Event {
            priority: INFO,
            bytes: Vec::new(),
        }
    }
    fn make_writer_for(&'a self, metadata: &Metadata<'_>) -> Event {
        let priority = match *metadata.level() {
            Level::ERROR => 6,
            Level::WARN => 5,
            Level::INFO => INFO,
            Level::DEBUG => DEBUG,
            Level::TRACE => 2,
        };
        Event {
            priority,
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
        // No Activity/stdout redirection is needed in a job-only process.
        write_lines(self.priority, tag(), &String::from_utf8_lossy(&self.bytes));
    }
}

/// Forward every panic to logcat (the product's tag, priority FATAL) before the
/// previous hook runs. Writes straight to liblog rather than through `tracing`,
/// so a panic inside the subscriber or a filtered level cannot hide it. `adb
/// logcat -s <tag>:F` then shows the thread, location and message that preceded
/// a `Fatal signal 6 (SIGABRT)` tombstone.
pub(crate) fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
            .unwrap_or("<non-string payload>");
        let location = info
            .location()
            .map(ToString::to_string)
            .unwrap_or_else(|| "?".into());
        let message = format!(
            "panic in thread '{}' at {location} (pointer width {}): {payload}",
            thread.name().unwrap_or("<unnamed>"),
            usize::BITS,
        );
        write_lines(FATAL, tag(), &message);
        // For About's "why it last closed", if this ends the process.
        crate::last_exit::note_panic(&message);
        previous(info);
    }));
}
