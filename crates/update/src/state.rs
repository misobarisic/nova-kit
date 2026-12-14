//! The device-local check state, stored by the application as JSON (Nova:
//! `updates:v1`). Never synced: whether to check and what to skip is a
//! per-device choice.
use crate::release::Release;
use serde::{Deserialize, Serialize};

pub const DAY: u64 = 24 * 60 * 60;
/// What the application may keep: a larger stored blob is ignored.
pub const MAX_STORED: usize = 48 * 1024;

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub struct LocalState {
    pub automatic: Option<bool>,
    /// The beta channel: pre-releases are offered as well.
    pub beta: bool,
    pub next_check: u64,
    pub retry_at: u64,
    pub notice_after: u64,
    pub etag: Option<String>,
    pub release: Option<Release>,
    /// Tag the user chose to skip: no unprompted notice or dialog for it.
    pub skipped: Option<String>,
}

impl LocalState {
    /// The stored JSON, or a fresh state when it is missing, oversized or
    /// unreadable.
    pub fn load(json: Option<&str>) -> Self {
        json.filter(|s| s.len() <= MAX_STORED)
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default()
    }

    pub fn automatic(&self) -> bool {
        self.automatic.unwrap_or(true)
    }

    /// The channels are separate requests: the other one's cached release and
    /// ETag go, and the next check is due. A GitHub cooldown still holds.
    pub fn switch_channel(&mut self, beta: bool) {
        self.beta = beta;
        self.release = None;
        self.etag = None;
        self.next_check = 0;
        self.notice_after = 0;
    }

    pub fn is_skipped(&self) -> bool {
        matches!((&self.skipped, &self.release), (Some(skipped), Some(release)) if *skipped == release.tag_name)
    }

    pub fn due(&self, now: u64, manual: bool, is_release: bool) -> bool {
        now >= self.retry_at
            && (manual || (is_release && self.automatic() && now >= self.next_check))
    }
}

/// About's status line: 0 neutral, 1 checking, 2 up to date, 3 available,
/// 4 failed, 5 try later (GitHub cooldown or a check made moments ago).
pub mod status {
    pub const IDLE: i32 = 0;
    pub const CHECKING: i32 = 1;
    pub const UP_TO_DATE: i32 = 2;
    pub const AVAILABLE: i32 = 3;
    pub const FAILED: i32 = 4;
    pub const LATER: i32 = 5;
}

/// Idle status: a cached release only proves "up to date" once a check
/// succeeded this session.
pub fn idle_status(available: bool, has_release: bool, verified: bool) -> i32 {
    if available {
        status::AVAILABLE
    } else if has_release && verified {
        status::UP_TO_DATE
    } else {
        status::IDLE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str) -> Release {
        Release {
            tag_name: tag.into(),
            draft: false,
            prerelease: false,
            body: None,
            assets: Vec::new(),
        }
    }

    #[test]
    fn a_skipped_version_stays_skipped_only_for_that_tag() {
        let mut state = LocalState {
            release: Some(release("v0.0.11")),
            skipped: Some("v0.0.11".into()),
            ..Default::default()
        };
        assert!(state.is_skipped());
        state.release = Some(release("v0.0.12"));
        assert!(!state.is_skipped());
    }

    #[test]
    fn automatic_checks_are_local_throttled_and_release_only() {
        let mut state = LocalState::default();
        assert!(state.due(100, false, true));
        assert!(!state.due(100, false, false));
        assert!(state.due(100, true, false));
        state.automatic = Some(false);
        assert!(!state.due(100, false, true));
        state.next_check = 500;
        assert!(state.due(100, true, false));
        state.retry_at = 200;
        assert!(!state.due(100, true, true));
        assert!(state.due(200, true, true));
    }

    #[test]
    fn switching_the_channel_forgets_the_other_channels_release() {
        let mut state = LocalState {
            etag: Some("W/1".into()),
            release: Some(release("v0.0.90-beta.1")),
            skipped: Some("v0.0.90-beta.1".into()),
            next_check: 500,
            retry_at: 200,
            beta: true,
            ..Default::default()
        };
        state.switch_channel(false);
        assert!(!state.beta && state.release.is_none() && state.etag.is_none());
        assert!(!state.due(100, true, true));
        assert!(state.due(200, false, true));
        assert_eq!(state.skipped.as_deref(), Some("v0.0.90-beta.1"));
        // Installs from before the channels are on stable.
        assert!(!LocalState::load(Some(r#"{"automatic":true}"#)).beta);
    }

    #[test]
    fn cached_release_is_not_up_to_date_before_a_check_this_session() {
        assert_eq!(idle_status(false, true, false), 0);
        assert_eq!(idle_status(false, true, true), 2);
        assert_eq!(idle_status(true, true, false), 3);
    }

    #[test]
    fn stored_state_survives_and_junk_resets() {
        let json = r#"{"automatic":false,"skipped":"v1.0.0"}"#;
        let state = LocalState::load(Some(json));
        assert!(!state.automatic());
        assert_eq!(state.skipped.as_deref(), Some("v1.0.0"));
        assert!(LocalState::load(Some("{not json")).automatic());
        assert!(LocalState::load(None).release.is_none());
        let huge = format!(r#"{{"skipped":"{}"}}"#, "x".repeat(MAX_STORED));
        assert!(LocalState::load(Some(&huge)).skipped.is_none());
    }
}
