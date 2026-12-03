//! Linux: XDG paths, `xdg-open`, the AppImage-aware relaunch, and the TCP user timeout. The
//! pure rules are in `linux_rules.rs`.

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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

/// Show `dir` in the default file manager.
pub fn reveal(dir: &Path) {
    let _ = Command::new("xdg-open")
        .arg(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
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
