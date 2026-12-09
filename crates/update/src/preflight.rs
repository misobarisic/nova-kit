//! Checks made before anything is downloaded: can the update's folder be
//! written, is there room. The dialog says why and offers the release page
//! when one fails, instead of failing halfway through a download. Also the
//! leftover rules the startup sweeps use.
use std::path::Path;

/// Room kept beyond the files themselves.
const MARGIN: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    NotWritable,
    NoSpace,
}

/// Creating and removing a file is the only honest writability test: mode bits
/// miss read-only mounts, ACLs and Program Files virtualisation.
pub fn dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".nova-write-test-{}", std::process::id()));
    let ok = std::fs::write(&probe, b"x").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// Free bytes for the caller on the volume holding `dir`; `None` when unknown.
#[cfg(unix)]
// The statvfs fields are u32 on 32-bit Android, so the conversions stay.
#[allow(clippy::useless_conversion)]
pub fn free_space(dir: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // Safety: `path` is NUL-terminated and `stats` is a valid out pointer.
    if unsafe { libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) } != 0 {
        return None;
    }
    let stats = unsafe { stats.assume_init() };
    Some(u64::from(stats.f_bavail).saturating_mul(u64::from(stats.f_frsize)))
}

#[cfg(windows)]
pub fn free_space(dir: &Path) -> Option<u64> {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide = windows::core::HSTRING::from(dir.as_os_str());
    let mut free = 0u64;
    // Safety: `free` outlives the call; the other outputs are not requested.
    unsafe { GetDiskFreeSpaceExW(&wide, Some(&mut free), None, None) }
        .ok()
        .map(|()| free)
}

#[cfg(not(any(unix, windows)))]
pub fn free_space(_dir: &Path) -> Option<u64> {
    None
}

/// Unknown free space is not a reason to refuse.
fn space_ok(free: Option<u64>, need: u64) -> bool {
    free.is_none_or(|free| free >= need.saturating_add(MARGIN))
}

/// `dir` takes `copies` times `size` bytes (the download, plus an unpacked
/// copy where there is one) and must accept new files.
pub fn check_dir(dir: &Path, size: u64, copies: u64) -> Result<(), Reason> {
    if !dir_writable(dir) {
        return Err(Reason::NotWritable);
    }
    if !space_ok(free_space(dir), size.saturating_mul(copies)) {
        return Err(Reason::NoSpace);
    }
    Ok(())
}

/// Empties a directory this updater owns (never call it on a user's folder).
pub fn clear_dir(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let _ = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
    }
}

/// Nobody has written to `path` for `age`: a download whose process is gone
/// (a live one touches its file every few milliseconds).
pub fn untouched_for(path: &Path, age: std::time::Duration) -> bool {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|time| time.elapsed().ok())
        .is_some_and(|elapsed| elapsed >= age)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("nova-preflight-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn space_needs_the_files_plus_a_margin_and_unknown_is_allowed() {
        assert!(space_ok(None, u64::MAX));
        assert!(!space_ok(Some(100), 100));
        assert!(space_ok(Some(100 + MARGIN), 100));
        assert!(!space_ok(Some(100 + MARGIN - 1), 100));
        assert!(space_ok(Some(u64::MAX), u64::MAX));
    }

    #[test]
    fn a_writable_dir_passes_and_leaves_no_probe_behind() {
        let dir = temp("ok");
        assert_eq!(check_dir(&dir, 1, 1), Ok(()));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        // Absurd size on a real volume: refused for space (when it can be known).
        if free_space(&dir).is_some() {
            assert_eq!(check_dir(&dir, u64::MAX / 4, 2), Err(Reason::NoSpace));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_read_only_dir_is_not_writable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp("readonly");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        // root ignores mode bits; only assert when the probe really fails.
        let writable_anyway = std::fs::write(dir.join("x"), b"").is_ok();
        if writable_anyway {
            let _ = std::fs::remove_file(dir.join("x"));
        } else {
            assert_eq!(check_dir(&dir, 1, 1), Err(Reason::NotWritable));
        }
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_missing_dir_is_not_writable() {
        let dir = temp("gone");
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(check_dir(&dir, 1, 1), Err(Reason::NotWritable));
    }

    #[test]
    fn fresh_files_are_touched_and_cleared_dirs_are_empty() {
        let dir = temp("sweep");
        std::fs::write(dir.join("a.part"), b"x").unwrap();
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        assert!(!untouched_for(
            &dir.join("a.part"),
            std::time::Duration::from_secs(60)
        ));
        assert!(untouched_for(
            &dir.join("a.part"),
            std::time::Duration::ZERO
        ));
        assert!(!untouched_for(
            &dir.join("missing"),
            std::time::Duration::ZERO
        ));
        clear_dir(&dir);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }
}
