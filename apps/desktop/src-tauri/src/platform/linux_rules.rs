//! Linux rules that need no Linux to run, so they are tested on every OS: where per-user data
//! lives, the owner's display name, and what an AppImage changes about launching and updating.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The per-user data folder the app's own folder sits in: `$XDG_DATA_HOME`, or
/// `~/.local/share`. The XDG spec says a relative or empty `XDG_DATA_HOME` is ignored.
pub fn xdg_data_base(xdg_data_home: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf> {
    if let Some(dir) = xdg_data_home.map(Path::new).filter(|p| p.is_absolute()) {
        return Some(dir.to_path_buf());
    }
    let home = home.filter(|h| !h.is_empty())?;
    Some(Path::new(home).join(".local/share"))
}

/// The `PRETTY_HOSTNAME` of an `/etc/machine-info` file (the name the owner gave the computer),
/// with its quotes removed. `None` when absent or empty.
pub fn pretty_hostname(machine_info: &str) -> Option<String> {
    let value = machine_info
        .lines()
        .find_map(|line| line.trim().strip_prefix("PRETTY_HOSTNAME="))?
        .trim();
    let unquoted = ['"', '\'']
        .iter()
        .find_map(|q| value.strip_prefix(*q).and_then(|v| v.strip_suffix(*q)))
        .unwrap_or(value);
    (!unquoted.is_empty()).then(|| unquoted.to_string())
}

/// What to start to relaunch the app: the `.AppImage` file itself when running from one (the
/// running binary sits in a temporary mount that vanishes on exit), else the running binary.
pub fn launch_target(appimage: Option<&OsStr>, current_exe: &Path) -> PathBuf {
    match appimage.filter(|a| !a.is_empty()) {
        Some(image) => PathBuf::from(image),
        None => current_exe.to_path_buf(),
    }
}

/// Only an AppImage can replace itself; a package manager owns every other install.
pub fn self_update_allowed(appimage: Option<&OsStr>) -> bool {
    appimage.is_some_and(|a| !a.is_empty())
}

/// Whether to set `WEBKIT_DISABLE_DMABUF_RENDERER=1` before WebKitGTK starts: on X11, where
/// its DMA-BUF renderer can stop presenting frames (seen on Xorg in a VirtualBox VM: a window
/// stuck on a stale or blank frame while its page had updated). GTK draws on X11 when
/// `GDK_BACKEND` names x11 first, or when there is no Wayland display. On Wayland the renderer
/// works and stays on. A value the owner already set is left alone.
pub fn disable_dmabuf_renderer(
    already_set: Option<&OsStr>,
    gdk_backend: Option<&OsStr>,
    wayland_display: Option<&OsStr>,
) -> bool {
    if already_set.is_some() {
        return false;
    }
    let first_backend = gdk_backend
        .and_then(|b| b.to_str())
        .and_then(|b| b.split(',').next())
        .map(str::trim)
        .unwrap_or("");
    match first_backend {
        "x11" => true,
        "wayland" => false,
        _ => wayland_display.is_none_or(|d| d.is_empty()),
    }
}

/// How long the tray host may take to appear after the app starts before Settings says it is
/// missing and opens. At login the app can start before GNOME's AppIndicator extension has
/// claimed the StatusNotifier watcher (seen: 7 s after gnome-shell, before the extension).
pub const TRAY_HOST_GRACE: Duration = Duration::from_secs(10);

/// What the startup check makes of the tray host so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayHostCheck {
    /// The tray icon can be seen.
    Present,
    /// Not there yet: wait this much longer for it.
    Wait(Duration),
    /// Still absent after the grace period: say so, and open Settings.
    Missing,
}

