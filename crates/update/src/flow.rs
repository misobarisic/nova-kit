//! The updater as one controller: automatic and manual checks, the notice,
//! the dialog and the platform's download → verify → handoff. Everything the
//! user sees goes through [`Host`], which each application implements for its
//! window; the controller itself never touches a UI toolkit.
//!
//! Threading: [`Updater`] lives on the UI thread (it is `Rc`-shared by the
//! application's callbacks). The release request and the download run on
//! workers that only send messages; [`Updater::tick`], driven by an
//! application timer every ~200 ms, receives them and updates the host.
//!
//! Dialog phases (`Host::set_dialog`): 0 asks (Update / Later / Skip this
//! version), 1 downloads (Cancel), 2 waits for Android's "install unknown
//! apps" (Open settings / Cancel), 3 has handed over (Install / Close), 4
//! failed (Try again / Close), 5 cannot update here (Open release page /
//! Close), 6 updated in place (Restart now / Later). The dialog reports the
//! pressed button by position ([`Updater::dialog_action`]).
use crate::Product;
use crate::assets::{self, Choice};
use crate::net::{self, Response};
use crate::preflight::Reason;
use crate::release::{Release, plain_notes};
use crate::state::{DAY, LocalState, idle_status, status};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const NOTES_LIMIT: usize = 1200;

/// Fixed texts the controller shows; the application translates them. The
/// English wording each stands for is on the variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Text {
    /// "This release has no file for {app}'s in-app updater."
    NoFile,
    /// "{app} can't update itself here."
    CantUpdateHere,
    /// "{app} can't update itself here. The release page was opened."
    CantUpdateReleaseOpened,
    /// "The folder can't be written to, so {app} can't update itself here."
    NotWritable,
    /// "Not enough free disk space for the update."
    NoSpaceDisk,
    /// "Not enough free storage for the update." (Android)
    NoSpaceStorage,
    /// "The update could not be downloaded."
    DownloadFailed,
    /// "The update could not be downloaded. Check your connection and try again."
    DownloadFailedRetry,
    /// "The download did not match the release. Try again."
    VerifyFailed,
    /// "Allow {app} to install apps in Android settings, then come back."
    AllowInstall,
    /// "Android's installer is ready. Confirm there to finish updating."
    InstallerReady,
    /// "Could not start Android's installer."
    InstallerFailed,
    /// "Restarting {app} to finish the update…"
    Restarting,
    /// "Could not start the update. Try again."
    StartFailed,
    /// "{app} was updated. Restart to use the new version."
    Updated,
}

/// What the controller needs from the application. Every call is made on the
/// UI thread.
pub trait Host {
    /// The stored [`LocalState`] JSON, if any (a device-local key).
    fn load(&self) -> Option<String>;
    fn store(&self, json: &str);
    /// Checks run only while the app is in the foreground.
    fn foreground(&self) -> bool;
    /// No unprompted notice or dialog now (playback, onboarding, …).
    fn busy(&self) -> bool;
    /// A newer release exists (and its tag), for About and the notice.
    fn set_available(&self, available: bool, latest: &str);
    /// About's status line, one of [`crate::state::status`].
    fn set_status(&self, status: i32);
    fn set_automatic(&self, enabled: bool);
    /// About's beta-channel switch; ignored by applications without one.
    fn set_beta(&self, _enabled: bool) {}
    /// The passive notice, used where the app can't update itself.
    fn set_notice_visible(&self, visible: bool);
    fn set_dialog_visible(&self, visible: bool);
    fn set_dialog(&self, phase: i32, message: &str);
    fn set_dialog_notes(&self, notes: &str);
    fn set_progress(&self, fraction: f32);
    fn text(&self, text: Text) -> String;
    /// "Downloading… 12 of 48 MB".
    fn progress_text(&self, done: u64, total: u64) -> String;
    fn open_url(&self, url: &str);
    /// Quit the event loop: a helper or the new version takes over.
    fn quit(&self);
}

type CheckResult = Result<Option<(Release, Option<String>)>, net::Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    Cancelled,
    Download,
    Verify,
}

enum Msg {
    Progress(u64, u64),
    Done,
    Failed(Failure),
}

struct Job {
    rx: Receiver<Msg>,
    cancel: Arc<AtomicBool>,
    choice: Choice,
    dir: PathBuf,
}

