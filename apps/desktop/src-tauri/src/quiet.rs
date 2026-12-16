//! When an update may restart the app by itself: a pure rule over how long the computer has
//! gone without keyboard or mouse input ([`crate::platform::idle_seconds`]). An idle time that
//! can't be read is never quiet, so nothing restarts on guesswork.

use std::time::Duration;

use crate::busy::Moment;

/// How long without input counts as the owner having stepped away.
pub const IDLE_AFTER: Duration = Duration::from_secs(600);

/// How long after a sleep is seen the wake moment lasts; after that, idle takes over.
pub const WAKE_WINDOW: Duration = Duration::from_secs(2 * 60);
/// More time asleep than this between two probes means the computer slept in between.
const SLEPT_AFTER: Duration = Duration::from_secs(30);

/// Whether the computer slept between two probes, from the time it had spent asleep at each
/// ([`crate::platform::time_asleep`]). Only time asleep counts, so a wall-clock change, a
/// stalled runtime or a late timer is never a wake; unreadable on either side, neither is.
pub fn slept(before: Option<Duration>, now: Option<Duration>) -> bool {
    match (before, now) {
        (Some(before), Some(now)) => now.saturating_sub(before) > SLEPT_AFTER,
        _ => false,
    }
}

/// At the wake moment, the least time without input that counts as quiet, however soon after
/// the wake was seen: a reading taken right then can't tell the waking input from typing.
const WAKE_FLOOR: Duration = Duration::from_secs(3);

/// Whether the wake moment is still on, `since_wake` after the sleep was seen: within
/// [`WAKE_WINDOW`] and no input since. Unknown idle time ends it. Unlike [`is_quiet`] it needs
/// no [`WAKE_FLOOR`]: the input that woke the computer came before the wake was seen.
pub fn wake_still_on(since_wake: Duration, idle: Option<Duration>) -> bool {
    since_wake <= WAKE_WINDOW && idle.is_some_and(|idle| idle >= since_wake)
}

/// Whether `moment` is quiet. `idle` is the time since the last input (`None`: unknown),
/// `since_start` the monotonic time since the app started, `since_wake` the time since a sleep
/// was seen (`None`: no wake seen). The wake is seen a few seconds after it happens, so the
/// input that woke the computer comes before it and doesn't count.
///
/// - Launch: no input since the app started.
/// - Idle: no input for [`IDLE_AFTER`].
/// - Wake: no input since the computer woke, and none for at least [`WAKE_FLOOR`].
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
        Moment::Wake => since_wake.is_some_and(|w| idle >= w.max(WAKE_FLOOR)),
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
    fn only_time_asleep_between_probes_is_a_sleep() {
        // A wall-clock step, a stalled runtime or a late timer adds no time asleep.
        assert!(!slept(Some(secs(100)), Some(secs(100))));
        assert!(!slept(Some(secs(100)), Some(secs(130))));
        assert!(slept(Some(secs(100)), Some(secs(131))));
        assert!(slept(Some(secs(0)), Some(secs(8 * 3600))));
        // Readings that jitter backwards are no sleep.
        assert!(!slept(Some(secs(100)), Some(secs(99))));
        // Unreadable on either side: never a wake.
        assert!(!slept(None, Some(secs(8 * 3600))));
        assert!(!slept(Some(secs(0)), None));
    }

    #[test]
    fn a_wake_needs_a_few_seconds_without_input() {
        // Seen a moment ago with input a second before: the owner may be typing.
        assert!(!is_quiet(Moment::Wake, Some(secs(1)), secs(3600), Some(Duration::ZERO)));
        assert!(!is_quiet(Moment::Wake, Some(secs(2)), secs(3600), Some(Duration::from_millis(300))));
        assert!(is_quiet(Moment::Wake, Some(secs(3)), secs(3600), Some(Duration::ZERO)));
        // The moment stays on, though: the waking input came before it was seen.
        assert!(wake_still_on(Duration::ZERO, Some(secs(1))));
    }

    #[test]
    fn wake_counts_from_the_detection() {
        // No input since the sleep was seen: the waking keypress came before it.
        assert!(is_quiet(Moment::Wake, Some(secs(20)), secs(3600), Some(secs(20))));
        assert!(wake_still_on(secs(20), Some(secs(20))));
        // Input since: the wake moment is over.
        assert!(!is_quiet(Moment::Wake, Some(secs(4)), secs(3600), Some(secs(20))));
        assert!(!wake_still_on(secs(20), Some(secs(4))));
        // Two minutes on, it is over even with no input: idle takes it from there.
        assert!(wake_still_on(WAKE_WINDOW, Some(WAKE_WINDOW)));
        assert!(!wake_still_on(WAKE_WINDOW + secs(1), Some(secs(3600))));
        // Unknown idle time never keeps it on.
        assert!(!wake_still_on(secs(20), None));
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
