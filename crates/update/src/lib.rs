//! In-app updater shared by Nova and Nova Reader.
//!
//! Each application describes itself once ([`Product`]: GitHub repository,
//! release-file prefix, Windows bundle, Android installer class) and
//! implements [`flow::Host`] for its window. The rest is shared:
//!
//! - [`release`]: GitHub's release JSON, the cached form, version rules and
//!   release notes as plain text.
//! - [`assets`]: which release file fits this device; first-party URLs and
//!   published SHA-256 digests only.
//! - [`state`]: the device-local check state (throttle, skipped tag).
//! - [`net`] (`net`): the bounded release request and the streamed download.
//! - [`preflight`]: can the update's folder be written, is there room;
//!   leftover detection.
//! - [`appimage`] (Linux): replace `$APPIMAGE` in place, then restart.
//! - [`swap`] (Windows): unpack the portable zip and swap it in from the new
//!   executable after the old one exits, with rollback.
//! - [`android`] (`jni`, Android): ABIs, the install permission and the
//!   system installer, through the rendered `{Prefix}UpdateInstaller` class
//!   (`nova_android::java::Names::update_installer`).
//! - [`flow`] (`net`): the controller that ties them together.

#[cfg(target_os = "linux")]
pub mod appimage;
pub mod assets;
#[cfg(feature = "net")]
pub mod flow;
#[cfg(feature = "net")]
pub mod net;
pub mod preflight;
pub mod release;
pub mod state;
#[cfg(any(windows, test))]
pub mod swap;

#[cfg(all(feature = "jni", target_os = "android"))]
pub mod android;

/// What differs between the applications' updaters.
#[derive(Clone, Copy, Debug)]
pub struct Product {
    /// Display and log name, e.g. `Nova`; also the User-Agent product.
    pub name: &'static str,
    /// GitHub `owner/repository`, e.g. `misobarisic/nova`.
    pub repo: &'static str,
    /// Release-file prefix: `Nova` names `Nova-Android-<abi>-<version>.apk`,
    /// `Nova-Windows-x86_64-<version>.zip` and
    /// `Nova-Linux-<arch>-<version>.AppImage`.
    pub asset_prefix: &'static str,
    /// The version this build was made from (`0.0.75`), compared with releases.
    pub version: &'static str,
    /// A clean release build: only those check automatically.
    pub release_build: bool,
    /// Hidden temp-file prefix beside the AppImage, e.g. `.nova-update-`.
    pub temp_prefix: &'static str,
    /// Windows: the executable in the portable bundle, e.g. `nova.exe`.
    pub windows_exe: &'static str,
    /// Windows: files the bundle must hold to be applied at all.
    pub windows_required: &'static [&'static str],
    /// Android: dotted name of the rendered installer class, e.g.
    /// `dev.misob.nova.NovaUpdateInstaller`.
    pub android_installer: &'static str,
}

impl Product {
    /// `https://github.com/<repo>/releases/download/`: the only download URLs
    /// accepted.
    pub fn download_prefix(&self) -> String {
        format!("https://github.com/{}/releases/download/", self.repo)
    }

    /// Lowercase name for log lines (`nova: …`).
    pub fn log_name(&self) -> String {
        self.name.to_lowercase().replace(' ', "-")
    }
}

#[cfg(test)]
pub(crate) const TEST_PRODUCT: Product = Product {
    name: "Nova",
    repo: "misobarisic/nova",
    asset_prefix: "Nova",
    version: "0.0.70",
    release_build: true,
    temp_prefix: ".nova-update-",
    windows_exe: "nova.exe",
    windows_required: &["nova.exe", "libmpv-2.dll"],
    android_installer: "dev.misob.nova.NovaUpdateInstaller",
};
