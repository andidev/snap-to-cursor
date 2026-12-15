//! Windows: Known Folders for paths, the DNS host name, the IP helper for IPv6 prefixes,
//! `TCP_MAXRT`, the Mark of the Web, and the network category for the Settings warning.

use std::ffi::OsString;
use std::io;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use windows::core::{GUID, PWSTR};
use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR, RPC_E_CHANGED_MODE};
use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
    IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, AF_UNSPEC, IPPROTO_TCP, SOCKADDR_IN, SOCKADDR_IN6, SOCKET, TCP_MAXRT,
};
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_MULTITHREADED,
};
use windows::Win32::System::SystemInformation::{ComputerNameDnsHostname, GetComputerNameExW};
use windows::Win32::UI::Shell::{
    FOLDERID_Downloads, FOLDERID_LocalAppData, FOLDERID_Pictures, SHGetKnownFolderPath, KNOWN_FOLDER_FLAG,
};

/// `CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS`: the app outlives the shim and gets no console.
const DETACHED: u32 = 0x0000_0200 | 0x0000_0008;

/// COM for this thread, released on drop when this call initialised it. A thread that already
/// has COM in another mode (a UI thread in single-threaded mode) keeps it and can still use it.
pub(crate) struct Com {
    owned: bool,
}

impl Com {
    pub(crate) fn init() -> io::Result<Com> {
        // SAFETY: plain COM initialisation; balanced by CoUninitialize in Drop when it succeeded.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_ok() {
            Ok(Com { owned: true })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Com { owned: false })
        } else {
            Err(io::Error::other(windows::core::Error::from(hr)))
        }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.owned {
            // SAFETY: matches the successful CoInitializeEx in `init`, on the same thread.
            unsafe { CoUninitialize() };
        }
    }
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    // SAFETY: SHGetKnownFolderPath returns a CoTaskMem string we copy and then free.
    unsafe {
        let p = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let path = PathBuf::from(OsString::from_wide(p.as_wide()));
        CoTaskMemFree(Some(p.0 as *const _));
        (!path.as_os_str().is_empty()).then_some(path)
    }
}

/// `%LOCALAPPDATA%`: captures can be large, so they stay out of the roaming profile.
pub fn data_base() -> Option<PathBuf> {
    known_folder(&FOLDERID_LocalAppData)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
}

/// The owner's Downloads folder, wherever they moved it.
pub fn downloads_dir() -> Option<PathBuf> {
    known_folder(&FOLDERID_Downloads)
        .or_else(|| std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Downloads")))
}

/// The owner's Pictures folder, wherever they moved it.
pub fn pictures_dir() -> Option<PathBuf> {
    known_folder(&FOLDERID_Pictures)
        .or_else(|| std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Pictures")))
}

/// Show `dir` in File Explorer.
pub fn reveal(dir: &Path) {
    let dir = crate::delivery::win_rules::explorer_path(&dir.to_string_lossy());
    let _ = Command::new("explorer.exe").arg(dir).spawn();
}

/// Show `file` selected in File Explorer. Explorer reads `/select,"path"` as one argument, which
/// Rust's own quoting would split, and needs backslashes (see `explorer_path`).
pub fn show_in_folder(file: &Path) {
    let file = crate::delivery::win_rules::explorer_path(&file.to_string_lossy());
    let _ = Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{file}\""))
        .spawn();
}

/// Open a web page in the default browser. Not `cmd /c start`, which splits the URL at `&`.
pub fn open_url(url: &str) {
    let _ = Command::new("rundll32.exe")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn();
}

/// Start SnapToCursor from the stdio shim: the shim is the app's own exe, so run it again
/// without arguments, detached. If the app is already running, it only brings Settings forward.
pub fn launch_app() -> io::Result<()> {
    let exe = std::env::current_exe()?;
    Command::new(exe)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(DETACHED)
        .spawn()
        .map(|_| ())
}

