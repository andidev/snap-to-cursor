//! Windows: answer one-shot mDNS lookups of `<host>.local`, which Windows' own responder drops
//! (see `crate::mdns`). Shares port 5353 with Windows' responder and answers only lookups from
//! another port, from a computer on one of this PC's subnets; Windows keeps answering the rest.

use std::collections::HashSet;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

use socket2::{Domain, Protocol, Socket, Type};

use crate::mdns::{address_for, legacy_answer, MDNS_PORT};

const MDNS_GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
/// Networks come and go while the app runs: join the group on new interfaces this often.
const REJOIN_EVERY: Duration = Duration::from_secs(30);

/// Starts the responder on a background thread. Failing to start only loses `.local` for
/// Android phones; the IP address in the QR code still works, so it is logged, not raised.
pub fn start_mdns_responder(host: String) {
    let spawned = std::thread::Builder::new()
        .name("mdns-responder".into())
        .spawn(move || {
            if let Err(e) = run(&host) {
                eprintln!("mDNS responder stopped: {e}");
            }
        });
    if let Err(e) = spawned {
        eprintln!("mDNS responder could not start: {e}");
    }
}

fn bind() -> io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    // Windows' own responder holds 5353 too; multicast queries reach every socket on it.
    socket.set_reuse_address(true)?;
    socket.bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, MDNS_PORT).into())?;
    let socket: UdpSocket = socket.into();
    socket.set_read_timeout(Some(REJOIN_EVERY))?;
    Ok(socket)
}

fn run(host: &str) -> io::Result<()> {
    let socket = bind()?;
    let mut joined: HashSet<Ipv4Addr> = HashSet::new();
    let mut last_join: Option<Instant> = None;
    let mut buf = [0u8; 1500];
    loop {
        if last_join.is_none_or(|t| t.elapsed() >= REJOIN_EVERY) {
            for (ip, _) in super::own_ipv4_prefixes() {
                if !ip.is_loopback()
                    && !joined.contains(&ip)
                    && socket.join_multicast_v4(&MDNS_GROUP, &ip).is_ok()
                {
                    joined.insert(ip);
                }
            }
            last_join = Some(Instant::now());
        }
        let (n, from) = match socket.recv_from(&mut buf) {
            Ok(got) => got,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                continue
            }
            // A reply that bounced (ICMP port unreachable) shows up as a reset on Windows.
            Err(e) if e.kind() == io::ErrorKind::ConnectionReset => continue,
            Err(e) => return Err(e),
        };
        let SocketAddr::V4(from) = from else { continue };
        if from.port() == MDNS_PORT {
            // A full mDNS client: Windows' responder answers it.
            continue;
        }
        let Some(v4) = address_for(*from.ip(), &super::own_ipv4_prefixes()) else {
            continue;
        };
        let v6 = super::ipv6_on_adapter_with(v4);
        if let Some(reply) = legacy_answer(&buf[..n], host, Some(v4), &v6) {
            let _ = socket.send_to(&reply, from);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// End to end, as the moto g(60) asks: a one-shot A lookup of this PC's name from a random
    /// port to the mDNS group gets a direct reply from port 5353 with the LAN address.
    #[test]
    #[ignore = "needs a LAN with multicast; run by hand on Windows"]
    fn answers_a_one_shot_lookup_on_the_lan() {
        let host = super::super::local_host_name().expect("a host name");
        let lan = crate::hostname::lan_ipv4().expect("a LAN address");
        start_mdns_responder(host.clone());
        std::thread::sleep(Duration::from_millis(500));
        let asker = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)).unwrap();
        asker.bind(&SocketAddrV4::new(lan, 0).into()).unwrap();
        asker.set_multicast_if_v4(&lan).unwrap();
        let asker: UdpSocket = asker.into();
        asker
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut q = vec![0x12, 0x34, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        for label in [host.as_str(), "local"] {
            q.push(label.len() as u8);
            q.extend_from_slice(label.as_bytes());
        }
        q.extend_from_slice(&[0, 0, 1, 0, 1]);
        asker.send_to(&q, (MDNS_GROUP, MDNS_PORT)).unwrap();
        let mut buf = [0u8; 1500];
        let (n, from) = asker.recv_from(&mut buf).expect("a direct reply");
        assert_eq!(from.port(), MDNS_PORT);
        assert_eq!(&buf[0..2], &[0x12, 0x34]);
        assert_eq!(&buf[n - 4..n], &lan.octets());
    }
}
