//! Persisted periodic jobs that run without an Activity.
//!
//! [`PeriodicJob`] schedules and cancels a rendered `{Prefix}{Topic}JobService`
//! ([`java::Topic`](crate::java::Topic)). [`Runs`] is the native side of one
//! such class: which pass is running, its cancellation and its time limit.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// The connection a pass needs. Android starts it only while there is one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Network {
    #[default]
    None,
    Any,
    /// Not billed by volume, usually Wi-Fi.
    Unmetered,
}

/// When Android may run the job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Schedule {
    /// Android runs jobs at most every 15 minutes, and later when it saves
    /// power.
    pub interval: Duration,
    pub network: Network,
    /// Only while charging.
    pub charging: bool,
}

/// A job class. Every call does nothing without Android: on a desktop build,
/// and before the Application context is retained.
pub struct PeriodicJob {
    class: crate::JavaClass,
}

impl PeriodicJob {
    /// `class` is the dotted name of the rendered job service.
    pub const fn new(class: &'static str) -> Self {
        Self {
            class: crate::JavaClass::new(class),
        }
    }

    /// Schedule the job, or change its schedule. Scheduling the same again
    /// neither restarts the interval nor stops a running pass. Returns whether
    /// Android has the job.
    #[cfg(feature = "jni")]
    pub fn schedule(&self, schedule: &Schedule) -> bool {
        use jni::objects::JValue;
        let interval = i64::try_from(schedule.interval.as_millis()).unwrap_or(i64::MAX);
        let network = match schedule.network {
            Network::None => 0,
            Network::Any => 1,
            Network::Unmetered => 2,
        };
        self.class
            .with(|env, context, class| {
                env.call_static_method(
                    class,
                    "schedule",
                    "(Landroid/content/Context;JIZ)Z",
                    &[
                        JValue::Object(context),
                        JValue::Long(interval),
                        JValue::Int(network),
                        JValue::Bool(schedule.charging.into()),
                    ],
                )?
                .z()
            })
            .unwrap_or(false)
    }

    #[cfg(not(feature = "jni"))]
    pub fn schedule(&self, _schedule: &Schedule) -> bool {
        let _ = &self.class;
        false
    }

    /// Cancel the job and a pass that is running.
    pub fn cancel(&self) {
        #[cfg(feature = "jni")]
        self.class.with(|env, context, class| {
            env.call_static_method(
                class,
                "cancel",
                "(Landroid/content/Context;)V",
                &[jni::objects::JValue::Object(context)],
            )?;
            Ok(())
        });
    }
}

/// The passes of one job class, behind its three native methods:
/// `nativePrepare` calls [`prepare`](Self::prepare), `nativeCancel`
/// [`cancel`](Self::cancel) and `nativeRun` [`run`](Self::run).
///
/// Every pass has its own token, so a late cancellation or time limit of one
/// pass never reaches the next.
pub struct Runs {
    token: Mutex<Option<Arc<AtomicBool>>>,
}

impl Runs {
    pub const fn new() -> Self {
        Self {
            token: Mutex::new(None),
        }
    }

    fn token(&self) -> MutexGuard<'_, Option<Arc<AtomicBool>>> {
        self.token.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A pass is about to start; it is not cancelled yet.
    pub fn prepare(&self) {
        *self.token() = Some(Arc::default());
    }

    /// Android wants the running pass to stop.
    pub fn cancel(&self) {
        if let Some(token) = &*self.token() {
            token.store(true, Ordering::Release);
        }
    }

    /// Run one pass on this thread. `work` checks the token between steps and
    /// stops once it is set: by [`cancel`](Self::cancel), or after `limit`.
    pub fn run<R>(&self, limit: Duration, work: impl FnOnce(&Arc<AtomicBool>) -> R) -> R {
        let token = self.token().get_or_insert_default().clone();
        let (_running, finished) = channel::<()>();
        let deadline = token.clone();
        // Without this thread the pass still ends when Android's own limit
        // cancels the job.
        let _ = std::thread::Builder::new()
            .name("job-deadline".into())
            .spawn(move || {
                if finished.recv_timeout(limit) == Err(RecvTimeoutError::Timeout) {
                    deadline.store(true, Ordering::Release);
                }
            });
        work(&token)
    }
}

impl Default for Runs {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    const LONG: Duration = Duration::from_secs(60);

    fn wait_until_set(token: &AtomicBool) {
        let started = Instant::now();
        while !token.load(Ordering::Acquire) {
            assert!(started.elapsed() < LONG);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_cancelled_pass_does_not_cancel_the_next() {
        static RUNS: Runs = Runs::new();
        RUNS.cancel();
        RUNS.prepare();
        let old = RUNS.run(LONG, |token| {
            assert!(!token.load(Ordering::Acquire));
            RUNS.cancel();
            assert!(token.load(Ordering::Acquire));
            token.clone()
        });
        RUNS.prepare();
        RUNS.run(LONG, |token| {
            old.store(true, Ordering::Release);
            assert!(!token.load(Ordering::Acquire));
        });
    }

    #[test]
    fn a_cancellation_before_the_worker_starts_is_kept() {
        let runs = Runs::new();
        runs.prepare();
        runs.cancel();
        assert!(runs.run(LONG, |token| token.load(Ordering::Acquire)));
    }

    #[test]
    fn a_pass_over_its_limit_is_told_to_stop() {
        let runs = Runs::new();
        runs.prepare();
        runs.run(Duration::from_millis(5), |token| wait_until_set(token));
    }

    #[test]
    fn a_finished_pass_never_reaches_its_limit() {
        let runs = Runs::new();
        runs.prepare();
        let token = runs.run(Duration::from_millis(50), Arc::clone);
        std::thread::sleep(Duration::from_millis(100));
        assert!(!token.load(Ordering::Acquire));
    }

    #[test]
    fn without_android_nothing_is_scheduled() {
        let job = PeriodicJob::new("dev.example.ExampleNewsJobService");
        assert!(!job.schedule(&Schedule {
            interval: LONG,
            network: Network::Unmetered,
            charging: true,
        }));
        job.cancel();
    }
}
