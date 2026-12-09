//! Windows self-update of the portable zip: unpack, swap, roll back.
//!
//! The running app downloads `<prefix>-Windows-x86_64-<tag>.zip`, unpacks it
//! into `<install>\.update-<tag>\` ([`extract`]) and starts the *new*
//! executable from there as `<exe> --apply-update <staging> <install> <pid>
//! <old>` ([`helper_main`]). That helper waits for the old process to exit (so
//! its DLLs are free), moves every file aside as `<name>.old`, copies the new
//! one in, restores the `.old` files if any step fails ([`apply`]), relaunches
//! the installed executable and exits. [`cleanup`] removes `*.old` and the
//! staging folder on the next start. The file logic is plain `std` so it is
//! unit-tested on any host; only process handling is Windows-only.
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

const MAX_ENTRIES: usize = 4000;
const MAX_UNPACKED: u64 = 2 * 1024 * 1024 * 1024;
/// Written by the helper when it rolled back; printed and removed by
/// [`cleanup`] on the next start.
const ERROR_LOG: &str = "update-error.log";

/// Staging folder name for a release tag: `.update-<tag>`.
pub fn staging_name(tag: &str) -> Option<String> {
    let tag = tag.strip_prefix('v').unwrap_or(tag);
    (!tag.is_empty()
        && tag.len() <= 64
        && tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+')))
    .then(|| format!(".update-{tag}"))
}

/// Unpacks `zip` into `dest` and checks the `required` files are there.
/// Entries that would leave `dest` (`..`, absolute paths) are refused.
pub fn extract(zip: &Path, dest: &Path, required: &[&str]) -> Result<(), String> {
    let file = fs::File::open(zip).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    if archive.len() > MAX_ENTRIES {
        return Err("too many files in the update".into());
    }
    let mut total = 0u64;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(relative) = entry.enclosed_name() else {
            return Err(format!("unsafe path in the update: {}", entry.name()));
        };
        let target = dest.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = fs::File::create(&target).map_err(|e| e.to_string())?;
        // Count what is really written, not what the header claims.
        let written = io::copy(&mut (&mut entry).take(MAX_UNPACKED + 1 - total), &mut out)
            .map_err(|e| e.to_string())?;
        total += written;
        if total > MAX_UNPACKED {
            return Err("the update unpacks to too much data".into());
        }
    }
    for name in required {
        if !dest.join(name).is_file() {
            return Err(format!("{name} is missing from the update"));
        }
    }
    Ok(())
}

/// Every file under `staging`, relative, sorted: the swap plan.
pub fn plan(staging: &Path) -> io::Result<Vec<PathBuf>> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir() {
                walk(root, &path, out)?;
            } else if let Ok(relative) = path.strip_prefix(root) {
                out.push(relative.to_path_buf());
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(staging, staging, &mut out)?;
    out.sort();
    Ok(out)
}

fn aside(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".old");
    path.with_file_name(name)
}

/// Swaps the staged files into `install`. On any failure everything already
/// done is undone, so the old installation stays complete.
pub fn apply(staging: &Path, install: &Path, required: &[&str]) -> Result<(), String> {
    apply_with(staging, install, required, |from, to| {
        fs::copy(from, to).map(|_| ())
    })
}

