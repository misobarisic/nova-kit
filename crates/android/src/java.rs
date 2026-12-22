//! Java sources both applications compile, rendered per application.
//!
//! cargo-apk2 compiles `android/java` from a fixed directory, so each
//! application keeps the rendered file in its tree and checks in a test that it
//! still equals what this module renders: an edit made in one place cannot
//! drift from the other.
//!
//! The rendered classes with `native` methods call back into the application's
//! library under names built from its package and the class, so each
//! application exports them itself. [`native_symbols`] lists them for a test:
//! a missing one only fails on a device, at the first call.

/// What differs between the applications' copies of the download service.
#[derive(Clone, Copy, Debug)]
pub struct Names<'a> {
    /// Java package, for example `dev.misob.nova`.
    pub package: &'a str,
    /// Class-name prefix; the service is `{prefix}BackgroundService` and the
    /// notification-permission helper lives in `{prefix}Activity`.
    pub prefix: &'a str,
    /// Notification channel ID.
    pub channel_id: &'a str,
    /// Tag of the partial wake lock held while the service runs.
    pub wake_lock_tag: &'a str,
}

const BACKGROUND_SERVICE: &str = include_str!("../templates/BackgroundService.java.in");
const UPDATE_INSTALLER: &str = include_str!("../templates/UpdateInstaller.java.in");
const UPDATE_PROVIDER: &str = include_str!("../templates/UpdateProvider.java.in");
const QR_SCANNER: &str = include_str!("../templates/QrScanActivity.java.in");
const SYNC_JOB: &str = include_str!("../templates/SyncJobService.java.in");

impl Names<'_> {
    /// File name of the rendered download service.
    pub fn background_service_file(&self) -> String {
        format!("{}BackgroundService.java", self.prefix)
    }

    /// Source of the foreground service that keeps downloads alive.
    pub fn background_service(&self) -> String {
        render(BACKGROUND_SERVICE, self)
    }

    /// File name of the in-app updater's static bridge.
    pub fn update_installer_file(&self) -> String {
        format!("{}UpdateInstaller.java", self.prefix)
    }

    /// Source of `{prefix}UpdateInstaller`: ABIs, the install permission and
    /// the system installer intent (nova-update's `android` module calls it).
    pub fn update_installer(&self) -> String {
        render(UPDATE_INSTALLER, self)
    }

    /// File name of the provider that serves the downloaded APK.
    pub fn update_provider_file(&self) -> String {
        format!("{}UpdateProvider.java", self.prefix)
    }

    /// Source of `{prefix}UpdateProvider`: a read-only provider over
    /// `cache/updates` under the `<package>.updates` authority. The manifest
    /// declares it (not exported, `grant_uri_permissions`).
    pub fn update_provider(&self) -> String {
        render(UPDATE_PROVIDER, self)
    }

    /// File name of the camera scanner; the class has the same name in every
    /// application.
    pub fn qr_scanner_file(&self) -> String {
        "QrScanActivity.java".into()
    }

    /// Source of the full-screen camera scanner for pairing invites, which
    /// loads the native `library` (for example `nova`). The manifest declares
    /// it, not exported; the application holds `CAMERA`.
    pub fn qr_scanner(&self, library: &str) -> String {
        self.render_native(QR_SCANNER, library)
    }

    /// File name of the periodic background sync job.
    pub fn sync_job_file(&self) -> String {
        format!("{}SyncJobService.java", self.prefix)
    }

    /// Source of the periodic background sync job, which loads the native
    /// `library`. The manifest declares it with
    /// `android.permission.BIND_JOB_SERVICE`, and the application holds
    /// `RECEIVE_BOOT_COMPLETED` for persisted jobs.
    pub fn sync_job(&self, library: &str) -> String {
        self.render_native(SYNC_JOB, library)
    }

    fn render_native(&self, template: &str, library: &str) -> String {
        fill(
            template,
            &[
                ("@PACKAGE@", self.package),
                ("@PREFIX@", self.prefix),
                ("@LIBRARY@", library),
                ("@THREAD@", &self.prefix.to_lowercase()),
            ],
        )
    }
}

/// The function names a class's `native` methods need in the native library,
/// from its rendered source: `Java_dev_misob_nova_QrScanActivity_nativeOnFrame`.
pub fn native_symbols(source: &str) -> Vec<String> {
    let after = |line: &str, word: &str| {
        let mut words = line.split_whitespace().skip_while(|w| *w != word);
        words.next()?;
        words.next().map(str::to_owned)
    };
    let package = source
        .lines()
        .find_map(|line| line.strip_prefix("package ")?.strip_suffix(';'))
        .unwrap_or_default();
    let class = source
        .lines()
        .filter(|line| line.starts_with("public "))
        .find_map(|line| after(line, "class"))
        .unwrap_or_default();
    // JNI escapes an underscore, since it stands for the dots.
    let escape = |name: &str| name.replace('_', "_1").replace('.', "_");
    source
        .lines()
        .map(str::trim)
        .filter(|line| line.ends_with(");") && line.split_whitespace().any(|w| w == "native"))
        .filter_map(|line| line.split_once('(')?.0.split_whitespace().last())
        .map(|method| {
            format!(
                "Java_{}_{}_{}",
                escape(package),
                escape(&class),
                escape(method)
            )
        })
        .collect()
}

