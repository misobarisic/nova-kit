//! Android side: the JNI calls into the application's rendered
//! `{Prefix}UpdateInstaller` (`nova_android::java::Names::update_installer`)
//! and the one directory its `{Prefix}UpdateProvider` serves, `cache/updates`.
use crate::Product;
use jni::JNIEnv;
use jni::objects::{GlobalRef, JClass, JObject, JObjectArray, JString, JValue};
use std::path::PathBuf;
use std::sync::OnceLock;

static CLASS: OnceLock<GlobalRef> = OnceLock::new();

fn java<R>(
    product: &Product,
    f: impl FnOnce(&mut JNIEnv, &JObject, &JClass) -> jni::errors::Result<R>,
) -> Option<R> {
    nova_android::context::with_app_context(|env, raw| {
        // Safety: `raw` is the retained Application context, valid for the call.
        let context = unsafe { JObject::from_raw(raw) };
        let class =
            nova_android::context::app_class(env, &context, product.android_installer, &CLASS)?;
        f(env, &context, &class)
    })
}

/// Device ABIs, most preferred first (`Build.SUPPORTED_ABIS`).
pub fn device_abis(product: &Product) -> Vec<String> {
    java(product, |env, _, class| {
        let array: JObjectArray = env
            .call_static_method(class, "abis", "()[Ljava/lang/String;", &[])?
            .l()?
            .into();
        let mut abis = Vec::new();
        for i in 0..env.get_array_length(&array)? {
            let item: JString = env.get_object_array_element(&array, i)?.into();
            abis.push(env.get_string(&item)?.into());
        }
        Ok(abis)
    })
    .unwrap_or_default()
}

/// Android 8+ gates installs per app ("install unknown apps").
pub fn can_install(product: &Product) -> bool {
    java(product, |env, context, class| {
        env.call_static_method(
            class,
            "canInstall",
            "(Landroid/content/Context;)Z",
            &[JValue::Object(context)],
        )?
        .z()
    })
    .unwrap_or(false)
}

/// Opens this app's "install unknown apps" switch; the user returns with Back.
pub fn open_install_settings(product: &Product) -> bool {
    java(product, |env, context, class| {
        env.call_static_method(
            class,
            "openInstallSettings",
            "(Landroid/content/Context;)Z",
            &[JValue::Object(context)],
        )?
        .z()
    })
    .unwrap_or(false)
}

/// Hands `cache/updates/<name>` to the system installer.
pub fn start_installer(product: &Product, name: &str) -> bool {
    java(product, |env, context, class| {
        let name = env.new_string(name)?;
        env.call_static_method(
            class,
            "install",
            "(Landroid/content/Context;Ljava/lang/String;)Z",
            &[JValue::Object(context), JValue::Object(&name)],
        )?
        .z()
    })
    .unwrap_or(false)
}

/// `cache/updates`, the one directory the provider serves; created on demand.
pub fn updates_dir(product: &Product) -> Option<PathBuf> {
    let base = java(product, |env, context, _| {
        let file = env
            .call_method(context, "getCacheDir", "()Ljava/io/File;", &[])?
            .l()?;
        let path: JString = env
            .call_method(&file, "getAbsolutePath", "()Ljava/lang/String;", &[])?
            .l()?
            .into();
        Ok(String::from(env.get_string(&path)?))
    })?;
    let dir = PathBuf::from(base).join("updates");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// Startup: the installed (or older) APK of a finished update, downloads that
/// died with an earlier process, and anything else in `cache/updates`. A newer
/// APK stays for an hour in case its installer screen is still open while the
/// activity is recreated; after that it goes too.
pub fn sweep(product: &Product) {
    use std::time::Duration;
    let Some(dir) = updates_dir(product) else {
        return;
    };
    for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let keep = if path.is_dir() {
            false
        } else if name.ends_with(".part") {
            !crate::preflight::untouched_for(&path, Duration::from_secs(60))
        } else {
            crate::assets::apk_newer_than(product, &name, product.version)
                && !crate::preflight::untouched_for(&path, Duration::from_secs(60 * 60))
        };
        if !keep {
            let _ = if path.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
        }
    }
}
