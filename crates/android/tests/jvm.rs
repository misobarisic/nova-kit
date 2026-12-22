//! The JNI glue against a real JVM on the host. Android's framework is replaced
//! by the few classes in `tests/java`. Needs a JDK and the `invocation` feature:
//! `cargo test -p nova-android --features invocation --test jvm`.
#![cfg(feature = "invocation")]
use jni::objects::{JObject, JValue};
use jni::{InitArgsBuilder, JNIVersion, JavaVM};
use nova_android::context::{
    JniDriver, app_class, clear_pending_exception, files_dir, initialize_foreground_context,
    load_class, with_app_context,
};
use nova_android::documents::{Child, Documents, Failure, Opened, Picked, Video};
use nova_android::java::{Names, Topic};
use nova_android::job::{Network, PeriodicJob, Runs, Schedule};
use nova_android::notify::{Notice, Notifications, Tap};
use nova_android::service::DownloadService;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const SERVICE: &str = "dev.example.Fixture$Service";
const FIXTURE: &str = "dev/example/Fixture";
const DOCUMENTS_FIXTURE: &str = "dev/example/DocumentsFixture";
const TOPIC_FIXTURE: &str = "dev/example/TopicFixture";
const TOPIC: Topic = Topic {
    names: Names {
        package: "dev.example",
        prefix: "Example",
        channel_id: "example.background",
        wake_lock_tag: "example:downloads",
    },
    library: "example_app",
    topic: "News",
    id: "example.news",
    channel_id: "example-news-v1",
    job_id: 0x55,
    request: 0x54,
};

fn compile() -> PathBuf {
    let out = std::env::temp_dir().join(format!("nova-android-jvm-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    let sources = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/java");
    let mut files = Vec::new();
    let mut stack = vec![sources];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                files.push(path);
            }
        }
    }
    // The topic classes are compiled as an application would render them, and
    // load an empty native library: this test registers their natives itself.
    for (file, source) in [
        (TOPIC.job_service_file(), TOPIC.job_service()),
        (TOPIC.notifications_file(), TOPIC.notifications()),
        (TOPIC.dismiss_receiver_file(), TOPIC.dismiss_receiver()),
        (TOPIC.names.documents_file(), TOPIC.names.documents()),
        (
            TOPIC.names.document_picker_file(),
            TOPIC.names.document_picker(),
        ),
        (
            TOPIC.names.open_activity_file(),
            TOPIC.names.open_activity(),
        ),
    ] {
        let file = out.join(file);
        std::fs::write(&file, source).unwrap();
        files.push(file);
    }
    let source = out.join("empty.c");
    std::fs::write(&source, "int example_app;\n").unwrap();
    let status = std::process::Command::new("cc")
        .args(["-shared", "-fPIC", "-o"])
        .arg(out.join(format!(
            "{}example_app{}",
            std::env::consts::DLL_PREFIX,
            std::env::consts::DLL_SUFFIX
        )))
        .arg(source)
        .status()
        .expect("a C compiler is required for this test");
    assert!(status.success());
    let status = std::process::Command::new("javac")
        .args(["-source", "8", "-target", "8", "-Xlint:-options", "-d"])
        .arg(&out)
        .args(&files)
        .status()
        .expect("a JDK (javac) is required for this test");
    assert!(status.success());
    out
}

fn int(env: &mut jni::JNIEnv, method: &str) -> i32 {
    env.call_static_method(FIXTURE, method, "()I", &[])
        .unwrap()
        .i()
        .unwrap()
}
fn tick(service: &DownloadService<JniDriver>, busy: bool, text: &str) {
    let text = text.to_owned();
    // Worker threads attach themselves, like the download monitor does.
    std::thread::scope(|scope| {
        scope.spawn(|| service.set(busy, "Downloading", &text));
    });
}

