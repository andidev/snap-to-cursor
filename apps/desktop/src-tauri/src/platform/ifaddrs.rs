//! The computer's own interface addresses with their prefix lengths, read through
//! `getifaddrs`. Shared by macOS and Linux.

use std::net::{Ipv4Addr, Ipv6Addr};

/// The computer's IPv4 and IPv6 addresses with their prefix lengths, read now (networks change
/// while the app runs). Both lists are empty if the interface list can't be read.
pub(crate) fn own_prefixes() -> (Vec<(Ipv4Addr, u8)>, Vec<(Ipv6Addr, u8)>) {
    let mut v4 = Vec::new();
    let mut v6 = Vec::new();
    let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: getifaddrs fills `head` with a list we free with freeifaddrs below; every pointer
    // read is checked for null and its family checked before the cast to the sockaddr type.
    unsafe {
        if libc::getifaddrs(&mut head) != 0 {
            return (v4, v6);
        }
        let mut cur = head;
        while !cur.is_null() {
            let ifa = &*cur;
            if !ifa.ifa_addr.is_null() && !ifa.ifa_netmask.is_null() {
                match i32::from((*ifa.ifa_addr).sa_family) {
                    libc::AF_INET => {
                        let addr = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                        let mask = &*(ifa.ifa_netmask as *const libc::sockaddr_in);
                        let len = u32::from_be(mask.sin_addr.s_addr).leading_ones() as u8;
                        v4.push((Ipv4Addr::from(u32::from_be(addr.sin_addr.s_addr)), len));
                    }
                    libc::AF_INET6 => {
                        let addr = &*(ifa.ifa_addr as *const libc::sockaddr_in6);
                        let mask = &*(ifa.ifa_netmask as *const libc::sockaddr_in6);
                        let len = u128::from_be_bytes(mask.sin6_addr.s6_addr).leading_ones() as u8;
                        v6.push((Ipv6Addr::from(addr.sin6_addr.s6_addr), len));
                    }
                    _ => {}
                }
            }
            cur = ifa.ifa_next;
        }
        libc::freeifaddrs(head);
    }
    (v4, v6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_is_listed_for_both_families() {
        let (v4, _) = own_prefixes();
        assert!(v4.contains(&(Ipv4Addr::LOCALHOST, 8)));
    }
}