fn computer_name_dns() -> Option<String> {
    let mut size = 0u32;
    // SAFETY: the first call only reports the size; the second fills a buffer of that size.
    unsafe {
        let _ = GetComputerNameExW(ComputerNameDnsHostname, None, &mut size);
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u16; size as usize];
        GetComputerNameExW(
            ComputerNameDnsHostname,
            Some(PWSTR(buf.as_mut_ptr())),
            &mut size,
        )
        .ok()?;
        buf.truncate(size as usize);
        let name = String::from_utf16(&buf).ok()?.trim().to_string();
        (!name.is_empty()).then_some(name)
    }
}

/// The PC's host name (e.g. `ANDERS-PC`), which Windows answers to as `<name>.local` over mDNS.
pub fn local_host_name() -> Option<String> {
    computer_name_dns()
}

/// The "Device name" from Settings › System › About. Windows has no separate display name.
pub fn computer_name() -> Option<String> {
    computer_name_dns()
}

/// Every adapter's addresses, from `GetAdaptersAddresses`, as an 8-byte-aligned buffer.
fn adapters(family: u16) -> Vec<u64> {
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size: u32 = 16 * 1024;
    for _ in 0..4 {
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        // SAFETY: the buffer is `size` bytes, writable and aligned for IP_ADAPTER_ADDRESSES_LH.
        let rc = unsafe {
            GetAdaptersAddresses(
                u32::from(family),
                flags,
                None,
                Some(buf.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>()),
                &mut size,
            )
        };
        if rc == NO_ERROR.0 {
            return buf;
        }
        if rc != ERROR_BUFFER_OVERFLOW.0 {
            break;
        }
    }
    Vec::new()
}

/// Calls `f` for every adapter in a buffer from [`adapters`].
fn each_adapter(buf: &[u64], mut f: impl FnMut(&IP_ADAPTER_ADDRESSES_LH)) {
    if buf.is_empty() {
        return;
    }
    let mut cur = buf.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    // SAFETY: the list lives in `buf`, which outlives this loop; each `Next` is null or valid.
    unsafe {
        while !cur.is_null() {
            f(&*cur);
            cur = (*cur).Next;
        }
    }
}

/// The PC's IPv6 addresses with their on-link prefix lengths, read now. Empty if the adapter
/// list can't be read.
pub fn own_ipv6_prefixes() -> Vec<(Ipv6Addr, u8)> {
    let buf = adapters(AF_INET6.0);
    let mut out = Vec::new();
    each_adapter(&buf, |a| {
        let mut u = a.FirstUnicastAddress;
        // SAFETY: unicast entries belong to the adapter list in `buf`; the family is checked
        // before the cast to SOCKADDR_IN6.
        unsafe {
            while !u.is_null() {
                let sa = (*u).Address.lpSockaddr;
                if !sa.is_null() && (*sa).sa_family == AF_INET6 {
                    let v6 = &*sa.cast::<SOCKADDR_IN6>();
                    out.push((Ipv6Addr::from(v6.sin6_addr.u.Byte), (*u).OnLinkPrefixLength));
                }
                u = (*u).Next;
            }
        }
    });
    out
}

/// The PC's IPv4 addresses with their on-link prefix lengths, read now.
pub fn own_ipv4_prefixes() -> Vec<(Ipv4Addr, u8)> {
    let buf = adapters(AF_INET.0);
    let mut out = Vec::new();
    each_adapter(&buf, |a| {
        let mut u = a.FirstUnicastAddress;
        // SAFETY: as in `own_ipv6_prefixes`, for SOCKADDR_IN.
        unsafe {
            while !u.is_null() {
                let sa = (*u).Address.lpSockaddr;
                if !sa.is_null() && (*sa).sa_family == AF_INET {
                    let v4 = &*sa.cast::<SOCKADDR_IN>();
                    out.push((
                        Ipv4Addr::from(u32::from_be(v4.sin_addr.S_un.S_addr)),
                        (*u).OnLinkPrefixLength,
                    ));
                }
                u = (*u).Next;
            }
        }
    });
    out
}

