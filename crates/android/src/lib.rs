//! Shared Android glue for Nova and Nova Reader.
//!
//! All Android API calls live in Java; Rust loads a class through the app's
//! class loader (reachable from the Application Context retained during
//! foreground or headless bootstrap) and calls a static method. The JVM-facing
//! parts are in [`context`], behind the `jni` feature that the applications
//! enable for Android. The decisions around them ([`service`], [`slot`],
//! [`frame_rate`]) and the Java sources ([`java`]) build on every host. So do
//! [`job`], [`notify`] and [`documents`], whose calls do nothing where there is
//! no Android.

#[cfg(feature = "jni")]
pub mod context;
pub mod documents;
pub mod frame_rate;
pub mod java;
pub mod job;
pub mod libcxx;
pub mod notify;
pub mod service;
pub mod slot;

/// An application's Java class by dotted name, looked up on first use.
struct JavaClass {
    #[cfg_attr(not(feature = "jni"), allow(dead_code))]
    name: &'static str,
    #[cfg(feature = "jni")]
    cache: std::sync::OnceLock<jni::objects::GlobalRef>,
}

impl JavaClass {
    const fn new(name: &'static str) -> Self {
        Self {
            name,
            #[cfg(feature = "jni")]
            cache: std::sync::OnceLock::new(),
        }
    }

    /// Run `f` with the retained Application context and the class; `None`
    /// before the bootstrap and when the call failed
    /// ([`context::with_app_context`]).
    #[cfg(feature = "jni")]
    fn with<R>(
        &self,
        f: impl FnOnce(
            &mut jni::JNIEnv,
            &jni::objects::JObject,
            &jni::objects::JClass,
        ) -> jni::errors::Result<R>,
    ) -> Option<R> {
        context::with_app_context(|env, raw| {
            // SAFETY: `raw` is the retained Application, valid for the call.
            let context = unsafe { jni::objects::JObject::from_raw(raw) };
            let class = context::app_class(env, &context, self.name, &self.cache)?;
            f(env, &context, &class)
        })
    }
}

#[cfg(test)]
mod contract {
    /// Background work must not depend on an Activity or on `ndk-context`, whose
    /// accessor panics before an Activity has published its pointers.
    #[test]
    fn the_context_never_consults_ndk_context() {
        let source = include_str!("context.rs");
        assert!(!source.contains("ndk_context::android_context()"));
        assert!(source.contains("let (vm, context) = APP_CONTEXT.get()?;"));
        assert!(source.contains("\"getApplicationContext\""));
    }
}
