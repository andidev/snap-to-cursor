//! macOS: the paths, names and shell actions SnapToCursor 0.1.0 used, moved here unchanged.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::config::BUNDLE_ID;

/// `~/Library/Application Support`.
pub fn data_base() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support"))
}

/// The owner's `~/Downloads`.
pub fn downloads_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(|h| PathBuf::from(h).join("Downloads"))
}

/// The owner's `~/Pictures`.
pub fn pictures_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(|h| PathBuf::from(h).join("Pictures"))
}

/// Show `dir` in Finder.
pub fn reveal(dir: &Path) {
    let _ = Command::new("open").arg(dir).spawn();
}

/// Show `file` selected in its Finder window.
pub fn show_in_folder(file: &Path) {
    let _ = Command::new("open").arg("-R").arg(file).spawn();
}

/// Open a web page in the default browser.
pub fn open_url(url: &str) {
    let _ = Command::new("open").arg(url).spawn();
}

/// `open -b dev.andidev.snaptocursor`, keeping its output off our stdout.
pub fn launch_app() -> io::Result<()> {
    let status = Command::new("open")
        .args(["-b", BUNDLE_ID])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "open -b {BUNDLE_ID} failed: {status}"
        )))
    }
}

/// The macOS LocalHostName (e.g. `Anders-MacBook-Pro`); reachable as `<name>.local`.
/// Uses `scutil`, which reads the same SystemConfiguration value as `SCDynamicStoreCopyLocalHostName`.
pub fn local_host_name() -> Option<String> {
    scutil_get("LocalHostName")
}

/// The macOS ComputerName from System Settings › General › About (e.g. `Anders’s MacBook Pro`).
pub fn computer_name() -> Option<String> {
    scutil_get("ComputerName")
}

fn scutil_get(key: &str) -> Option<String> {
    let out = Command::new("/usr/sbin/scutil")
        .args(["--get", key])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let name = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (!name.is_empty()).then_some(name)
}

/// The Mac's IPv6 addresses with their prefix lengths, read now (networks change while the app
/// runs). Empty if the interface list can't be read.
pub fn own_ipv6_prefixes() -> Vec<(std::net::Ipv6Addr, u8)> {
    super::ifaddrs::own_prefixes().1
}

/// macOS has no Public/Private network setting that blocks phones.
pub fn network_is_public(_ip: std::net::Ipv4Addr) -> Option<bool> {
    None
}

/// Darwin `TCP_RXT_CONNDROPTIME` (netinet/tcp.h); the libc crate does not export it.
pub(crate) const TCP_RXT_CONNDROPTIME: libc::c_int = 0x80;

/// Drop the connection after `secs` of unacknowledged retransmission.
pub fn drop_unacked_after(stream: &tokio::net::TcpStream, secs: i32) {
    use std::os::fd::AsRawFd;
    let secs: libc::c_int = secs;
    // SAFETY: valid socket fd for the lifetime of `stream`; value is a c_int of the given size.
    let rc = unsafe {
        libc::setsockopt(
            stream.as_raw_fd(),
            libc::IPPROTO_TCP,
            TCP_RXT_CONNDROPTIME,
            (&secs as *const libc::c_int).cast(),
            std::mem::size_of::<libc::c_int>() as libc::socklen_t,
        )
    };
    if rc != 0 {
        eprintln!(
            "could not set TCP_RXT_CONNDROPTIME: {}",
            std::io::Error::last_os_error()
        );
    }
}

/// Mark a file as downloaded, so Gatekeeper checks it the first time it is opened.
pub fn quarantine(path: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    let secs = chrono::Utc::now().timestamp();
    let value = format!("0081;{secs:x};SnapToCursor;");
    // SAFETY: both C strings and the value buffer outlive the call; the length matches the buffer.
    let rc = unsafe {
        libc::setxattr(
            c_path.as_ptr(),
            c"com.apple.quarantine".as_ptr(),
            value.as_ptr().cast(),
            value.len(),
            0,
            0,
        )
    };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// The quarantine flag on `path`, for tests.
/// Whether SnapToCursor is the active app. Main thread only (false elsewhere).
pub fn app_is_active() -> bool {
    objc2_foundation::MainThreadMarker::new()
        .is_some_and(|mtm| objc2_app_kit::NSApplication::sharedApplication(mtm).isActive())
}

/// Puts SnapToCursor right after the frontmost app in ⌘Tab, as for any app just used, once it
/// has become a regular app while already active (see `app::must_rejoin_app_switcher`). Only a
/// fresh activation does that, so it hands the activation to the Dock, which has no windows to
/// raise, and takes it straight back: nothing on screen changes. Main thread only.
pub fn rejoin_app_switcher() {
    use objc2_app_kit::{NSApplication, NSApplicationActivationOptions, NSRunningApplication};
    let Some(mtm) = objc2_foundation::MainThreadMarker::new() else {
        return;
    };
    let dock = NSRunningApplication::runningApplicationsWithBundleIdentifier(
        objc2_foundation::ns_string!("com.apple.dock"),
    );
    let Some(dock) = dock.firstObject() else {
        return;
    };
    dock.activateWithOptions(NSApplicationActivationOptions::empty());
    #[allow(deprecated)] // `activate` would wait for the Dock to yield, which it never does.
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
}

#[cfg(test)]
pub(crate) fn quarantine_mark(path: &Path) -> Option<String> {
    use std::os::unix::ffi::OsStrExt;
    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
    let mut buf = [0u8; 256];
    let n = unsafe {
        libc::getxattr(
            c_path.as_ptr(),
            c"com.apple.quarantine".as_ptr(),
            buf.as_mut_ptr().cast(),
            buf.len(),
            0,
            0,
        )
    };
    (n >= 0).then(|| String::from_utf8_lossy(&buf[..n as usize]).into_owned())
}
