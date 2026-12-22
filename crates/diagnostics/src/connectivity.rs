//! App-wide "you're offline" signal for the offline pill.
//!
//! A connected UDP socket sends nothing: `connect` only asks the OS for a
//! route, and fails at once with no usable interface (airplane mode, Wi-Fi
//! off, cable out). One cheap probe every few seconds on every platform, with
//! no child processes and no traffic. It cannot see a captive portal or a
//! router without upstream; those still surface as failed requests.
use std::net::UdpSocket;
use std::time::Duration;

const PROBE_EVERY: Duration = Duration::from_secs(4);

/// Any routable family counts: IPv4 or IPv6 public addresses (documentation
/// resolvers; nothing is ever sent to them).
fn has_route() -> bool {
    let v4 = UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect("1.1.1.1:53"));
    if v4.is_ok() {
        return true;
    }
    UdpSocket::bind("[::]:0")
        .and_then(|s| s.connect("[2606:4700:4700::1111]:53"))
        .is_ok()
}

/// Going offline needs two failed probes in a row (a route can blink during a
/// Wi-Fi handover); coming back is immediate.
#[derive(Default)]
struct Detector {
    published: Option<bool>,
    failures: u8,
}

impl Detector {
    /// Whether the app is offline, when that is news.
    fn probed(&mut self, online: bool) -> Option<bool> {
        self.failures = if online {
            0
        } else {
            self.failures.saturating_add(1)
        };
        let offline = self.failures >= 2;
        if self.published == Some(offline) || !(offline || online) {
            return None;
        }
        self.published = Some(offline);
        Some(offline)
    }
}

/// Start the probe thread. `publish` is called on it with `offline`, once at
/// the first clear answer and then on every change; it hops to the UI thread
/// itself and returns false to end the probe (the event loop is gone).
pub fn start(mut publish: impl FnMut(bool) -> bool + Send + 'static) {
    let spawned = crate::thread("connectivity").spawn(move || {
        let mut detector = Detector::default();
        loop {
            if let Some(offline) = detector.probed(has_route())
                && !publish(offline)
            {
                return;
            }
            std::thread::sleep(PROBE_EVERY);
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "connectivity probe unavailable");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_failures_mean_offline_and_one_success_means_online() {
        let mut detector = Detector::default();
        assert_eq!(detector.probed(true), Some(false));
        assert_eq!(detector.probed(true), None);
        assert_eq!(detector.probed(false), None, "a route can blink");
        assert_eq!(detector.probed(true), None);
        assert_eq!(detector.probed(false), None);
        assert_eq!(detector.probed(false), Some(true));
        assert_eq!(detector.probed(false), None);
        assert_eq!(detector.probed(true), Some(false));
    }

    #[test]
    fn a_start_without_a_route_is_published_too() {
        let mut detector = Detector::default();
        assert_eq!(detector.probed(false), None);
        assert_eq!(detector.probed(false), Some(true));
    }
}