fn render(template: &str, names: &Names) -> String {
    fill(
        template,
        &[
            ("@PACKAGE@", names.package),
            ("@PREFIX@", names.prefix),
            ("@CHANNEL_ID@", names.channel_id),
            ("@WAKE_LOCK_TAG@", names.wake_lock_tag),
        ],
    )
}

fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut rendered = template.to_owned();
    for (placeholder, value) in values {
        rendered = rendered.replace(placeholder, value);
    }
    debug_assert!(
        !has_placeholder(&rendered),
        "template placeholder left unresolved"
    );
    rendered
}

fn has_placeholder(text: &str) -> bool {
    text.match_indices('@').any(|(start, _)| {
        let rest = &text[start + 1..];
        rest.find('@').is_some_and(|end| {
            end > 0
                && rest[..end]
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b == b'_')
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: Names = Names {
        package: "dev.example.app",
        prefix: "Example",
        channel_id: "example.background",
        wake_lock_tag: "example:downloads",
    };

    #[test]
    fn every_placeholder_is_replaced() {
        assert!(has_placeholder(BACKGROUND_SERVICE));
        let source = NAMES.background_service();
        assert!(!has_placeholder(&source));
        assert!(source.starts_with("package dev.example.app;\n"));
        assert!(source.contains("public class ExampleBackgroundService extends Service"));
        assert!(source.contains("ExampleActivity.requestNotificationPermission(0x53);"));
        assert!(source.contains("CHANNEL_ID = \"example.background\""));
        assert!(source.contains("\"example:downloads\""));
        assert_eq!(
            NAMES.background_service_file(),
            "ExampleBackgroundService.java"
        );
    }

    #[test]
    fn the_updater_classes_render_per_application() {
        assert!(has_placeholder(UPDATE_INSTALLER));
        assert!(has_placeholder(UPDATE_PROVIDER));
        let installer = NAMES.update_installer();
        let provider = NAMES.update_provider();
        assert!(!has_placeholder(&installer));
        assert!(!has_placeholder(&provider));
        assert!(installer.starts_with("package dev.example.app;\n"));
        assert!(installer.contains("public final class ExampleUpdateInstaller {"));
        assert!(installer.contains("ExampleUpdateProvider.directory(context)"));
        assert!(
            provider.contains("public final class ExampleUpdateProvider extends ContentProvider")
        );
        assert_eq!(NAMES.update_installer_file(), "ExampleUpdateInstaller.java");
        assert_eq!(NAMES.update_provider_file(), "ExampleUpdateProvider.java");
    }

    #[test]
    fn the_scanner_and_the_sync_job_render_per_application() {
        assert!(has_placeholder(QR_SCANNER));
        assert!(has_placeholder(SYNC_JOB));
        let scanner = NAMES.qr_scanner("example_app");
        let job = NAMES.sync_job("example_app");
        for source in [&scanner, &job] {
            assert!(!has_placeholder(source));
            assert!(source.starts_with("package dev.example.app;\n"));
            assert!(source.contains("System.loadLibrary(\"example_app\");"));
        }
        // The class name and JNI names follow from the package alone.
        assert!(scanner.contains("public class QrScanActivity extends Activity {"));
        assert!(scanner.contains("new HandlerThread(\"example-qr-scan\")"));
        assert!(job.contains("public class ExampleSyncJobService extends JobService {"));
        assert!(job.contains("new ComponentName(context, ExampleSyncJobService.class)"));
        assert_eq!(NAMES.qr_scanner_file(), "QrScanActivity.java");
        assert_eq!(NAMES.sync_job_file(), "ExampleSyncJobService.java");
    }

    #[test]
    fn native_symbols_name_the_functions_an_application_exports() {
        assert_eq!(
            native_symbols(&NAMES.qr_scanner("example_app")),
            [
                "Java_dev_example_app_QrScanActivity_nativeHasRequest",
                "Java_dev_example_app_QrScanActivity_nativeCancelled",
                "Java_dev_example_app_QrScanActivity_nativeOnFrame",
            ]
        );
        assert_eq!(
            native_symbols(&NAMES.sync_job("example_app")),
            [
                "Java_dev_example_app_ExampleSyncJobService_nativeRunSync",
                "Java_dev_example_app_ExampleSyncJobService_nativeCancelSync",
                "Java_dev_example_app_ExampleSyncJobService_nativePrepareSync",
            ]
        );
        assert_eq!(
            native_symbols("package a.b_c;\npublic class D {\n  native void e_f();\n}\n"),
            ["Java_a_b_1c_D_e_1f"]
        );
        assert!(native_symbols(&NAMES.background_service()).is_empty());
    }

    #[test]
    fn annotations_are_not_placeholders() {
        assert!(!has_placeholder("    @Override\n    public void f() {}\n"));
    }
}
