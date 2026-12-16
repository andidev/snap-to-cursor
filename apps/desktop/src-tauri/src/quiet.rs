//! When an update may restart the app by itself: a pure rule over how long the computer has
//! gone without keyboard or mouse input ([`crate::platform::idle_seconds`]). An idle time that
//! can't be read is never quiet, so nothing restarts on guesswork.

use std::time::Duration;

use crate::busy::Moment;

/// How long without input counts as the owner having stepped away.
pub const IDLE_AFTER: Duration = Duration::from_secs(600);

/// Whether `moment` is quiet. `idle` is the time since the last input (`None`: unknown),
/// `since_start` the monotonic time since the app started, `since_wake` the time since the
/// computer last woke (`None`: no wake seen).
///
/// - Launch: no input since the app started.
/// - Idle: no input for [`IDLE_AFTER`].
/// - Wake: no input since the computer woke.
pub fn is_quiet(
    moment: Moment,
    idle: Option<Duration>,
    since_start: Duration,
    since_wake: Option<Duration>,
) -> bool {
    let Some(idle) = idle else {
        return false;
    };
    match moment {
        Moment::Launch => idle >= since_start,
        Moment::Idle => idle >= IDLE_AFTER,
        Moment::Wake => since_wake.is_some_and(|w| idle >= w),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    #[test]
    fn launch_is_quiet_only_with_no_input_since_start() {
        assert!(is_quiet(Moment::Launch, Some(secs(45)), secs(40), None));
        assert!(!is_quiet(Moment::Launch, Some(secs(5)), secs(40), None));
    }

    #[test]
    fn idle_needs_ten_minutes() {
        assert!(!is_quiet(Moment::Idle, Some(secs(599)), secs(3600), None));
        assert!(is_quiet(Moment::Idle, Some(secs(600)), secs(3600), None));
    }

    #[test]
    fn wake_is_quiet_until_the_first_input() {
        assert!(is_quiet(
            Moment::Wake,
            Some(secs(31)),
            secs(3600),
            Some(secs(30))
        ));
        assert!(!is_quiet(
            Moment::Wake,
            Some(secs(3)),
            secs(3600),
            Some(secs(30))
        ));
        assert!(!is_quiet(Moment::Wake, Some(secs(31)), secs(3600), None));
    }

    #[test]
    fn unknown_idle_is_never_quiet() {
        for moment in [Moment::Launch, Moment::Idle, Moment::Wake] {
            assert!(!is_quiet(moment, None, secs(0), Some(secs(0))));
        }
    }

    #[test]
    fn sleep_after_login_is_not_launch_quiet_by_itself() {
        assert!(!is_quiet(
            Moment::Launch,
            Some(secs(20)),
            secs(3 * 3600),
            None
        ));
    }
}