/// What giving the verified download to the system came to.
#[allow(dead_code)] // each platform builds only some of these
enum Handoff {
    /// The installer has it.
    Started(Text),
    /// A helper takes over once this process quits (Windows).
    Quit(Text),
    /// The new version is in place; offer a restart (AppImage).
    Restart(Text),
    Failed(Text),
}

pub struct Updater<H: Host> {
    product: Product,
    host: H,
    state: RefCell<LocalState>,
    checking: Cell<bool>,
    /// A check succeeded this session; a cached release alone must not
    /// claim "up to date".
    verified: Cell<bool>,
    pending: RefCell<Option<(Receiver<CheckResult>, bool)>>,
    in_app: bool,
    job: RefCell<Option<Job>>,
    /// The verified download and its directory, waiting for the handoff.
    ready: RefCell<Option<(Choice, PathBuf)>>,
    phase: Cell<i32>,
    last_round: Cell<Option<Instant>>,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl<H: Host + 'static> Updater<H> {
    /// Loads the stored state, removes leftovers of an earlier update and
    /// publishes the cached release. Call [`Updater::tick`] from a repeating
    /// ~200 ms timer afterwards.
    pub fn new(product: Product, host: H) -> Rc<Self> {
        let state = LocalState::load(host.load().as_deref());
        platform::sweep(&product);
        let updater = Rc::new(Self {
            in_app: platform::available(),
            product,
            host,
            state: RefCell::new(state),
            checking: Cell::new(false),
            verified: Cell::new(false),
            pending: RefCell::new(None),
            job: RefCell::new(None),
            ready: RefCell::new(None),
            phase: Cell::new(0),
            last_round: Cell::new(None),
        });
        updater
            .host
            .set_automatic(updater.state.borrow().automatic());
        updater.host.set_beta(updater.state.borrow().beta);
        updater.publish();
        updater
    }

    /// This install can download and install releases itself (Android, the
    /// Windows portable zip, an AppImage); otherwise the notice opens the
    /// release page.
    pub fn in_app(&self) -> bool {
        self.in_app
    }

    pub fn host(&self) -> &H {
        &self.host
    }

    fn save(&self) {
        if let Ok(json) = serde_json::to_string(&*self.state.borrow()) {
            self.host.store(&json);
        }
    }

    fn available(&self) -> bool {
        let state = self.state.borrow();
        state
            .release
            .as_ref()
            .is_some_and(|r| r.on_channel(state.beta) && r.newer_than(self.product.version))
    }

    fn publish(&self) {
        let available = self.available();
        let state = self.state.borrow();
        self.host.set_available(
            available,
            state
                .release
                .as_ref()
                .map(|r| r.tag_name.as_str())
                .unwrap_or_default(),
        );
        if !self.checking.get() {
            self.host.set_status(idle_status(
                available,
                state.release.is_some(),
                self.verified.get(),
            ));
        }
    }

    fn notice(self: &Rc<Self>, now: u64, manual: bool) {
        let available = self.available();
        let mut state = self.state.borrow_mut();
        if available
            && (manual
                || (self.product.release_build
                    && state.automatic()
                    && !state.is_skipped()
                    && now >= state.notice_after))
        {
            state.notice_after = now.saturating_add(DAY);
            drop(state);
            self.save();
            if self.in_app {
                // The app can update itself: straight to the dialog.
                self.open_dialog();
                return;
            }
            self.host.set_notice_visible(true);
        }
    }

    /// About's "Check for updates" (`manual`) and the automatic daily check.
    pub fn check(self: &Rc<Self>, manual: bool) {
        let now = now_secs();
        if self.checking.get() || !self.host.foreground() {
            return;
        }
        if !self
            .state
            .borrow()
            .due(now, manual, self.product.release_build)
        {
            if manual {
                self.host.set_status(status::LATER);
            }
            return;
        }
        self.checking.set(true);
        self.host.set_status(status::CHECKING);
        let etag = {
            let mut state = self.state.borrow_mut();
            // Record attempts too, so offline restarts do not hammer GitHub.
            state.next_check = now.saturating_add(15 * 60);
            // A cached release without assets predates the installer: refetch it.
            state
                .etag
                .clone()
                .filter(|_| state.release.as_ref().is_some_and(|r| !r.assets.is_empty()))
        };
        self.save();
        let (tx, rx) = std::sync::mpsc::channel();
        *self.pending.borrow_mut() = Some((rx, manual));
        let product = self.product;
        let beta = self.state.borrow().beta;
        std::thread::spawn(move || {
            let result = net::fetch_latest(&product, beta, etag.as_deref()).and_then(|response| {
                match response {
                    Response::Unchanged => Ok(None),
                    Response::Release { body, etag } => Release::from_response(&body, beta)
                        .map(|release| Some((release, etag)))
                        .map_err(net::Error::new),
                }
            });
            let _ = tx.send(result);
        });
    }

