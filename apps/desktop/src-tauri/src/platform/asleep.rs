//! How long the computer has spent asleep since it booted, for seeing a wake
//! (`crate::quiet::slept`): a clock that runs through sleep minus one that stops for it, both
//! monotonic, so a wall-clock change, a stalled runtime or a late timer adds nothing. `None`
//! when it can't be read: then no wake is ever seen.

use std::time::Duration;

#[cfg(unix)]
fn clock(id: libc::clockid_t) -> Option<Duration> {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `ts` is a valid timespec for `clock_gettime` to fill.
    if unsafe { libc::clock_gettime(id, &mut ts) } != 0 {
        return None;
    }
    Some(Duration::new(u64::try_from(ts.tv_sec).ok()?, u32::try_from(ts.tv_nsec).ok()?))
}

/// Time spent asleep since boot: `CLOCK_MONOTONIC_RAW` runs through sleep, `CLOCK_UPTIME_RAW`
/// stops for it; both count the same ticks, with no time or rate adjustments.
#[cfg(target_os = "macos")]
pub fn time_asleep() -> Option<Duration> {
    // The clock that stops first, so the difference can only come out a hair longer.
    let awake = clock(libc::CLOCK_UPTIME_RAW)?;
    let total = clock(libc::CLOCK_MONOTONIC_RAW)?;
    Some(total.saturating_sub(awake))
}

/// Time spent asleep since boot: `CLOCK_BOOTTIME` runs through suspend, `CLOCK_MONOTONIC`
/// stops for it.
#[cfg(target_os = "linux")]
pub fn time_asleep() -> Option<Duration> {
    let awake = clock(libc::CLOCK_MONOTONIC)?;
    let total = clock(libc::CLOCK_BOOTTIME)?;
    Some(total.saturating_sub(awake))
}

/// Time spent asleep or hibernating since boot: the interrupt time runs through both, the
/// unbiased interrupt time stops for them. Both count 100 ns units.
#[cfg(target_os = "windows")]
pub fn time_asleep() -> Option<Duration> {
    use windows::Win32::System::WindowsProgramming::{
        QueryInterruptTime, QueryUnbiasedInterruptTime,
    };
    let mut awake = 0u64;
    // SAFETY: `awake` is a valid u64 for the call to fill.
    if !unsafe { QueryUnbiasedInterruptTime(&mut awake) }.as_bool() {
        return None;
    }
    // SAFETY: no arguments; reads the interrupt time.
    let total = unsafe { QueryInterruptTime() };
    Some(Duration::from_micros(total.saturating_sub(awake) / 10))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_asleep_reads_and_never_runs_away() {
        let first = time_asleep().expect("readable");
        std::thread::sleep(Duration::from_millis(50));
        let second = time_asleep().expect("readable");
        // Awake the whole time: well under a second more, whatever the wall clock did.
        assert!(second.saturating_sub(first) < Duration::from_secs(1), "{first:?} → {second:?}");
    }
}