/// Whether the tray host counts as present or missing after `waited` since startup, or how
/// much longer to wait for it within `grace`.
pub fn tray_host_check(present: bool, waited: Duration, grace: Duration) -> TrayHostCheck {
    if present {
        TrayHostCheck::Present
    } else if waited >= grace {
        TrayHostCheck::Missing
    } else {
        TrayHostCheck::Wait(grace - waited)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn xdg_data_base_prefers_absolute_xdg_data_home() {
        assert_eq!(
            xdg_data_base(Some("/x/data".as_ref()), Some("/home/a".as_ref())),
            Some("/x/data".into())
        );
        assert_eq!(
            xdg_data_base(Some("rel".as_ref()), Some("/home/a".as_ref())),
            Some("/home/a/.local/share".into())
        );
        assert_eq!(
            xdg_data_base(Some("".as_ref()), Some("/home/a".as_ref())),
            Some("/home/a/.local/share".into())
        );
        assert_eq!(xdg_data_base(None, None), None);
    }
    #[test]
    fn pretty_hostname_reads_machine_info() {
        assert_eq!(
            pretty_hostname("PRETTY_HOSTNAME=\"Anders' Laptop\"\nCHASSIS=laptop\n").as_deref(),
            Some("Anders' Laptop")
        );
        assert_eq!(
            pretty_hostname("PRETTY_HOSTNAME=box\n").as_deref(),
            Some("box")
        );
        assert_eq!(pretty_hostname("PRETTY_HOSTNAME=\n"), None);
        assert_eq!(pretty_hostname(""), None);
    }
    #[test]
    fn appimage_decides_launch_and_update() {
        let exe = Path::new("/tmp/.mount_Snap123/usr/bin/snaptocursor");
        assert_eq!(
            launch_target(Some("/home/a/Apps/SnapToCursor.AppImage".as_ref()), exe),
            PathBuf::from("/home/a/Apps/SnapToCursor.AppImage")
        );
        assert_eq!(
            launch_target(None, Path::new("/usr/bin/snaptocursor")),
            PathBuf::from("/usr/bin/snaptocursor")
        );
        assert!(self_update_allowed(Some("/x.AppImage".as_ref())));
        assert!(!self_update_allowed(None));
        assert!(!self_update_allowed(Some("".as_ref())));
    }
    #[test]
    fn dmabuf_renderer_is_turned_off_on_x11_only() {
        let off = |set: Option<&str>, backend: Option<&str>, wayland: Option<&str>| {
            disable_dmabuf_renderer(
                set.map(OsStr::new),
                backend.map(OsStr::new),
                wayland.map(OsStr::new),
            )
        };
        // Xorg session: no Wayland display.
        assert!(off(None, None, None));
        assert!(off(None, None, Some("")));
        assert!(off(None, Some(""), None));
        // Wayland session: GTK picks Wayland, where the DMA-BUF renderer draws.
        assert!(!off(None, None, Some("wayland-0")));
        assert!(!off(None, Some(""), Some("wayland-0")));
        assert!(!off(None, Some("*"), Some("wayland-0")));
        assert!(!off(None, Some("wayland,x11"), Some("wayland-0")));
        // GTK forced onto X11 (XWayland) in a Wayland session.
        assert!(off(None, Some("x11"), Some("wayland-0")));
        assert!(off(None, Some("x11,wayland"), Some("wayland-0")));
        // A value the owner set, either way, is left alone.
        assert!(!off(Some("0"), None, None));
        assert!(!off(Some("1"), None, None));
    }
    #[test]
    fn tray_host_gets_a_grace_period_at_login() {
        let grace = Duration::from_secs(10);
        let s = Duration::from_secs;
        assert_eq!(tray_host_check(true, s(0), grace), TrayHostCheck::Present);
        assert_eq!(tray_host_check(true, s(30), grace), TrayHostCheck::Present);
        // Not there yet: wait out what is left of the grace period.
        assert_eq!(
            tray_host_check(false, s(0), grace),
            TrayHostCheck::Wait(s(10))
        );
        assert_eq!(
            tray_host_check(false, s(7), grace),
            TrayHostCheck::Wait(s(3))
        );
        assert_eq!(tray_host_check(false, s(10), grace), TrayHostCheck::Missing);
        assert_eq!(tray_host_check(false, s(11), grace), TrayHostCheck::Missing);
    }
}