    fn complete(self: &Rc<Self>) {
        let (result, manual) = {
            let pending = self.pending.borrow();
            let Some((rx, manual)) = pending.as_ref() else {
                return;
            };
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return,
                Err(_) => Err(net::Error::new("update worker stopped")),
            };
            (result, *manual)
        };
        self.pending.borrow_mut().take();
        self.checking.set(false);
        let now = now_secs();
        match result {
            Ok(release) => {
                let mut state = self.state.borrow_mut();
                if let Some((release, etag)) = release {
                    state.release = Some(release);
                    state.etag = etag;
                }
                state.next_check = now.saturating_add(DAY);
                state.retry_at = 0;
                drop(state);
                self.verified.set(true);
                self.publish();
                self.notice(now, manual);
            }
            Err(error) => {
                eprintln!(
                    "{}: update check failed: {}",
                    self.product.log_name(),
                    error.message
                );
                let mut state = self.state.borrow_mut();
                state.retry_at = error.retry_at.unwrap_or_default();
                state.next_check = state.next_check.max(state.retry_at);
                drop(state);
                self.host.set_status(if error.retry_at.is_some() {
                    status::LATER
                } else {
                    status::FAILED
                });
            }
        }
        self.save();
    }

    /// About's automatic-check switch.
    pub fn set_automatic(self: &Rc<Self>, enabled: bool) {
        self.state.borrow_mut().automatic = Some(enabled);
        self.host.set_automatic(enabled);
        if !enabled {
            self.host.set_notice_visible(false);
        }
        self.save();
        if enabled {
            self.check(false);
        }
    }

    /// About's beta-channel switch: forgets what the other channel offered (a
    /// running check or download included) and asks the new one at once.
    /// Leaving beta never downgrades; the install waits for a newer stable.
    pub fn set_beta(self: &Rc<Self>, enabled: bool) {
        if self.state.borrow().beta == enabled {
            return;
        }
        self.close();
        self.pending.borrow_mut().take();
        self.checking.set(false);
        self.verified.set(false);
        self.state.borrow_mut().switch_channel(enabled);
        self.host.set_beta(enabled);
        self.host.set_notice_visible(false);
        self.save();
        self.publish();
        self.check(true);
    }

    /// The notice's or About's "View release": the dialog where the app can
    /// update itself, else the release page.
    pub fn release_requested(self: &Rc<Self>) {
        if !self.available() {
            return;
        }
        if self.in_app {
            self.open_dialog();
            return;
        }
        let url = self
            .state
            .borrow()
            .release
            .as_ref()
            .and_then(|r| r.page_url(self.product.repo));
        if let Some(url) = url {
            self.host.set_notice_visible(false);
            self.host.open_url(&url);
        }
    }

    /// Drive from a repeating ~200 ms timer on the UI thread.
    pub fn tick(self: &Rc<Self>) {
        match self.phase.get() {
            1 => self.poll_download(),
            2 => self.poll_permission(),
            _ => {}
        }
        // Checks and notices once a second are plenty.
        let now = Instant::now();
        if self
            .last_round
            .get()
            .is_some_and(|last| now.duration_since(last) < Duration::from_secs(1))
        {
            return;
        }
        self.last_round.set(Some(now));
        self.complete();
        if !self.host.foreground() || self.host.busy() {
            return;
        }
        self.notice(now_secs(), false);
        self.check(false);
    }

    fn set_phase(&self, phase: i32, message: &str) {
        self.phase.set(phase);
        self.host.set_dialog(phase, message);
    }

    fn open_dialog(self: &Rc<Self>) {
        // A running download or a pending handoff keeps its state.
        if self.phase.get() == 0 {
            let notes = self
                .state
                .borrow()
                .release
                .as_ref()
                .and_then(|r| r.body.as_deref())
                .map(|b| plain_notes(b, NOTES_LIMIT))
                .unwrap_or_default();
            self.host.set_dialog_notes(&notes);
            self.host.set_progress(0.0);
            // Look before offering: no file for this device, a folder that
            // can't be written or too little space means no Update button.
            match self.blocked() {
                Some(reason) => self.set_phase(5, &self.host.text(reason)),
                None => self.set_phase(0, ""),
            }
        }
        self.host.set_notice_visible(false);
        self.host.set_dialog_visible(true);
    }

    fn close(&self) {
        if let Some(job) = self.job.borrow_mut().take() {
            job.cancel.store(true, Ordering::Relaxed);
        }
        self.ready.borrow_mut().take();
        self.set_phase(0, "");
        self.host.set_dialog_visible(false);
    }

    /// A dialog button, by position in the current phase.
    pub fn dialog_action(self: &Rc<Self>, index: i32) {
        match (self.phase.get(), index) {
            (0, 0) | (4, 0) => self.start(),
            (0, 2) => {
                let mut state = self.state.borrow_mut();
                state.skipped = state.release.as_ref().map(|r| r.tag_name.clone());
                drop(state);
                self.save();
                self.close();
            }
            (2, 0) => {
                platform::request_permission(&self.product);
            }
            (3, 0) => self.handoff(),
            (5, 0) => {
                let url = self
                    .state
                    .borrow()
                    .release
                    .as_ref()
                    .and_then(|r| r.page_url(self.product.repo));
                if let Some(url) = url {
                    self.host.open_url(&url);
                }
                self.close();
            }
            (6, 0) => {
                if platform::restart() {
                    self.host.quit();
                }
                self.close();
            }
            _ => self.close(),
        }
    }

    /// Why this device can't take the update itself, if it can't.
    fn blocked(&self) -> Option<Text> {
        let state = self.state.borrow();
        let release = state.release.as_ref()?;
        let Some(choice) = platform::choose(&self.product, release) else {
            return Some(Text::NoFile);
        };
        platform::preflight(&self.product, &choice).err()
    }

    fn start(self: &Rc<Self>) {
        if let Some(reason) = self.blocked() {
            self.set_phase(5, &self.host.text(reason));
            return;
        }
        if let Some(message) = platform::missing_permission(&self.product) {
            // Explain, send the user to the settings page, continue on return.
            platform::request_permission(&self.product);
            self.set_phase(2, &self.host.text(message));
            return;
        }
        let (choice, dir) = {
            let state = self.state.borrow();
            let Some(release) = state.release.as_ref() else {
                return;
            };
            (
                platform::choose(&self.product, release),
                platform::work_dir(&self.product, release),
            )
        };
        let (Some(mut choice), Some(dir)) = (choice, dir) else {
            self.set_phase(5, &self.host.text(Text::CantUpdateHere));
            return;
        };
        if assets::safe_file_name(&choice.name).is_none() {
            self.set_phase(4, &self.host.text(Text::DownloadFailed));
            return;
        }
        // Where the download lands may differ from the release's name.
        choice.name = platform::stage_name(&self.product, &choice.name);
        platform::clean(&self.product, &dir);
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        *self.job.borrow_mut() = Some(Job {
            rx,
            cancel: cancel.clone(),
            choice: choice.clone(),
            dir: dir.clone(),
        });
        self.host.set_progress(0.0);
        self.set_phase(1, &self.host.progress_text(0, choice.size));
        let product = self.product;
        std::thread::spawn(move || {
            let msg = match download_and_verify(&product, &choice, &dir, &cancel, &tx)
                .and_then(|()| platform::finish(&product, &choice, &dir))
            {
                Ok(()) => Msg::Done,
                Err(kind) => Msg::Failed(kind),
            };
            let _ = tx.send(msg);
        });
    }

    fn poll_permission(self: &Rc<Self>) {
        // Back from the "install unknown apps" screen with the switch on.
        if platform::missing_permission(&self.product).is_none() {
            if self.ready.borrow().is_some() {
                self.handoff();
            } else {
                self.start();
            }
        }
    }

    fn poll_download(self: &Rc<Self>) {
        let mut finished = None;
        {
            let job = self.job.borrow();
            let Some(job) = job.as_ref() else {
                return;
            };
            while let Ok(msg) = job.rx.try_recv() {
                match msg {
                    Msg::Progress(done, total) => {
                        self.host.set_progress(if total > 0 {
                            done as f32 / total as f32
                        } else {
                            0.0
                        });
                        self.host
                            .set_dialog(1, &self.host.progress_text(done, total));
                    }
                    other => {
                        finished = Some((other, (job.choice.clone(), job.dir.clone())));
                        break;
                    }
                }
            }
        }
        match finished {
            Some((Msg::Done, ready)) => {
                self.job.borrow_mut().take();
                *self.ready.borrow_mut() = Some(ready);
                self.handoff();
            }
            Some((Msg::Failed(kind), _)) => {
                self.job.borrow_mut().take();
                if kind != Failure::Cancelled {
                    let text = if kind == Failure::Verify {
                        Text::VerifyFailed
                    } else {
                        Text::DownloadFailedRetry
                    };
                    self.set_phase(4, &self.host.text(text));
                }
            }
            _ => {}
        }
    }

    /// Verified download in hand: let the platform take it (Android asks for
    /// the install permission first and shows its own confirmation; Windows
    /// restarts into the helper that swaps the files; the AppImage is already
    /// replaced and offers a restart).
    fn handoff(self: &Rc<Self>) {
        let Some((choice, dir)) = self.ready.borrow().clone() else {
            self.close();
            return;
        };
        match platform::handoff(&self.product, &choice, &dir) {
            Handoff::Started(text) => self.set_phase(3, &self.host.text(text)),
            Handoff::Quit(text) => {
                self.set_phase(3, &self.host.text(text));
                self.host.quit();
            }
            Handoff::Restart(text) => self.set_phase(6, &self.host.text(text)),
            Handoff::Failed(text) => self.set_phase(4, &self.host.text(text)),
        }
    }
}