/// [`apply`] with the file copy injectable, so rollback can be tested.
fn apply_with(
    staging: &Path,
    install: &Path,
    required: &[&str],
    mut copy: impl FnMut(&Path, &Path) -> io::Result<()>,
) -> Result<(), String> {
    let files = plan(staging).map_err(|e| e.to_string())?;
    for name in required {
        if !files.iter().any(|f| f == Path::new(name)) {
            return Err(format!("{name} is missing from the update"));
        }
    }
    // (target, whether an old file was moved aside, whether a new one is in)
    let mut done: Vec<(PathBuf, bool, bool)> = Vec::new();
    let result = (|| -> io::Result<()> {
        for relative in &files {
            let target = install.join(relative);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let backup = aside(&target);
            let existed = target.exists();
            if existed {
                // An unreadable leftover must not block the swap.
                let _ = fs::remove_file(&backup);
                fs::rename(&target, &backup)?;
            }
            done.push((target.clone(), existed, false));
            copy(&staging.join(relative), &target)?;
            if let Some(last) = done.last_mut() {
                last.2 = true;
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        for (target, existed, copied) in done.into_iter().rev() {
            if copied || target.exists() {
                let _ = fs::remove_file(&target);
            }
            if existed {
                let _ = fs::rename(aside(&target), &target);
            }
        }
        return Err(error.to_string());
    }
    Ok(())
}

/// Removes `*.old` files and `.update-*` folders left by a finished update,
/// and `update-error.log` (a rolled-back update) after printing it once.
/// Failures (a file still in use) are ignored; the next start tries again.
pub fn cleanup(install: &Path) {
    fn old_files(dir: &Path, depth: u32) {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if path.is_dir() {
                if name.starts_with(".update-") {
                    let _ = fs::remove_dir_all(&path);
                } else if depth < 3 {
                    old_files(&path, depth + 1);
                }
            } else if name.ends_with(".old") {
                let _ = fs::remove_file(&path);
            }
        }
    }
    let log = install.join(ERROR_LOG);
    if let Ok(message) = fs::read_to_string(&log) {
        eprintln!("update: the last update was rolled back: {message}");
        let _ = fs::remove_file(&log);
    }
    old_files(install, 0);
}

/// Entry for `<exe> --apply-update <staging> <install> <pid> [<old version>]`;
/// `None` when this start is an ordinary one. Call it first in `main`, before
/// any UI exists.
#[cfg(windows)]
pub fn helper_main(product: &crate::Product) -> Option<i32> {
    use std::os::windows::process::CommandExt;
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) != Some("--apply-update") || args.len() < 5 {
        return None;
    }
    let (staging, install) = (Path::new(&args[2]), Path::new(&args[3]));
    let exe = install.join(product.windows_exe);
    // The old process is gone once its exe can be opened for writing again
    // (a running image is locked against it).
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let exited = loop {
        if fs::OpenOptions::new().write(true).open(&exe).is_ok() {
            break true;
        }
        if std::time::Instant::now() >= deadline {
            break false;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    };
    let outcome = if exited {
        apply(staging, install, product.windows_required)
    } else {
        Err(format!("the running {} did not exit", product.name))
    };
    let mut relaunch = std::process::Command::new(&exe);
    relaunch.current_dir(install);
    match &outcome {
        Ok(()) => {
            relaunch
                .arg("--after-update")
                .arg(args.get(5).map_or("", String::as_str));
        }
        Err(message) => {
            // Nothing changed (rolled back): note why and start the old app.
            let _ = fs::write(install.join(ERROR_LOG), message);
        }
    }
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    let _ = relaunch.creation_flags(DETACHED_PROCESS).spawn();
    Some(i32::from(outcome.is_err()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const REQUIRED: &[&str] = &["nova.exe", "libmpv-2.dll"];

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("nova-selfupdate-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put(dir: &Path, name: &str, text: &str) {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(dir: &Path, name: &str) -> Option<String> {
        fs::read_to_string(dir.join(name)).ok()
    }

    fn bundle(dir: &Path, version: &str) {
        put(dir, "nova.exe", &format!("exe {version}"));
        put(dir, "libmpv-2.dll", &format!("mpv {version}"));
        put(dir, "licenses/mpv.txt", &format!("licence {version}"));
    }

    #[test]
    fn staging_names_come_from_safe_tags_only() {
        assert_eq!(staging_name("v0.0.68").as_deref(), Some(".update-0.0.68"));
        assert!(staging_name("../x").is_none());
        assert!(staging_name("a b").is_none());
        assert!(staging_name("").is_none());
    }

    #[test]
    fn the_swap_replaces_files_keeps_old_ones_aside_and_cleanup_removes_them() {
        let root = temp("swap");
        let (install, staging) = (root.join("app"), root.join("app/.update-2"));
        bundle(&install, "1");
        put(&install, "user-notes.txt", "keep");
        put(&install, ERROR_LOG, "rolled back once");
        bundle(&staging, "2");
        put(&staging, "new.dll", "added");
        apply(&staging, &install, REQUIRED).unwrap();
        assert_eq!(read(&install, "nova.exe").as_deref(), Some("exe 2"));
        assert_eq!(
            read(&install, "licenses/mpv.txt").as_deref(),
            Some("licence 2")
        );
        assert_eq!(read(&install, "new.dll").as_deref(), Some("added"));
        assert_eq!(read(&install, "nova.exe.old").as_deref(), Some("exe 1"));
        assert_eq!(read(&install, "user-notes.txt").as_deref(), Some("keep"));
        cleanup(&install);
        assert!(read(&install, "nova.exe.old").is_none());
        assert!(read(&install, "licenses/mpv.txt.old").is_none());
        assert!(read(&install, ERROR_LOG).is_none());
        assert!(!staging.exists());
        assert_eq!(read(&install, "nova.exe").as_deref(), Some("exe 2"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_failed_copy_restores_every_old_file() {
        let root = temp("rollback");
        let (install, staging) = (root.join("app"), root.join("staging"));
        bundle(&install, "1");
        bundle(&staging, "2");
        put(&staging, "extra.dll", "added");
        let mut copies = 0;
        let result = apply_with(&staging, &install, REQUIRED, |from, to| {
            copies += 1;
            if copies == 3 {
                // The third file fails after the first two were swapped.
                return Err(io::Error::other("disk full"));
            }
            fs::copy(from, to).map(|_| ())
        });
        assert!(result.is_err());
        assert_eq!(read(&install, "nova.exe").as_deref(), Some("exe 1"));
        assert_eq!(read(&install, "libmpv-2.dll").as_deref(), Some("mpv 1"));
        assert_eq!(
            read(&install, "licenses/mpv.txt").as_deref(),
            Some("licence 1")
        );
        assert!(read(&install, "extra.dll").is_none());
        for name in ["nova.exe.old", "libmpv-2.dll.old", "licenses/mpv.txt.old"] {
            assert!(read(&install, name).is_none(), "{name}");
        }
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn an_incomplete_bundle_is_refused_before_touching_anything() {
        let root = temp("incomplete");
        let (install, staging) = (root.join("app"), root.join("staging"));
        bundle(&install, "1");
        put(&staging, "nova.exe", "exe 2");
        assert!(apply(&staging, &install, REQUIRED).is_err());
        assert_eq!(read(&install, "nova.exe").as_deref(), Some("exe 1"));
        assert!(read(&install, "nova.exe.old").is_none());
        let _ = fs::remove_dir_all(root);
    }

    fn zip_with(path: &Path, files: &[(&str, &str)]) {
        let mut writer = zip::ZipWriter::new(fs::File::create(path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (name, text) in files {
            writer.start_file(*name, options).unwrap();
            writer.write_all(text.as_bytes()).unwrap();
        }
        writer.finish().unwrap();
    }

    #[test]
    fn extraction_checks_required_files_and_refuses_escaping_paths() {
        let root = temp("zip");
        let good = root.join("good.zip");
        zip_with(
            &good,
            &[
                ("nova.exe", "e"),
                ("libmpv-2.dll", "m"),
                ("licenses/a.txt", "l"),
            ],
        );
        extract(&good, &root.join("out"), REQUIRED).unwrap();
        assert_eq!(
            read(&root.join("out"), "licenses/a.txt").as_deref(),
            Some("l")
        );
        let missing = root.join("missing.zip");
        zip_with(&missing, &[("nova.exe", "e")]);
        assert!(
            extract(&missing, &root.join("out2"), REQUIRED)
                .unwrap_err()
                .contains("libmpv-2.dll")
        );
        let evil = root.join("evil.zip");
        zip_with(&evil, &[("../escape.txt", "x"), ("nova.exe", "e")]);
        assert!(extract(&evil, &root.join("out3"), REQUIRED).is_err());
        assert!(!root.join("escape.txt").exists());
        let _ = fs::remove_dir_all(root);
    }
}