#[test]
fn context_class_lookup_exceptions_and_download_service_against_a_jvm() {
    let classes = compile();
    let args = InitArgsBuilder::new()
        .version(JNIVersion::V8)
        .option(format!("-Djava.class.path={}", classes.display()))
        .option(format!("-Dfixture.files={}", classes.display()))
        .option(format!("-Djava.library.path={}", classes.display()))
        .option("--add-opens=java.base/java.io=ALL-UNNAMED")
        .option("-Xcheck:jni")
        .build()
        .unwrap();
    let vm = JavaVM::new(args).unwrap();
    let mut env = vm.attach_current_thread().unwrap();

    // Nothing is retained before bootstrap, and nothing panics.
    assert!(with_app_context(|_, _| Ok(())).is_none());

    let activity = env
        .call_static_method(
            FIXTURE,
            "bootstrapActivity",
            "()Ldev/example/Fixture$Activity;",
            &[],
        )
        .unwrap()
        .l()
        .unwrap();
    initialize_foreground_context(vm.get_java_vm_pointer().cast(), activity.as_raw().cast());
    env.delete_local_ref(activity).unwrap();

    // The Application is retained, not the Activity.
    let retained = with_app_context(|env, raw| {
        let context = unsafe { JObject::from_raw(raw) };
        env.call_static_method(
            FIXTURE,
            "isApplication",
            "(Landroid/content/Context;)Z",
            &[JValue::Object(&context)],
        )?
        .z()
    });
    assert_eq!(retained, Some(true));

    // The files directory is read from any Context.
    let dir = with_app_context(|env, raw| {
        let context = unsafe { JObject::from_raw(raw) };
        Ok(files_dir(env, &context))
    })
    .unwrap()
    .unwrap();
    assert_eq!(dir, classes);

    // Classes load through the Context's loader and are cached once found.
    static CACHE: OnceLock<jni::objects::GlobalRef> = OnceLock::new();
    for _ in 0..2 {
        let name = with_app_context(|env, raw| {
            let context = unsafe { JObject::from_raw(raw) };
            let class = app_class(env, &context, SERVICE, &CACHE)?;
            let name = env
                .call_method(&class, "getName", "()Ljava/lang/String;", &[])?
                .l()?;
            Ok(String::from(env.get_string(&name.into())?))
        });
        assert_eq!(name.as_deref(), Some(SERVICE));
    }
    assert!(CACHE.get().is_some());
    assert!(
        with_app_context(|env, raw| {
            let context = unsafe { JObject::from_raw(raw) };
            load_class(env, &context, "dev.example.Missing").map(|_| ())
        })
        .is_none(),
        "a missing class fails the call, not the thread"
    );

    // A Java exception fails the call and is cleared, so the next call works.
    let exploded = with_app_context(|env, raw| {
        let context = unsafe { JObject::from_raw(raw) };
        env.call_static_method(
            FIXTURE,
            "explode",
            "(Landroid/content/Context;)V",
            &[JValue::Object(&context)],
        )
        .map(|_| ())
    });
    assert!(exploded.is_none());
    assert!(!clear_pending_exception(&mut env), "already cleared");
    assert_eq!(with_app_context(|_, _| Ok(7)), Some(7));

    // The download service starts once, refreshes, stops, and a start the
    // platform rejects is retried on the next busy tick.
    static DOWNLOADS: DownloadService<JniDriver> = DownloadService::new(JniDriver::new(SERVICE));
    tick(&DOWNLOADS, true, "1 of 2");
    assert_eq!((int(&mut env, "starts"), int(&mut env, "updates")), (1, 1));
    tick(&DOWNLOADS, true, "1 of 2");
    assert_eq!(
        int(&mut env, "updates"),
        1,
        "same text within a second is throttled"
    );
    tick(&DOWNLOADS, true, "2 of 2");
    assert_eq!((int(&mut env, "starts"), int(&mut env, "updates")), (1, 2));
    tick(&DOWNLOADS, false, "");
    tick(&DOWNLOADS, false, "");
    assert_eq!(int(&mut env, "stops"), 1);

    env.call_static_method(FIXTURE, "rejectNextStarts", "(I)V", &[JValue::Int(1)])
        .unwrap();
    tick(&DOWNLOADS, true, "retry");
    assert_eq!(
        int(&mut env, "starts"),
        1,
        "the platform rejected the start"
    );
    tick(&DOWNLOADS, true, "retry");
    assert_eq!(
        (int(&mut env, "starts"), int(&mut env, "updates")),
        (2, 3),
        "the next tick starts it again instead of waiting for an idle cycle"
    );

    documents(&mut env, &classes);
    topic(&mut env);
}

/// Call a fixture method that takes texts and returns nothing.
fn fixture(env: &mut jni::JNIEnv, method: &str, texts: &[&str]) {
    let texts: Vec<_> = texts
        .iter()
        .map(|text| env.new_string(text).unwrap())
        .collect();
    let values: Vec<JValue> = texts.iter().map(JValue::from).collect();
    let signature = format!("({})V", "Ljava/lang/String;".repeat(texts.len()));
    env.call_static_method(DOCUMENTS_FIXTURE, method, signature, &values)
        .unwrap();
}