/// Worker: download, then check size and (when published) SHA-256, then move
/// the file to its final name.
fn download_and_verify(
    product: &Product,
    choice: &Choice,
    dir: &Path,
    cancel: &AtomicBool,
    tx: &Sender<Msg>,
) -> Result<(), Failure> {
    use sha2::{Digest, Sha256};
    let part = dir.join(format!("{}.part", choice.name));
    let mut last = Instant::now();
    let result = net::download(
        product,
        &choice.url,
        &part,
        assets::MAX_BYTES,
        cancel,
        |done, total| {
            if last.elapsed() >= Duration::from_millis(150) {
                last = Instant::now();
                let _ = tx.send(Msg::Progress(done, total.max(choice.size)));
            }
        },
    );
    let cleanup = |error| {
        let _ = std::fs::remove_file(&part);
        error
    };
    let size = result.map_err(|e| {
        eprintln!(
            "{}: update download failed: {}",
            product.log_name(),
            e.message
        );
        cleanup(if cancel.load(Ordering::Relaxed) {
            Failure::Cancelled
        } else {
            Failure::Download
        })
    })?;
    if size != choice.size {
        return Err(cleanup(Failure::Verify));
    }
    if let Some(expected) = &choice.sha256 {
        let mut file = std::fs::File::open(&part).map_err(|_| cleanup(Failure::Download))?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0u8; 64 * 1024];
        loop {
            match std::io::Read::read(&mut file, &mut buffer) {
                Ok(0) => break,
                Ok(n) => hasher.update(&buffer[..n]),
                Err(_) => return Err(cleanup(Failure::Download)),
            }
        }
        let actual: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if &actual != expected {
            return Err(cleanup(Failure::Verify));
        }
    }
    std::fs::rename(&part, dir.join(&choice.name)).map_err(|_| cleanup(Failure::Download))
}

