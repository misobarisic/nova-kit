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
const PERIODIC_JOB: &str = include_str!("../templates/PeriodicJobService.java.in");
const NOTIFICATIONS: &str = include_str!("../templates/Notifications.java.in");
const DISMISS_RECEIVER: &str = include_str!("../templates/DismissReceiver.java.in");
const DOCUMENTS: &str = include_str!("../templates/Documents.java.in");
const DOCUMENT_PICKER: &str = include_str!("../templates/DocumentPicker.java.in");
const OPEN_ACTIVITY: &str = include_str!("../templates/OpenActivity.java.in");

/// What differs between two periodic jobs that notify the user, such as
/// Nova's release reminders. The rendered classes are
/// `{prefix}{topic}JobService`, `{prefix}{topic}Notifications` and
/// `{prefix}{topic}DismissReceiver`; [`job`](crate::job) and
/// [`notify`](crate::notify) drive them.
///
/// Android remembers the job by class and [`job_id`](Self::job_id), and the
/// user's notification settings by [`channel_id`](Self::channel_id): changing
/// one of them in a released application loses what it stands for.
#[derive(Clone, Copy, Debug)]
pub struct Topic<'a> {
    pub names: Names<'a>,
    /// Native library to load, for example `nova`.
    pub library: &'a str,
    /// Middle part of the class names, for example `Release`.
    pub topic: &'a str,
    /// Prefix of intent actions and extras and name of the preferences file
    /// with the tap token, for example `nova.release`. With dashes, also the
    /// prefix of worker thread names.
    pub id: &'a str,
    /// Notification channel ID.
    pub channel_id: &'a str,
    /// JobScheduler ID, unique within the application (sync uses 0x52).
    pub job_id: u32,
    /// Request code of the notification permission and high byte of the
    /// notification IDs, unique within the application (downloads use 0x53).
    pub request: u8,
}

