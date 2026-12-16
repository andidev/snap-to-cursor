//! How long the computer has gone without keyboard or mouse input, for the quiet-moment rule
//! (`crate::quiet`). `None` whenever it can't be read: the rule then never calls a moment quiet.
//! May block on D-Bus (Linux); call it from `spawn_blocking`.

/// Whole seconds since the last keyboard or mouse input in this login session.
#[cfg(target_os = "macos")]
pub fn idle_seconds() -> Option<u64> {
    use objc2_core_graphics::{CGEventSource, CGEventSourceStateID, CGEventType};
    // `kCGAnyInputEventType`, which the bindings don't name: `~0`.
    let any_input = CGEventType(!0);
    let secs = CGEventSource::seconds_since_last_event_type(
        CGEventSourceStateID::CombinedSessionState,
        any_input,
    );
    (secs.is_finite() && secs >= 0.0).then_some(secs as u64)
}

/// Whole seconds since the last keyboard or mouse input in this login session.
#[cfg(target_os = "windows")]
pub fn idle_seconds() -> Option<u64> {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `info` is a valid LASTINPUTINFO with `cbSize` set, as the call requires.
    if !unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        return None;
    }
    // SAFETY: no arguments; reads the tick counter.
    let now = unsafe { GetTickCount() };
    // Both are 32-bit millisecond ticks that wrap every ~49.7 days.
    Some(u64::from(now.wrapping_sub(info.dwTime)) / 1000)
}

/// Whole seconds since the last keyboard or mouse input in this login session: GNOME's Mutter
/// idle monitor, else the freedesktop ScreenSaver service (KDE and others), else `None`.
#[cfg(target_os = "linux")]
pub fn idle_seconds() -> Option<u64> {
    use super::linux::{dbus_block_on, within, DBUS_TIMEOUT};

    let ms = within(DBUS_TIMEOUT, || {
        dbus_block_on(async {
            let conn = zbus::Connection::session().await.ok()?;
            let mutter = conn
                .call_method(
                    Some("org.gnome.Mutter.IdleMonitor"),
                    "/org/gnome/Mutter/IdleMonitor/Core",
                    Some("org.gnome.Mutter.IdleMonitor"),
                    "GetIdletime",
                    &(),
                )
                .await
                .ok()
                .and_then(|m| m.body().deserialize::<u64>().ok());
            if mutter.is_some() {
                return mutter;
            }
            // Milliseconds on KDE; some older services answered seconds. Reading it as
            // milliseconds can only make the idle time look shorter, never longer.
            conn.call_method(
                Some("org.freedesktop.ScreenSaver"),
                "/org/freedesktop/ScreenSaver",
                Some("org.freedesktop.ScreenSaver"),
                "GetSessionIdleTime",
                &(),
            )
            .await
            .ok()
            .and_then(|m| m.body().deserialize::<u32>().ok())
            .map(u64::from)
        })
    })
    .flatten()?;
    Some(ms / 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// By hand, right after touching the keyboard or mouse (macOS, Windows, GNOME):
    /// `cargo test --lib idle_seconds_reads_this_session -- --ignored`.
    #[test]
    #[ignore = "reads this session's real input; run by hand"]
    fn idle_seconds_reads_this_session() {
        let idle = idle_seconds().expect("idle time is readable");
        assert!(idle < 60, "idle {idle} s right after input");
    }
}
