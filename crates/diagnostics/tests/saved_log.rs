//! The saved log end to end, in the one process-wide setup an application has:
//! tracing events, captured stderr, rotation, reading back and clearing.
use nova_diagnostics::{Product, init, log_file, startup_trace};
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn data_dir() -> PathBuf {
    std::env::temp_dir().join(format!("nova-diagnostics-{}", std::process::id()))
}

const PRODUCT: Product = Product {
    name: "Example Reader",
    version: "1.2.3",
    log_name: "example-reader",
    thread_prefix: "example",
    logcat_tag: c"Example",
    startup_tag: c"ExampleStartup",
    startup_env: "NOVA_DIAGNOSTICS_TEST_STARTUP_TRACE",
    data_dir,
};

fn wait_for(text: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let log = log_file::whole().unwrap();
        if log.contains(text) {
            return log;
        }
        assert!(Instant::now() < deadline, "{text:?} is not in the log");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn events_and_stderr_reach_a_rotating_file() {
    let _ = std::fs::remove_dir_all(data_dir());
    startup_trace::begin(&PRODUCT, "main");
    assert!(!startup_trace::enabled(), "off without its variable");
    init(&PRODUCT);
    init(&PRODUCT);

    // An existing log is continued, not replaced.
    let path = data_dir().join("logs/example-reader.log");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "from the previous version\n").unwrap();

    tracing::info!("before the data folder is known");
    log_file::start();
    log_file::start();
    assert_eq!(log_file::path(), path);
    let log = log_file::whole().unwrap();
    let mut lines = log.lines();
    assert_eq!(lines.next(), Some("from the previous version"));
    let header = lines.next().unwrap();
    assert!(
        header.starts_with("==== Example Reader 1.2.3 · "),
        "{header}"
    );
    assert!(header.ends_with(" ===="), "{header}");
    assert!(
        lines
            .next()
            .unwrap()
            .contains("before the data folder is known")
    );
    assert_eq!(lines.next(), None);

    // Warnings are on disk without a flush, credentials are not.
    tracing::warn!("fetch https://user:pw@example.com/a?key=SECRET failed");
    let raw = std::fs::read_to_string(&path).unwrap();
    assert!(raw.contains("fetch https://example.com/a?[redacted] failed"));
    assert!(!raw.contains("SECRET"));

    // Lines written to stderr itself (native libraries, eprintln!).
    std::io::stderr().write_all(b"a native line\n").unwrap();
    let log = wait_for("a native line");
    let line = log
        .lines()
        .find(|line| line.contains("a native line"))
        .unwrap();
    assert!(line.contains("Z STDERR a native line"), "{line}");

    // A full file becomes the one rotated copy.
    let filler = "x".repeat(4000);
    for _ in 0..600 {
        tracing::info!("{filler}");
    }
    tracing::info!("the newest line");
    log_file::flush();
    let rotated = data_dir().join("logs/example-reader.log.1");
    let size = |path: &PathBuf| std::fs::metadata(path).unwrap().len();
    assert!(size(&rotated) <= 2 * 1024 * 1024);
    assert!(size(&path) < size(&rotated));
    assert!(log_file::whole().unwrap().starts_with("from the previous"));
    let tail = log_file::tail(2).unwrap();
    assert_eq!(tail.lines().count(), 2);
    assert!(tail.ends_with("the newest line"));
    // The tail reaches back into the rotated copy.
    assert!(log_file::tail(200).unwrap().lines().count() == 200);

    log_file::clear().unwrap();
    assert!(!rotated.exists());
    assert_eq!(log_file::whole().unwrap(), "");
    tracing::warn!("logging goes on");
    assert!(log_file::whole().unwrap().contains("logging goes on"));
    let _ = std::fs::remove_dir_all(data_dir());
}