fn told(env: &mut jni::JNIEnv, method: &str) -> String {
    let text = env
        .call_static_method(DOCUMENTS_FIXTURE, method, "()Ljava/lang/String;", &[])
        .unwrap()
        .l()
        .unwrap();
    env.get_string(&text.into()).unwrap().into()
}

/// The rendered document classes with their Rust side.
fn documents(env: &mut jni::JNIEnv, dir: &std::path::Path) {
    use std::io::Read;
    static DOCUMENTS: Documents = Documents::new("dev.example.ExampleDocuments");
    const TREE: &str = "content://files/tree/primary%3AMovies";
    const FILE: &str = "content://files/document/1";
    let video = dir.join("video");
    std::fs::write(&video, "film").unwrap();
    with_app_context(|env, raw| {
        let context = unsafe { JObject::from_raw(raw) };
        let video = env.new_string(video.to_str().unwrap())?;
        env.call_static_method(
            DOCUMENTS_FIXTURE,
            "prepare",
            "(Landroid/content/Context;Ljava/lang/String;)V",
            &[JValue::Object(&context), JValue::Object(&video)],
        )?;
        Ok(())
    })
    .unwrap();

    // Every open gives a descriptor of its own, which Rust closes.
    let mut texts = [String::new(), String::new()];
    let files = [0, 1].map(|_| DOCUMENTS.open(FILE).unwrap());
    for (file, text) in files.into_iter().zip(&mut texts) {
        std::fs::File::from(file).read_to_string(text).unwrap();
    }
    assert_eq!(texts, ["film", "film"]);
    assert_eq!(
        DOCUMENTS.open("content://files/document/gone").unwrap_err(),
        Failure::NotFound
    );
    assert_eq!(
        DOCUMENTS.open("content://other/1").unwrap_err(),
        Failure::NoPermission
    );

    // One file. The answer survives a picker that Android rebuilt meanwhile.
    fixture(env, "user", &[FILE]);
    assert_eq!(
        DOCUMENTS.pick_file(&["video/*", "application/x-matroska"]),
        Picked::Document {
            address: FILE.into(),
            name: "Film.mkv".into()
        }
    );
    assert_eq!(
        told(env, "log"),
        "android.intent.action.OPEN_DOCUMENT 65 2",
        "only read access is asked for"
    );
    assert_eq!(told(env, "kept"), FILE);
    for answer in ["cancel", "leave"] {
        fixture(env, "user", &[answer]);
        assert_eq!(DOCUMENTS.pick_file(&[]), Picked::Cancelled, "{answer}");
    }
    fixture(env, "user", &["no picker"]);
    assert_eq!(DOCUMENTS.pick_folder(None), Picked::Unavailable);
    fixture(env, "folders", &["com.android.tv.frameworkpackagestubs"]);
    fixture(env, "user", &["cancel"]);
    told(env, "log");
    assert_eq!(DOCUMENTS.pick_folder(None), Picked::Unavailable);
    assert_eq!(
        told(env, "log"),
        "unavailable",
        "a placeholder is not asked"
    );
    fixture(env, "folders", &["com.google.android.documentsui"]);

    // A folder stays allowed, also when another file is picked.
    assert!(!DOCUMENTS.can_read(TREE));
    fixture(env, "user", &[TREE]);
    assert_eq!(
        DOCUMENTS.pick_folder(Some(TREE)),
        Picked::Document {
            address: TREE.into(),
            name: "Movies".into()
        }
    );
    assert_eq!(
        told(env, "log"),
        format!(
            "android.intent.action.OPEN_DOCUMENT_TREE 65 0\nfrom {TREE}/document/primary%3AMovies"
        )
    );
    assert!(DOCUMENTS.can_read(TREE));
    fixture(env, "user", &["content://files/document/2"]);
    assert_eq!(
        DOCUMENTS.pick_file(&[]),
        Picked::Document {
            address: "content://files/document/2".into(),
            name: String::new()
        },
        "a provider without a name"
    );
    assert_eq!(
        told(env, "kept"),
        format!("{TREE} content://files/document/2")
    );

    told(env, "log");

    // What is in it.
    let listing = DOCUMENTS.children(TREE, None).unwrap();
    assert!(listing.complete);
    assert_eq!(
        listing.rows,
        [
            Child {
                id: "primary:Movies/Série".into(),
                name: "Série".into(),
                is_dir: true,
                size: None,
                modified: None,
            },
            Child {
                id: "primary:Movies/a.mkv".into(),
                name: "a.mkv".into(),
                is_dir: false,
                size: Some(5 << 32),
                modified: None,
            },
        ]
    );
    let children = |parent| DOCUMENTS.children(TREE, Some(parent));
    assert!(!children("slow").unwrap().complete);
    assert_eq!(children("ejected"), Err(Failure::NotFound));
    assert_eq!(children("elsewhere"), Err(Failure::NoPermission));
    assert_eq!(
        DOCUMENTS.children("content://files/no", None),
        Err(Failure::Other)
    );
    DOCUMENTS.release(TREE);
    DOCUMENTS.release(TREE);
    assert!(!DOCUMENTS.can_read(TREE));

    // The list of videos: a refusal is not an empty device.
    assert!(!DOCUMENTS.can_read_videos());
    assert_eq!(DOCUMENTS.videos(), Err(Failure::NoPermission));
    fixture(env, "user", &["refuse"]);
    assert!(!DOCUMENTS.ask_for_videos());
    fixture(env, "user", &["allow"]);
    assert!(DOCUMENTS.ask_for_videos());
    assert!(DOCUMENTS.ask_for_videos(), "allowed, so not asked");
    assert_eq!(
        told(env, "log"),
        ["permission android.permission.READ_MEDIA_VIDEO"; 2].join("\n")
    );
    assert_eq!(
        DOCUMENTS.videos().unwrap().rows,
        [Video {
            address: "content://media/external/video/media/7".into(),
            name: "b.mp4".into(),
            folder: "Movies/Old".into(),
            volume: "external_primary".into(),
            size: Some(9),
            modified: Some(1_700_000_000_000),
        }]
    );
    assert_eq!(
        env.call_static_method(DOCUMENTS_FIXTURE, "openCursors", "()I", &[])
            .unwrap()
            .i()
            .unwrap(),
        0,
        "every cursor is closed"
    );

    // "Open with", where the other application says what it likes.
    const VIEW: &str = "android.intent.action.VIEW";
    assert!(!DOCUMENTS.has_opened());
    assert_eq!(DOCUMENTS.take_opened(), None);
    for (action, address, mime) in [
        ("android.intent.action.SEND", FILE, "video/mp4"),
        (VIEW, "", "video/mp4"),
        (
            VIEW,
            "file:///data/data/dev.example/databases/a",
            "video/mp4",
        ),
        (VIEW, "https://example.org/a.mp4", "video/mp4"),
        (VIEW, "content:///a", "video/mp4"),
        (VIEW, "content://dev.example.updates/a.apk", "video/mp4"),
        (VIEW, "content://0@Dev.Example.updates/a.apk", "video/mp4"),
        (VIEW, "content://0%40dev.example.updates/a.apk", "video/mp4"),
        (VIEW, FILE, "text/plain"),
        (VIEW, FILE, "audio/x-mpegurl"),
    ] {
        fixture(env, "send", &[action, address, mime]);
        assert!(!DOCUMENTS.has_opened(), "{action} {address} {mime}");
    }
    fixture(env, "sendFromHistory", &[FILE]);
    assert!(!DOCUMENTS.has_opened());
    assert_eq!(told(env, "log"), "", "the application is not started");
    fixture(env, "send", &[VIEW, FILE, "Video/MP4"]);
    assert_eq!(told(env, "log"), format!("ExampleActivity {FILE}"));
    assert!(DOCUMENTS.has_opened());
    assert_eq!(
        DOCUMENTS.take_opened(),
        Some(Opened {
            address: FILE.into(),
            mime: "Video/MP4".into(),
            name: "Film.mkv".into(),
        })
    );
    assert!(!DOCUMENTS.has_opened());
    // Without a type its provider is asked; without access the application still starts.
    const FORBIDDEN: &str = "content://files/forbidden";
    fixture(env, "type", &[FORBIDDEN, "video/webm"]);
    fixture(env, "send", &[VIEW, FORBIDDEN, ""]);
    assert_eq!(told(env, "log"), "ExampleActivity without");
    assert_eq!(
        DOCUMENTS.take_opened(),
        Some(Opened {
            address: FORBIDDEN.into(),
            mime: "video/webm".into(),
            name: String::new(),
        })
    );
}