/// Text for a failed folder check.
#[allow(dead_code)] // unused where nothing can update itself
fn reason_text(reason: Reason, no_space: Text) -> Text {
    match reason {
        Reason::NotWritable => Text::NotWritable,
        Reason::NoSpace => no_space,
    }
}

#[cfg(all(target_os = "android", feature = "jni"))]
mod platform {
    use super::{Failure, Handoff, Text, reason_text};
    use crate::assets::{self, Choice};
    use crate::release::Release;
    use crate::{Product, android, preflight};
    use std::path::{Path, PathBuf};

    pub fn available() -> bool {
        true
    }

    /// The APK matching the device's ABIs, else the universal one.
    pub fn choose(product: &Product, release: &Release) -> Option<Choice> {
        assets::choose_apk(product, &release.assets, &android::device_abis(product))
    }

    /// Where the download goes; the provider serves exactly this directory.
    pub fn work_dir(product: &Product, _release: &Release) -> Option<PathBuf> {
        android::updates_dir(product)
    }

    /// The cache directory must have room for the APK.
    pub fn preflight(product: &Product, choice: &Choice) -> Result<(), Text> {
        let dir = android::updates_dir(product).ok_or(Text::CantUpdateHere)?;
        preflight::check_dir(&dir, choice.size, 1).map_err(|r| reason_text(r, Text::NoSpaceStorage))
    }

