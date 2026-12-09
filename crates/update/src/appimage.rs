//! Linux AppImage updates. Only when `$APPIMAGE` names a file: the new
//! AppImage is downloaded beside it as a hidden temp file, checked, given the
//! old file's mode and renamed over it (replacing a running file is fine on
//! Linux); the application then offers a restart. Packaged installs (.deb)
//! keep the passive notice.
use crate::Product;
use crate::preflight::{self, Reason};
use std::path::{Path, PathBuf};

/// The running AppImage, when this is one.
pub fn appimage() -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os("APPIMAGE")?);
    path.is_file().then_some(path)
}

/// The directory of `$APPIMAGE`: the download is a temp file beside it so the
/// final rename stays on one volume.
pub fn work_dir() -> Option<PathBuf> {
    appimage()?.parent().map(PathBuf::from)
}

/// The folder takes new files and the new copy fits beside the old one.
/// Replacing means writing the directory entry, not the file; a read-only
/// file in a writable folder is fine, a read-only folder is not.
pub fn replaceable(file: &Path, size: u64) -> Result<(), Reason> {
    let dir = file.parent().ok_or(Reason::NotWritable)?;
    preflight::check_dir(dir, size, 1)
}

/// Hidden, per-process temp name beside the AppImage.
pub fn stage_name(product: &Product) -> String {
    format!("{}{}.AppImage", product.temp_prefix, std::process::id())
}

/// Only our own temp files: this directory is the user's.
pub fn clean(product: &Product, dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with(product.temp_prefix)
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Startup: temp files of a download that died with its process (quit or
/// crash mid-download). One still being written belongs to another running
/// copy and stays.
pub fn sweep(product: &Product) {
    let Some(dir) = work_dir() else {
        return;
    };
    for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with(product.temp_prefix)
            && path.is_file()
            && preflight::untouched_for(&path, std::time::Duration::from_secs(60))
        {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Replace `$APPIMAGE` with the verified temp file `dir/name`, keeping the
/// old mode. The temp file is gone either way.
pub fn finish(dir: &Path, name: &str) -> std::io::Result<()> {
    let staged = dir.join(name);
    let Some(target) = appimage() else {
        let _ = std::fs::remove_file(&staged);
        return Err(std::io::Error::other("not an AppImage"));
    };
    replace(&staged, &target)
}

fn replace(staged: &Path, target: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(target)
        .map(|m| m.permissions().mode())
        .unwrap_or(0o755)
        | 0o111;
    let result = std::fs::set_permissions(staged, std::fs::Permissions::from_mode(mode))
        .and_then(|()| std::fs::rename(staged, target));
    if result.is_err() {
        let _ = std::fs::remove_file(staged);
    }
    result
}

/// After an in-place update the old process may still be exiting when the new
/// one starts (`relaunch` spawns it first). Wait, bounded, until no other
/// process runs this same AppImage, so the two never hold the database at
/// once. A start from older releases passes nothing to the new process either,
/// so this looks rather than relies on an argument; a genuine second copy
/// could not open the database anyway, so waiting costs nothing there beyond
/// the bound.
pub fn wait_for_previous_instance() {
    let Some(own) = appimage() else { return };
    let own = own.as_os_str().as_encoded_bytes().to_vec();
    let me = std::process::id();
    let others = || -> Vec<u32> {
        let Ok(dir) = std::fs::read_dir("/proc") else {
            return Vec::new();
        };
        dir.filter_map(|entry| entry.ok()?.file_name().to_str()?.parse::<u32>().ok())
            .filter(|pid| *pid != me)
            .filter(|pid| {
                std::fs::read(format!("/proc/{pid}/environ")).is_ok_and(|env| {
                    env.split(|b| *b == 0)
                        .filter_map(|var| var.strip_prefix(b"APPIMAGE="))
                        .any(|path| path == own.as_slice())
                })
            })
            .collect()
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while !others().is_empty() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Start the (now new) AppImage with the same arguments. The caller quits its
/// event loop when this succeeds.
pub fn relaunch() -> std::io::Result<()> {
    let file = appimage().ok_or_else(|| std::io::Error::other("not an AppImage"))?;
    std::process::Command::new(&file)
        .args(std::env::args_os().skip(1))
        .spawn()
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nova-appimage-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn an_appimage_in_a_writable_dir_is_replaceable_and_a_gone_dir_is_not() {
        let dir = temp("replaceable");
        let file = dir.join("Nova.AppImage");
        std::fs::write(&file, b"old").unwrap();
        assert_eq!(replaceable(&file, 10), Ok(()));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(replaceable(&file, 10), Err(Reason::NotWritable));
    }

    #[test]
    fn replace_swaps_the_file_in_keeping_its_mode() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp("replace");
        let target = dir.join("Nova.AppImage");
        std::fs::write(&target, b"old").unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o750)).unwrap();
        let staged = dir.join(".nova-update-1.AppImage");
        std::fs::write(&staged, b"new").unwrap();
        replace(&staged, &target).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        assert!(!staged.exists());
        assert_eq!(
            std::fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o751
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clean_removes_only_our_temp_files() {
        let dir = temp("clean");
        std::fs::write(dir.join(".nova-update-7.AppImage.part"), b"x").unwrap();
        std::fs::write(dir.join("Nova.AppImage"), b"x").unwrap();
        std::fs::write(dir.join(".nova-reader-update-7.AppImage"), b"x").unwrap();
        clean(&crate::TEST_PRODUCT, &dir);
        let mut left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, [".nova-reader-update-7.AppImage", "Nova.AppImage"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