static RUNS: Runs = Runs::new();
/// What the topic's native methods were called with.
static NATIVE: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn native(call: String) {
    NATIVE.lock().unwrap().push(call);
}

fn natives() -> Vec<String> {
    std::mem::take(&mut NATIVE.lock().unwrap())
}

extern "system" fn prepare(_env: jni::JNIEnv, _this: JObject) {
    RUNS.prepare();
    native("prepare".into());
}

extern "system" fn cancel(_env: jni::JNIEnv, _this: JObject) {
    RUNS.cancel();
    native("cancel".into());
}

/// Fails, returns or waits for its cancellation, as `PASS` says.
extern "system" fn run(mut env: jni::JNIEnv, _this: JObject) -> jni::sys::jstring {
    let pass = *PASS.lock().unwrap();
    native(format!("run {pass}"));
    match pass {
        "fails" => {
            env.throw_new("java/lang/IllegalStateException", "boom")
                .unwrap();
            return std::ptr::null_mut();
        }
        "waits" => RUNS.run(Duration::from_secs(60), |token| {
            while !token.load(std::sync::atomic::Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(1));
            }
            native("stopped".into());
        }),
        _ => RUNS.run(Duration::from_secs(60), |_| ()),
    }
    env.new_string("done").unwrap().into_raw()
}
static PASS: Mutex<&str> = Mutex::new("");

