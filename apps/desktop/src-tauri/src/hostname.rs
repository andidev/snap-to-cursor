//! LAN identity helpers: the Mac's names and the primary IPv4 address.

use std::net::{Ipv4Addr, UdpSocket};
use std::process::Command;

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

/// The IPv4 address of the interface that routes to the LAN/internet. No packet is sent:
/// connecting a UDP socket only selects a route.
pub fn lan_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    match socket.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(ip) if !ip.is_unspecified() && !ip.is_loopback() => Some(ip),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lan_ipv4_is_not_loopback_when_present() {
        if let Some(ip) = lan_ipv4() {
            assert!(!ip.is_loopback() && !ip.is_unspecified());
        }
    }

    #[test]
    fn local_host_name_has_no_whitespace_when_present() {
        if let Some(n) = local_host_name() {
            assert!(!n.is_empty() && !n.contains(char::is_whitespace));
        }
    }
}
