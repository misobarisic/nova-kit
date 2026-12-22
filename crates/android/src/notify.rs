//! Notifications an application posts, replaces and takes away by key.
//!
//! [`Notifications`] drives a rendered `{Prefix}{Topic}Notifications`
//! ([`java::Topic`](crate::java::Topic)): one channel, one notification per
//! key, Android 13's permission, taps and dismissals. The strings an
//! application passes through ([`Notice::target`], [`Notice::receipt`]) mean
//! nothing here.

/// One notification.
#[derive(Clone, Copy, Debug)]
pub struct Notice<'a> {
    /// Posting the same key again replaces its notification.
    pub key: &'a str,
    /// The channel's name in Android's settings, in the user's language.
    pub channel: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    /// Make a sound. False updates in silence, even where the user had
    /// dismissed the previous notification.
    pub alert: bool,
    /// Handed back in [`Tap::target`]: what a tap opens.
    pub target: &'a str,
    /// Handed to the class's `nativeAcknowledge` when the user taps or
    /// dismisses the notification: what they have seen. Travels through
    /// Binder, so keep it well below 1 MB.
    pub receipt: &'a str,
}

/// The user opened a notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tap {
    pub key: String,
    pub target: String,
}

/// A notifications class. Every call does nothing without Android: on a
/// desktop build, and before the Application context is retained.
pub struct Notifications {
    class: crate::JavaClass,
}

impl Notifications {
    /// `class` is the dotted name of the rendered class.
    pub const fn new(class: &'static str) -> Self {
        Self {
            class: crate::JavaClass::new(class),
        }
    }

    /// The user turns notifications on. Returns whether they will show; when
    /// Android 13+ still needs the permission this asks for it and returns
    /// false, so tell the user to allow notifications and try again.
    pub fn enable(&self) -> bool {
        self.ask("enable")
    }

    /// Whether a notification posted now would show. Never asks the user.
    pub fn allowed(&self) -> bool {
        self.ask("allowed")
    }

    #[cfg(feature = "jni")]
    fn ask(&self, method: &str) -> bool {
        self.class
            .with(|env, context, class| {
                env.call_static_method(
                    class,
                    method,
                    "(Landroid/content/Context;)Z",
                    &[jni::objects::JValue::Object(context)],
                )?
                .z()
            })
            .unwrap_or(false)
    }

    #[cfg(not(feature = "jni"))]
    fn ask(&self, _method: &str) -> bool {
        let _ = &self.class;
        false
    }

    /// Post or replace a notification. Returns whether Android took it.
    #[cfg(feature = "jni")]
    pub fn post(&self, notice: &Notice) -> bool {
        use jni::objects::JValue;
        self.class
            .with(|env, context, class| {
                let key = env.new_string(notice.key)?;
                let channel = env.new_string(notice.channel)?;
                let title = env.new_string(notice.title)?;
                let body = env.new_string(notice.body)?;
                let target = env.new_string(notice.target)?;
                let receipt = env.new_string(notice.receipt)?;
                env.call_static_method(
                    class,
                    "post",
                    "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;\
                     Ljava/lang/String;Ljava/lang/String;ZLjava/lang/String;\
                     Ljava/lang/String;)Z",
                    &[
                        JValue::Object(context),
                        JValue::Object(&key),
                        JValue::Object(&channel),
                        JValue::Object(&title),
                        JValue::Object(&body),
                        JValue::Bool(notice.alert.into()),
                        JValue::Object(&target),
                        JValue::Object(&receipt),
                    ],
                )?
                .z()
            })
            .unwrap_or(false)
    }

    #[cfg(not(feature = "jni"))]
    pub fn post(&self, _notice: &Notice) -> bool {
        false
    }

    /// Take a notification away. Does not acknowledge its receipt.
    pub fn remove(&self, key: &str) {
        #[cfg(feature = "jni")]
        self.class.with(|env, context, class| {
            let key = env.new_string(key)?;
            env.call_static_method(
                class,
                "remove",
                "(Landroid/content/Context;Ljava/lang/String;)V",
                &[
                    jni::objects::JValue::Object(context),
                    jni::objects::JValue::Object(&key),
                ],
            )?;
            Ok(())
        });
        #[cfg(not(feature = "jni"))]
        let _ = key;
    }

    /// The last tap, once. Cheap enough to ask on every UI tick.
    #[cfg(feature = "jni")]
    pub fn take_tap(&self) -> Option<Tap> {
        self.class
            .with(|env, _, class| {
                let tap = env
                    .call_static_method(class, "consumeTap", "()[Ljava/lang/String;", &[])?
                    .l()?;
                if tap.is_null() {
                    return Ok(None);
                }
                let tap = jni::objects::JObjectArray::from(tap);
                let mut text = |index| {
                    let item = env.get_object_array_element(&tap, index)?;
                    Ok::<String, jni::errors::Error>(env.get_string(&item.into())?.into())
                };
                Ok(Some(Tap {
                    key: text(0)?,
                    target: text(1)?,
                }))
            })
            .flatten()
    }

    #[cfg(not(feature = "jni"))]
    pub fn take_tap(&self) -> Option<Tap> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_android_nothing_is_posted() {
        let notifications = Notifications::new("dev.example.ExampleNewsNotifications");
        assert!(!notifications.enable());
        assert!(!notifications.allowed());
        assert!(!notifications.post(&Notice {
            key: "profile",
            channel: "News",
            title: "Title",
            body: "Body",
            alert: true,
            target: "",
            receipt: "[]",
        }));
        notifications.remove("profile");
        assert_eq!(notifications.take_tap(), None);
    }
}