impl Topic<'_> {
    /// File name of the periodic job service.
    pub fn job_service_file(&self) -> String {
        format!("{}{}JobService.java", self.names.prefix, self.topic)
    }

    /// Source of the periodic job service. The manifest declares it with
    /// `android.permission.BIND_JOB_SERVICE`, and the application holds
    /// `RECEIVE_BOOT_COMPLETED` for persisted jobs.
    pub fn job_service(&self) -> String {
        self.render(PERIODIC_JOB)
    }

    /// File name of the notifications helper.
    pub fn notifications_file(&self) -> String {
        format!("{}{}Notifications.java", self.names.prefix, self.topic)
    }

    /// Source of the notifications helper. `{prefix}Activity` provides
    /// `requestNotificationPermission(int)` and passes its intents to
    /// `captureTap`; the application holds `POST_NOTIFICATIONS`.
    pub fn notifications(&self) -> String {
        self.render(NOTIFICATIONS)
    }

    /// File name of the receiver of dismissed notifications.
    pub fn dismiss_receiver_file(&self) -> String {
        format!("{}{}DismissReceiver.java", self.names.prefix, self.topic)
    }

    /// Source of the receiver of dismissed notifications. The manifest
    /// declares it, not exported.
    pub fn dismiss_receiver(&self) -> String {
        self.render(DISMISS_RECEIVER)
    }

    fn render(&self, template: &str) -> String {
        fill(
            template,
            &[
                ("@PACKAGE@", self.names.package),
                ("@PREFIX@", self.names.prefix),
                ("@LIBRARY@", self.library),
                ("@TOPIC@", self.topic),
                ("@ID@", self.id),
                ("@THREAD@", &self.id.replace('.', "-")),
                ("@CHANNEL_ID@", self.channel_id),
                ("@JOB_ID@", &format!("{:#x}", self.job_id)),
                ("@REQUEST@", &format!("{:#x}", self.request)),
            ],
        )
    }
}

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

    /// File name of the bridge to the user's own files.
    pub fn documents_file(&self) -> String {
        format!("{}Documents.java", self.prefix)
    }

    /// Source of `{prefix}Documents`, which [`documents`](crate::documents)
    /// calls. It needs [`document_picker`](Self::document_picker) beside it. For
    /// the list of videos the application declares `READ_MEDIA_VIDEO` and, up
    /// to API 32, `READ_EXTERNAL_STORAGE`.
    pub fn documents(&self) -> String {
        render(DOCUMENTS, self)
    }

    /// File name of the Activity that asks for a file, folder or permission.
    pub fn document_picker_file(&self) -> String {
        format!("{}DocumentPicker.java", self.prefix)
    }

    /// Source of `{prefix}DocumentPicker`. The manifest declares it, not
    /// exported, and queries `OPEN_DOCUMENT` and `OPEN_DOCUMENT_TREE`.
    pub fn document_picker(&self) -> String {
        render(DOCUMENT_PICKER, self)
    }

    /// File name of the Activity behind "Open with".
    pub fn open_activity_file(&self) -> String {
        format!("{}OpenActivity.java", self.prefix)
    }

    /// Source of `{prefix}OpenActivity`, which passes a video from another
    /// application to [`documents`](Self::documents) and starts
    /// `{prefix}Activity`. The manifest exports it with a filter for `VIEW`,
    /// the scheme `content` and `video/*`.
    pub fn open_activity(&self) -> String {
        render(OPEN_ACTIVITY, self)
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

    const TOPIC: Topic = Topic {
        names: NAMES,
        library: "example_app",
        topic: "News",
        id: "example.news",
        channel_id: "example-news-v1",
        job_id: 0x55,
        request: 0x54,
    };

    #[test]
    fn a_topic_renders_its_job_notifications_and_receiver() {
        let job = TOPIC.job_service();
        let notifications = TOPIC.notifications();
        let receiver = TOPIC.dismiss_receiver();
        for source in [&job, &notifications, &receiver] {
            assert!(!has_placeholder(source));
            assert!(source.starts_with("package dev.example.app;\n"));
        }
        assert!(job.contains("public final class ExampleNewsJobService extends JobService {"));
        assert!(job.contains("JOB_ID = 0x55;"));
        assert!(notifications.contains("ExampleActivity.requestNotificationPermission(REQUEST)"));
        assert!(notifications.contains("REQUEST = 0x54;"));
        assert!(notifications.contains("CHANNEL = \"example-news-v1\";"));
        assert!(notifications.contains("setGroup(\"example-news-silent\")"));
        assert!(receiver.contains("ExampleNewsNotifications.acknowledge(context, intent);"));
        assert_eq!(TOPIC.job_service_file(), "ExampleNewsJobService.java");
        assert_eq!(TOPIC.notifications_file(), "ExampleNewsNotifications.java");
        assert_eq!(
            TOPIC.dismiss_receiver_file(),
            "ExampleNewsDismissReceiver.java"
        );
        assert_eq!(
            native_symbols(&job),
            [
                "Java_dev_example_app_ExampleNewsJobService_nativePrepare",
                "Java_dev_example_app_ExampleNewsJobService_nativeCancel",
                "Java_dev_example_app_ExampleNewsJobService_nativeRun",
            ]
        );
        assert_eq!(
            native_symbols(&notifications),
            ["Java_dev_example_app_ExampleNewsNotifications_nativeAcknowledge"]
        );
    }

    #[test]
    fn the_document_classes_render_per_application_without_natives() {
        for (file, source, class) in [
            (
                NAMES.documents_file(),
                NAMES.documents(),
                "ExampleDocuments",
            ),
            (
                NAMES.document_picker_file(),
                NAMES.document_picker(),
                "ExampleDocumentPicker",
            ),
            (
                NAMES.open_activity_file(),
                NAMES.open_activity(),
                "ExampleOpenActivity",
            ),
        ] {
            assert!(!has_placeholder(&source));
            assert!(source.starts_with("package dev.example.app;\n"));
            assert!(source.contains(&format!("public final class {class} ")));
            assert_eq!(file, format!("{class}.java"));
            assert!(native_symbols(&source).is_empty());
            // The user's files are only read.
            for writing in [
                "WRITE",
                "\"w",
                "\"rw",
                "deleteDocument",
                "renameDocument",
                ".delete(",
            ] {
                assert!(!source.contains(writing), "{file}: {writing}");
            }
        }
    }

    #[test]
    fn annotations_are_not_placeholders() {
        assert!(!has_placeholder("    @Override\n    public void f() {}\n"));
    }
}