    pub fn missing_permission(product: &Product) -> Option<Text> {
        (!android::can_install(product)).then_some(Text::AllowInstall)
    }

    pub fn request_permission(product: &Product) -> bool {
        android::open_install_settings(product)
    }

    pub fn stage_name(_product: &Product, name: &str) -> String {
        name.to_string()
    }

    pub fn clean(_product: &Product, dir: &Path) {
        preflight::clear_dir(dir);
    }

    /// Nothing to unpack: a verified APK is ready as downloaded.
    pub fn finish(_product: &Product, _choice: &Choice, _dir: &Path) -> Result<(), Failure> {
        Ok(())
    }

    pub fn handoff(product: &Product, choice: &Choice, _dir: &Path) -> Handoff {
        if !android::can_install(product) {
            request_permission(product);
            return Handoff::Failed(Text::AllowInstall);
        }
        if android::start_installer(product, &choice.name) {
            Handoff::Started(Text::InstallerReady)
        } else {
            Handoff::Failed(Text::InstallerFailed)
        }
    }

    pub fn restart() -> bool {
        false
    }

    pub fn sweep(product: &Product) {
        android::sweep(product);
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::{Failure, Handoff, Text, reason_text};
    use crate::assets::{self, Choice};
    use crate::release::Release;
    use crate::{Product, appimage};
    use std::path::{Path, PathBuf};

    /// Only an AppImage updates itself; packages keep the notice.
    pub fn available() -> bool {
        appimage::appimage().is_some()
    }

    pub fn choose(product: &Product, release: &Release) -> Option<Choice> {
        assets::choose_appimage(product, &release.assets, std::env::consts::ARCH)
    }

    pub fn work_dir(_product: &Product, _release: &Release) -> Option<PathBuf> {
        appimage::work_dir()
    }

    /// The folder takes new files and the new copy fits beside the old one.
    pub fn preflight(_product: &Product, choice: &Choice) -> Result<(), Text> {
        let file = appimage::appimage().ok_or(Text::CantUpdateHere)?;
        appimage::replaceable(&file, choice.size).map_err(|r| reason_text(r, Text::NoSpaceDisk))
    }

    pub fn missing_permission(_product: &Product) -> Option<Text> {
        None
    }

    pub fn request_permission(_product: &Product) -> bool {
        false
    }

    /// Hidden, per-process temp name beside the AppImage.
    pub fn stage_name(product: &Product, _name: &str) -> String {
        appimage::stage_name(product)
    }

    /// Only our own stale temp files: this directory is the user's.
    pub fn clean(product: &Product, dir: &Path) {
        appimage::clean(product, dir);
    }

    /// Replace `$APPIMAGE` with the verified temp file, keeping the old mode.
    pub fn finish(_product: &Product, choice: &Choice, dir: &Path) -> Result<(), Failure> {
        appimage::finish(dir, &choice.name).map_err(|error| {
            eprintln!("update: could not replace the AppImage: {error}");
            Failure::Download
        })
    }

    pub fn handoff(_product: &Product, _choice: &Choice, _dir: &Path) -> Handoff {
        Handoff::Restart(Text::Updated)
    }

    /// Start the (now new) AppImage; the caller quits this one.
    pub fn restart() -> bool {
        match appimage::relaunch() {
            Ok(()) => true,
            Err(error) => {
                eprintln!("update: could not restart: {error}");
                false
            }
        }
    }

    pub fn sweep(product: &Product) {
        appimage::sweep(product);
    }
}

#[cfg(windows)]
mod platform {
    use super::{Failure, Handoff, Text, reason_text};
    use crate::assets::{self, Choice};
    use crate::release::Release;
    use crate::{Product, preflight, swap};
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};

    fn install_dir() -> Option<PathBuf> {
        std::env::current_exe().ok()?.parent().map(PathBuf::from)
    }

    pub fn available() -> bool {
        true
    }

    pub fn choose(product: &Product, release: &Release) -> Option<Choice> {
        assets::choose_windows_zip(product, &release.assets)
    }