/// The usable IPv6 addresses (not deprecated or tentative) of the adapter that holds `ip`, for
/// the AAAA answer: a phone that tries IPv6 first then reaches the PC on the same network.
pub fn ipv6_on_adapter_with(ip: Ipv4Addr) -> Vec<Ipv6Addr> {
    use windows::Win32::Networking::WinSock::IpDadStatePreferred;
    let buf = adapters(AF_UNSPEC.0);
    let mut out = Vec::new();
    each_adapter(&buf, |a| {
        let mut v4_here = false;
        let mut v6 = Vec::new();
        let mut u = a.FirstUnicastAddress;
        // SAFETY: as in `own_ipv6_prefixes`; each family is checked before its cast.
        unsafe {
            while !u.is_null() {
                let sa = (*u).Address.lpSockaddr;
                if !sa.is_null() {
                    if (*sa).sa_family == AF_INET {
                        let v4 = &*sa.cast::<SOCKADDR_IN>();
                        v4_here |= Ipv4Addr::from(u32::from_be(v4.sin_addr.S_un.S_addr)) == ip;
                    } else if (*sa).sa_family == AF_INET6 && (*u).DadState == IpDadStatePreferred {
                        let a6 = &*sa.cast::<SOCKADDR_IN6>();
                        v6.push(Ipv6Addr::from(a6.sin6_addr.u.Byte));
                    }
                }
                u = (*u).Next;
            }
        }
        if v4_here {
            out.extend(v6);
        }
    });
    out
}

/// The adapter GUID (`{…}`) of the adapter that holds `ip`.
fn adapter_name_with(ip: Ipv4Addr) -> Option<String> {
    let buf = adapters(AF_UNSPEC.0);
    let mut found = None;
    each_adapter(&buf, |a| {
        if found.is_some() {
            return;
        }
        let mut u = a.FirstUnicastAddress;
        // SAFETY: as in `own_ipv6_prefixes`; AdapterName is a NUL-terminated ANSI string.
        unsafe {
            while !u.is_null() {
                let sa = (*u).Address.lpSockaddr;
                if !sa.is_null() && (*sa).sa_family == AF_INET {
                    let v4 = &*sa.cast::<SOCKADDR_IN>();
                    if Ipv4Addr::from(u32::from_be(v4.sin_addr.S_un.S_addr)) == ip {
                        found = a.AdapterName.to_string().ok();
                        return;
                    }
                }
                u = (*u).Next;
            }
        }
    });
    found
}

/// Whether the network that `ip` (the LAN address in the QR code) is on is set to **Public**.
/// Windows Firewall's Private-network rule doesn't apply there, so phones can't connect.
/// `None` when it can't be told.
pub fn network_is_public(ip: Ipv4Addr) -> Option<bool> {
    use windows::Win32::Networking::NetworkListManager::{
        INetworkListManager, NetworkListManager, NLM_NETWORK_CATEGORY_PUBLIC,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

    let adapter = adapter_name_with(ip)?;
    let _com = Com::init().ok()?;
    // SAFETY: COM is initialised for this thread; every interface is used while it is alive.
    unsafe {
        let nlm: INetworkListManager =
            CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL).ok()?;
        let conns = nlm.GetNetworkConnections().ok()?;
        loop {
            let mut item = [None];
            let mut fetched = 0u32;
            if conns.Next(&mut item, Some(&mut fetched)).is_err() || fetched == 0 {
                return None;
            }
            let Some(conn) = item[0].take() else {
                return None;
            };
            let id = conn.GetAdapterId().ok()?;
            if format!("{{{id:?}}}").eq_ignore_ascii_case(&adapter) {
                let network = conn.GetNetwork().ok()?;
                return Some(network.GetCategory().ok()? == NLM_NETWORK_CATEGORY_PUBLIC);
            }
        }
    }
}