extern "system" fn acknowledge(
    mut env: jni::JNIEnv,
    _class: jni::objects::JClass,
    _context: JObject,
    key: jni::objects::JString,
    receipt: jni::objects::JString,
) {
    let key: String = env.get_string(&key).unwrap().into();
    let receipt: String = env.get_string(&receipt).unwrap().into();
    native(format!("acknowledge {key} {receipt}"));
}

/// Acknowledgements arrive on their own Java thread.
fn wait_for_native() -> Vec<String> {
    let started = Instant::now();
    loop {
        let calls = natives();
        if !calls.is_empty() {
            return calls;
        }
        assert!(started.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// A String the fixture reads from the pretend Android for `key`.
fn seen(method: &str, key: Option<&str>) -> String {
    with_app_context(|env, raw| {
        let context = unsafe { JObject::from_raw(raw) };
        let result = match key {
            Some(key) => {
                let key = env.new_string(key)?;
                env.call_static_method(
                    TOPIC_FIXTURE,
                    method,
                    "(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;",
                    &[JValue::Object(&context), JValue::Object(&key)],
                )?
            }
            None => env.call_static_method(
                TOPIC_FIXTURE,
                method,
                "(Landroid/content/Context;)Ljava/lang/String;",
                &[JValue::Object(&context)],
            )?,
        }
        .l()?;
        Ok(String::from(env.get_string(&result.into())?))
    })
    .unwrap()
}

fn tap(key: &str, how: &str) {
    with_app_context(|env, raw| {
        let context = unsafe { JObject::from_raw(raw) };
        let key = env.new_string(key)?;
        let how = env.new_string(how)?;
        env.call_static_method(
            TOPIC_FIXTURE,
            "tap",
            "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)V",
            &[
                JValue::Object(&context),
                JValue::Object(&key),
                JValue::Object(&how),
            ],
        )?;
        Ok(())
    })
    .unwrap();
}

fn job_pass(env: &mut jni::JNIEnv, method: &str) -> bool {
    env.call_static_method(TOPIC_FIXTURE, method, "()Z", &[])
        .unwrap()
        .z()
        .unwrap()
}

/// The rendered job, notifications and dismiss receiver with their Rust side.
fn topic(env: &mut jni::JNIEnv) {
    let method = |name: &str, sig: &str, fn_ptr: *mut std::ffi::c_void| jni::NativeMethod {
        name: name.into(),
        sig: sig.into(),
        fn_ptr,
    };
    env.register_native_methods(
        "dev/example/ExampleNewsJobService",
        &[
            method("nativePrepare", "()V", prepare as *mut _),
            method("nativeCancel", "()V", cancel as *mut _),
            method("nativeRun", "()Ljava/lang/String;", run as *mut _),
        ],
    )
    .unwrap();
    env.register_native_methods(
        "dev/example/ExampleNewsNotifications",
        &[method(
            "nativeAcknowledge",
            "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)V",
            acknowledge as *mut _,
        )],
    )
    .unwrap();

    // Scheduling again changes nothing; other constraints replace the job.
    static JOB: PeriodicJob = PeriodicJob::new("dev.example.ExampleNewsJobService");
    let quarter = Schedule {
        interval: Duration::from_secs(15 * 60),
        network: Network::None,
        charging: false,
    };
    assert!(JOB.schedule(&quarter));
    assert!(JOB.schedule(&quarter));
    assert_eq!(seen("job", None), "1 900000 0 false true");
    assert!(JOB.schedule(&Schedule {
        interval: Duration::from_secs(6 * 60 * 60),
        network: Network::Unmetered,
        charging: true,
    }));
    assert_eq!(seen("job", None), "2 21600000 2 true true");
    JOB.cancel();
    assert_eq!(seen("job", None), "none");

    // A pass ends the job, also when it fails; Android can stop it.
    *PASS.lock().unwrap() = "returns";
    assert!(job_pass(env, "runJob"));
    assert_eq!(natives(), ["prepare", "run returns"]);
    *PASS.lock().unwrap() = "fails";
    assert!(job_pass(env, "runJob"));
    assert_eq!(natives(), ["prepare", "run fails"]);
    *PASS.lock().unwrap() = "waits";
    assert!(job_pass(env, "stopJob"));
    let calls = natives();
    assert_eq!(calls.iter().filter(|call| *call == "prepare").count(), 1);
    assert!(calls.contains(&"cancel".into()), "{calls:?}");
    assert!(calls.contains(&"stopped".into()), "{calls:?}");
    *PASS.lock().unwrap() = "returns";
    assert!(job_pass(env, "runJob"), "a stopped pass blocks nothing");
    natives();

    // Android 13: no notification before the user allowed them.
    static NEWS: Notifications = Notifications::new("dev.example.ExampleNewsNotifications");
    let notice = Notice {
        key: "ana",
        channel: "News",
        title: "Ana",
        body: "Two new",
        alert: true,
        target: "title-7",
        receipt: "[1,2]",
    };
    assert!(!NEWS.allowed());
    assert!(!NEWS.post(&notice));
    assert!(!NEWS.enable());
    let requested = env
        .call_static_method(TOPIC_FIXTURE, "requestedPermission", "()I", &[])
        .unwrap();
    assert_eq!(requested.i().unwrap(), 0x54);
    env.call_static_method(TOPIC_FIXTURE, "grantNotifications", "()V", &[])
        .unwrap();
    assert!(NEWS.enable());
    assert!(NEWS.allowed());

    // Post, replace in silence, take away: each key has its own.
    assert!(NEWS.post(&notice));
    assert_eq!(seen("notification", Some("ana")), "Ana/Two new/false/News");
    assert!(NEWS.post(&Notice {
        body: "Three new",
        alert: false,
        ..notice
    }));
    assert_eq!(seen("notification", Some("ana")), "Ana/Three new/true/News");
    assert!(NEWS.post(&Notice {
        key: "ivo",
        ..notice
    }));
    NEWS.remove("ivo");
    assert_eq!(seen("notification", Some("ivo")), "none");
    assert_ne!(seen("notification", Some("ana")), "none");
    assert!(natives().is_empty(), "removing is not a dismissal");

    // A tap counts once, and only from this app's own notification.
    assert_eq!(NEWS.take_tap(), None);
    for how in ["restored", "history", "forged"] {
        tap("ana", how);
        assert_eq!(NEWS.take_tap(), None, "{how}");
    }
    assert!(natives().is_empty());
    tap("ana", "");
    assert_eq!(
        NEWS.take_tap(),
        Some(Tap {
            key: "ana".into(),
            target: "title-7".into(),
        })
    );
    assert_eq!(NEWS.take_tap(), None);
    assert_eq!(wait_for_native(), ["acknowledge ana [1,2]"]);

    // Dismissing acknowledges without opening anything.
    let dismissed = with_app_context(|env, raw| {
        let context = unsafe { JObject::from_raw(raw) };
        let key = env.new_string("ana")?;
        env.call_static_method(
            TOPIC_FIXTURE,
            "dismiss",
            "(Landroid/content/Context;Ljava/lang/String;)Z",
            &[JValue::Object(&context), JValue::Object(&key)],
        )?
        .z()
    });
    assert_eq!(dismissed, Some(true));
    assert_eq!(natives(), ["acknowledge ana [1,2]"]);
    assert_eq!(NEWS.take_tap(), None);

    // Another component's job is left alone.
    with_app_context(|env, raw| {
        let context = unsafe { JObject::from_raw(raw) };
        env.call_static_method(
            TOPIC_FIXTURE,
            "occupyJobId",
            "(Landroid/content/Context;)V",
            &[JValue::Object(&context)],
        )?;
        Ok(())
    })
    .unwrap();
    assert!(!JOB.schedule(&quarter));
    JOB.cancel();
    assert_ne!(seen("job", None), "none");
}