    /// `<install>\.update-<tag>`, created now after sweeping leftovers of
    /// earlier attempts.
    pub fn work_dir(_product: &Product, release: &Release) -> Option<PathBuf> {
        let install = install_dir()?;
        swap::cleanup(&install);
        let dir = install.join(swap::staging_name(&release.tag_name)?);
        std::fs::create_dir_all(&dir).ok()?;
        Some(dir)
    }

    /// The install folder must take new files (Program Files doesn't) and
    /// hold the zip plus its unpacked copy.
    pub fn preflight(_product: &Product, choice: &Choice) -> Result<(), Text> {
        let install = install_dir().ok_or(Text::CantUpdateHere)?;
        preflight::check_dir(&install, choice.size, 3)
            .map_err(|r| reason_text(r, Text::NoSpaceDisk))
    }

    pub fn missing_permission(_product: &Product) -> Option<Text> {
        None
    }

    pub fn request_permission(_product: &Product) -> bool {
        false
    }

    pub fn stage_name(_product: &Product, name: &str) -> String {
        name.to_string()
    }

    pub fn clean(_product: &Product, dir: &Path) {
        preflight::clear_dir(dir);
    }

    /// Unpack the verified zip next to itself and drop the archive.
    pub fn finish(product: &Product, choice: &Choice, dir: &Path) -> Result<(), Failure> {
        let zip = dir.join(&choice.name);
        let result = swap::extract(&zip, dir, product.windows_required);
        let _ = std::fs::remove_file(&zip);
        result.map_err(|error| {
            eprintln!("{}: update unpack failed: {error}", product.log_name());
            Failure::Verify
        })
    }

    /// Start the new executable as the swap helper; the caller then quits so
    /// it can proceed.
    pub fn handoff(product: &Product, _choice: &Choice, dir: &Path) -> Handoff {
        let Some(install) = install_dir() else {
            return Handoff::Failed(Text::CantUpdateReleaseOpened);
        };
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        let started = std::process::Command::new(dir.join(product.windows_exe))
            .current_dir(dir)
            .arg("--apply-update")
            .arg(dir)
            .arg(&install)
            .arg(std::process::id().to_string())
            .arg(product.version)
            .creation_flags(DETACHED_PROCESS)
            .spawn();
        match started {
            Ok(_) => Handoff::Quit(Text::Restarting),
            Err(error) => {
                eprintln!(
                    "{}: could not start the update helper: {error}",
                    product.log_name()
                );
                Handoff::Failed(Text::StartFailed)
            }
        }
    }

    pub fn restart() -> bool {
        false
    }

    /// Leftovers of a finished update (`*.old`, the staging folder); the swap
    /// helper may still be exiting, so wait a moment.
    pub fn sweep(_product: &Product) {
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(10));
            if let Some(dir) = install_dir() {
                swap::cleanup(&dir);
            }
        });
    }
}

/// Elsewhere (and on Android without the `jni` feature) nothing updates
/// itself: the notice opens the release page.
#[cfg(not(any(
    all(target_os = "android", feature = "jni"),
    target_os = "linux",
    windows
)))]
mod platform {
    use super::{Failure, Handoff, Text};
    use crate::Product;
    use crate::assets::Choice;
    use crate::release::Release;
    use std::path::{Path, PathBuf};

    pub fn available() -> bool {
        false
    }
    pub fn choose(_product: &Product, _release: &Release) -> Option<Choice> {
        None
    }
    pub fn work_dir(_product: &Product, _release: &Release) -> Option<PathBuf> {
        None
    }
    pub fn preflight(_product: &Product, _choice: &Choice) -> Result<(), Text> {
        Err(Text::CantUpdateHere)
    }
    pub fn missing_permission(_product: &Product) -> Option<Text> {
        None
    }
    pub fn request_permission(_product: &Product) -> bool {
        false
    }
    pub fn stage_name(_product: &Product, name: &str) -> String {
        name.to_string()
    }
    pub fn clean(_product: &Product, _dir: &Path) {}
    pub fn finish(_product: &Product, _choice: &Choice, _dir: &Path) -> Result<(), Failure> {
        Err(Failure::Download)
    }
    pub fn handoff(_product: &Product, _choice: &Choice, _dir: &Path) -> Handoff {
        Handoff::Failed(Text::CantUpdateHere)
    }
    pub fn restart() -> bool {
        false
    }
    pub fn sweep(_product: &Product) {}
}