/// Drop the connection after `secs` of unacknowledged retransmission (`TCP_MAXRT`, seconds).
pub fn drop_unacked_after(stream: &tokio::net::TcpStream, secs: i32) {
    use std::os::windows::io::AsRawSocket;
    use windows::Win32::Networking::WinSock::setsockopt;
    let value = (secs as u32).to_ne_bytes();
    // SAFETY: a valid socket for the lifetime of `stream`; TCP_MAXRT takes a DWORD.
    let rc = unsafe {
        setsockopt(
            SOCKET(stream.as_raw_socket() as usize),
            IPPROTO_TCP.0,
            TCP_MAXRT,
            Some(&value),
        )
    };
    if rc != 0 {
        eprintln!("could not set TCP_MAXRT: {}", io::Error::last_os_error());
    }
}

/// `path` with `:Zone.Identifier` appended: the alternate data stream Windows reads.
fn zone_stream(path: &Path) -> PathBuf {
    let mut s: Vec<u16> = path.as_os_str().encode_wide().collect();
    s.extend(":Zone.Identifier".encode_utf16());
    PathBuf::from(OsString::from_wide(&s))
}

/// Mark a file as downloaded from the internet (the Mark of the Web), so Windows warns before
/// running it, as for a browser download. Fails on drives without streams (FAT32, exFAT).
pub fn quarantine(path: &Path) -> io::Result<()> {
    std::fs::write(zone_stream(path), super::zone_identifier_text())
}

/// The Mark of the Web on `path`, for tests.
#[cfg(test)]
pub(crate) fn quarantine_mark(path: &Path) -> Option<String> {
    std::fs::read_to_string(zone_stream(path)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_folders_resolve() {
        assert!(data_base().is_some_and(|p| p.is_dir()));
        assert!(downloads_dir().is_some());
    }

    #[test]
    fn host_name_has_no_whitespace() {
        let n = local_host_name().expect("a host name");
        assert!(!n.is_empty() && !n.contains(char::is_whitespace), "{n}");
    }

    #[test]
    fn mark_of_the_web_round_trip() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a.zip");
        std::fs::write(&f, b"PK").unwrap();
        quarantine(&f).unwrap();
        assert_eq!(
            quarantine_mark(&f).as_deref(),
            Some(super::super::zone_identifier_text())
        );
        // The file itself is untouched.
        assert_eq!(std::fs::read(&f).unwrap(), b"PK");
    }

    #[test]
    fn ipv6_prefixes_include_loopback_or_link_local_lengths() {
        // Every Windows PC with IPv6 has ::1/128; the lengths must be real prefix lengths.
        for (_, len) in own_ipv6_prefixes() {
            assert!((1..=128).contains(&len));
        }
    }

    #[tokio::test]
    async fn tcp_maxrt_is_set_on_accepted_connections() {
        use std::os::windows::io::AsRawSocket;
        use windows::core::PSTR;
        use windows::Win32::Networking::WinSock::getsockopt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _client = tokio::net::TcpStream::connect(addr).await.unwrap();
        let (server, _) = listener.accept().await.unwrap();
        drop_unacked_after(&server, 15);
        let mut value = [0u8; 4];
        let mut len = value.len() as i32;
        let rc = unsafe {
            getsockopt(
                SOCKET(server.as_raw_socket() as usize),
                IPPROTO_TCP.0,
                TCP_MAXRT,
                PSTR(value.as_mut_ptr()),
                &mut len,
            )
        };
        assert_eq!(rc, 0);
        assert_eq!(u32::from_ne_bytes(value), 15);
    }

    #[test]
    fn network_category_can_be_read_for_the_lan_address() {
        // Read-only and depends on the PC's network: only check it runs.
        if let Some(ip) = crate::hostname::lan_ipv4() {
            let _ = network_is_public(ip);
        }
    }
}
