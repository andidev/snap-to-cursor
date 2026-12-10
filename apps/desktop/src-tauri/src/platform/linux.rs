//! Linux: XDG paths, `xdg-open`, the AppImage-aware relaunch, and the TCP user timeout. The
//! pure rules are in `linux_rules.rs`.

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use super::linux_rules;

/// `$XDG_DATA_HOME`, or `~/.local/share`.
pub fn data_base() -> Option<PathBuf> {
    linux_rules::xdg_data_base(
        std::env::var_os("XDG_DATA_HOME").as_deref(),
        std::env::var_os("HOME").as_deref(),
    )
}

/// The owner's Downloads folder (the XDG user dir), if it exists.
pub fn downloads_dir() -> Option<PathBuf> {
    dirs::download_dir().filter(|d| d.is_dir())
}

/// The owner's Pictures folder (the XDG user dir), if the desktop has one.
pub fn pictures_dir() -> Option<PathBuf> {
    dirs::picture_dir()
}

/// Show `dir` in the default file manager.
pub fn reveal(dir: &Path) {
    xdg_open(dir.as_os_str());
}

/// Open a web page in the default browser.
pub fn open_url(url: &str) {
    xdg_open(url.as_ref());
}

fn xdg_open(target: &std::ffi::OsStr) {
    let _ = Command::new("xdg-open")
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// How long a D-Bus lookup may take before it counts as "no".
const DBUS_TIMEOUT: Duration = Duration::from_secs(2);

/// Run `work` on its own thread and give up on it after `limit`: a stuck session bus must
/// never hold up startup.
fn within<T: Send + 'static>(
    limit: Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    rx.recv_timeout(limit).ok()
}

/// Runs a zbus future to its end on the calling thread, which must be a plain thread (or a
/// `spawn_blocking` one), never a Tokio worker: it blocks it. zbus 6 has no blocking API.
///
/// The future runs on the app's runtime, not `zbus::block_on`: with the `tokio` feature (ashpd
/// needs it) that is one single-threaded runtime shared by every thread that calls it, whose
/// connections only move while some thread is inside it. The lock and tray watchers stay in it
/// for the whole run and call back into the app from there, so a callback that blocked would
/// hold up every other D-Bus call, and one that waited on such a call would never return. On
/// the app's multi-threaded runtime each caller only waits for its own future.
pub fn dbus_block_on<F: std::future::Future>(future: F) -> F::Output {
    tauri::async_runtime::block_on(future)
}

/// Which D-Bus bus a service name lives on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bus {
    System,
    Session,
}

/// Avahi registers on the system bus; the StatusNotifier watcher is on the session bus.
const AVAHI: &str = "org.freedesktop.Avahi";
const STATUS_NOTIFIER_WATCHER: &str = "org.kde.StatusNotifierWatcher";

fn bus_for(name: &str) -> Bus {
    if name == AVAHI {
        Bus::System
    } else {
        Bus::Session
    }
}

/// Whether `name` has an owner on its bus. Any failure (no bus, as in CI) counts as false.
fn name_has_owner(name: &'static str) -> bool {
    let bus = bus_for(name);
    within(DBUS_TIMEOUT, move || -> zbus::Result<bool> {
        dbus_block_on(async {
            let conn = match bus {
                Bus::System => zbus::Connection::system().await?,
                Bus::Session => zbus::Connection::session().await?,
            };
            let proxy = zbus::fdo::DBusProxy::new(&conn).await?;
            Ok(proxy
                .name_has_owner(zbus::names::BusName::try_from(name)?)
                .await?)
        })
    })
    .and_then(Result::ok)
    .unwrap_or(false)
}

/// Whether Avahi runs, which answers `<host>.local` for the computer.
pub fn avahi_running() -> bool {
    name_has_owner(AVAHI)
}

/// Follow whether anything on the desktop shows tray icons (a StatusNotifier host; stock GNOME
/// has none). `on_change` gets the answer now, then again each time the watcher's name gains or
/// loses its owner (e.g. the AppIndicator extension starting after the app at login, or being
/// turned off). Blocks while the session bus is up, so run it on its own thread.
pub fn watch_tray_host(mut on_change: impl FnMut(bool)) -> zbus::Result<()> {
    use futures_util::StreamExt;
    dbus_block_on(async {
        let conn = zbus::Connection::session().await?;
        let proxy = zbus::fdo::DBusProxy::new(&conn).await?;
        // Subscribe before looking, so a watcher that appears in between is not missed.
        let mut changes = proxy
            .receive_name_owner_changed_with_args(&[(0, STATUS_NOTIFIER_WATCHER)])
            .await?;
        on_change(
            proxy
                .name_has_owner(zbus::names::BusName::try_from(STATUS_NOTIFIER_WATCHER)?)
                .await?,
        );
        while let Some(change) = changes.next().await {
            on_change(change.args()?.new_owner().is_some());
        }
        Ok(())
    })
}

/// The `file://` URI the file manager is asked to show, or `None` for a relative path.
fn file_uri(file: &Path) -> Option<String> {
    url::Url::from_file_path(file).ok().map(String::from)
}

/// No caller yet: awaits a single-file "show in folder" (e.g. a notification action); keep it.
/// Show `file` selected in its folder, through the file manager's D-Bus interface. Without one
/// that answers, open the folder instead.
pub fn show_in_folder(file: &Path) {
    let file = file.to_path_buf();
    std::thread::spawn(move || {
        let shown = file_uri(&file).is_some_and(|uri| {
            dbus_block_on(async {
                let conn = zbus::Connection::session().await?;
                conn.call_method(
                    Some("org.freedesktop.FileManager1"),
                    "/org/freedesktop/FileManager1",
                    Some("org.freedesktop.FileManager1"),
                    "ShowItems",
                    &(vec![uri], ""),
                )
                .await
            })
            .is_ok()
        });
        if !shown {
            if let Some(parent) = file.parent() {
                reveal(parent);
            }
        }
    });
}

/// Start the app again, from the stdio shim: the `.AppImage` file when running from one, else
/// the running binary. No arguments, so it starts as the tray app.
pub fn launch_app() -> io::Result<()> {
    let target = linux_rules::launch_target(
        std::env::var_os("APPIMAGE").as_deref(),
        &std::env::current_exe()?,
    );
    Command::new(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
}

/// The host name (e.g. `anders-laptop`); reachable as `<name>.local` where mDNS runs.
pub fn local_host_name() -> Option<String> {
    let mut buf = [0u8; 256];
    // SAFETY: the buffer is valid for its length, and the last byte is never written, so the
    // name is NUL-terminated even when truncated.
    let rc = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len() - 1) };
    if rc != 0 {
        return None;
    }
    let end = buf.iter().position(|&b| b == 0)?;
    let name = String::from_utf8_lossy(&buf[..end]).trim().to_string();
    (!name.is_empty()).then_some(name)
}

/// The name the owner gave the computer (`PRETTY_HOSTNAME` in `/etc/machine-info`), else the
/// host name.
pub fn computer_name() -> Option<String> {
    std::fs::read_to_string("/etc/machine-info")
        .ok()
        .and_then(|info| linux_rules::pretty_hostname(&info))
        .or_else(local_host_name)
}

/// The computer's IPv6 addresses with their prefix lengths, read now.
pub fn own_ipv6_prefixes() -> Vec<(Ipv6Addr, u8)> {
    super::ifaddrs::own_prefixes().1
}

/// The computer's IPv4 addresses with their prefix lengths, read now.
pub fn own_ipv4_prefixes() -> Vec<(Ipv4Addr, u8)> {
    super::ifaddrs::own_prefixes().0
}

/// Linux has no Public/Private network setting that blocks phones.
pub fn network_is_public(_ip: Ipv4Addr) -> Option<bool> {
    None
}

/// Drop the connection after `secs` of unacknowledged data (`TCP_USER_TIMEOUT`, in ms).
pub fn drop_unacked_after(stream: &tokio::net::TcpStream, secs: i32) {
    use std::os::fd::AsRawFd;
    let millis: libc::c_uint = u32::try_from(secs).unwrap_or(0).saturating_mul(1000);
    // SAFETY: valid socket fd for the lifetime of `stream`; value is a c_uint of the given size.
    let rc = unsafe {
        libc::setsockopt(
            stream.as_raw_fd(),
            libc::IPPROTO_TCP,
            libc::TCP_USER_TIMEOUT,
            (&millis as *const libc::c_uint).cast(),
            std::mem::size_of::<libc::c_uint>() as libc::socklen_t,
        )
    };
    if rc != 0 {
        eprintln!(
            "could not set TCP_USER_TIMEOUT: {}",
            io::Error::last_os_error()
        );
    }
}

/// Linux files carry no downloaded-file mark.
pub fn quarantine(_path: &Path) -> io::Result<()> {
    Ok(())
}

/// No mark exists on Linux, for tests.
#[cfg(test)]
pub(crate) fn quarantine_mark(_path: &Path) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uris_are_percent_encoded_and_absolute_only() {
        assert_eq!(
            file_uri(Path::new("/home/a/My Photos/a#1.jpg")).as_deref(),
            Some("file:///home/a/My%20Photos/a%231.jpg")
        );
        assert_eq!(file_uri(Path::new("relative/a.jpg")), None);
    }

    #[test]
    fn avahi_is_probed_on_the_system_bus_and_the_tray_watcher_on_the_session_bus() {
        assert_eq!(bus_for(AVAHI), Bus::System);
        assert_eq!(bus_for(STATUS_NOTIFIER_WATCHER), Bus::Session);
    }

    #[test]
    fn a_stuck_lookup_is_given_up_on() {
        let slow = within(Duration::from_millis(50), || {
            std::thread::sleep(Duration::from_secs(5))
        });
        assert!(slow.is_none());
        assert_eq!(within(Duration::from_secs(1), || 7), Some(7));
    }
}
