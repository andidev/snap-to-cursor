//! Answers to one-shot mDNS lookups of the computer's `<name>.local`.
//!
//! Android asks for `<name>.local` from a random port and listens only there (RFC 6762 §6.7,
//! "one-shot legacy unicast"). The responder must then reply straight to that port. macOS does;
//! Windows' own responder only multicasts its answer to port 5353, which Android never hears, so
//! Android reports the name as unknown. On Windows, SnapToCursor answers those lookups itself
//! (`platform::windows_mdns`); everything else is left to Windows. The packet work is here, as
//! plain functions tested on every OS.

use std::net::{Ipv4Addr, Ipv6Addr};

/// mDNS's own port. A query from any other port is a one-shot lookup.
pub const MDNS_PORT: u16 = 5353;
/// RFC 6762 §6.7: answers to one-shot lookups carry a TTL of at most 10 s.
const LEGACY_TTL: u32 = 10;

const TYPE_A: u16 = 1;
const TYPE_AAAA: u16 = 28;
const TYPE_ANY: u16 = 255;
const CLASS_IN: u16 = 1;

/// A question from a query: the name in lower case, its type, and its raw bytes (name, type,
/// class) to echo back in the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Question {
    name: String,
    qtype: u16,
    raw: Vec<u8>,
}

/// Reads a name at `off`, following compression pointers. Returns the dotted name and the offset
/// just past it in the original position.
fn read_name(msg: &[u8], mut off: usize) -> Option<(String, usize)> {
    let mut labels = Vec::new();
    let mut end = None;
    for _ in 0..64 {
        let len = *msg.get(off)? as usize;
        if len == 0 {
            return Some((labels.join("."), end.unwrap_or(off + 1)));
        }
        if len & 0xC0 == 0xC0 {
            let ptr = ((len & 0x3F) << 8) | *msg.get(off + 1)? as usize;
            end.get_or_insert(off + 2);
            off = ptr;
            continue;
        }
        if len > 63 {
            return None;
        }
        let label = msg.get(off + 1..off + 1 + len)?;
        labels.push(String::from_utf8_lossy(label).to_ascii_lowercase());
        off += 1 + len;
    }
    None
}

/// The wire form of `name`: length-prefixed labels and a closing zero.
fn encode_name(name: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for label in name.split('.').filter(|l| !l.is_empty()) {
        out.push(label.len().min(63) as u8);
        out.extend_from_slice(&label.as_bytes()[..label.len().min(63)]);
    }
    out.push(0);
    out
}

/// The query's id and questions, or `None` for a response or a packet that doesn't parse.
fn parse_query(msg: &[u8]) -> Option<(u16, Vec<Question>)> {
    if msg.len() < 12 || msg[2] & 0x80 != 0 {
        return None;
    }
    let id = u16::from_be_bytes([msg[0], msg[1]]);
    let qd = u16::from_be_bytes([msg[4], msg[5]]);
    let mut off = 12;
    let mut questions = Vec::new();
    for _ in 0..qd.min(16) {
        let (name, after) = read_name(msg, off)?;
        let fixed = msg.get(after..after + 4)?;
        let qtype = u16::from_be_bytes([fixed[0], fixed[1]]);
        let mut raw = encode_name(&name);
        raw.extend_from_slice(&qtype.to_be_bytes());
        // Echo the class without the unicast-response bit.
        raw.extend_from_slice(&(u16::from_be_bytes([fixed[2], fixed[3]]) & 0x7FFF).to_be_bytes());
        questions.push(Question { name, qtype, raw });
        off = after + 4;
    }
    Some((id, questions))
}

fn record(name: &str, rtype: u16, data: &[u8]) -> Vec<u8> {
    let mut out = encode_name(name);
    out.extend_from_slice(&rtype.to_be_bytes());
    out.extend_from_slice(&CLASS_IN.to_be_bytes());
    out.extend_from_slice(&LEGACY_TTL.to_be_bytes());
    out.extend_from_slice(&(data.len() as u16).to_be_bytes());
    out.extend_from_slice(data);
    out
}

/// The reply to a one-shot lookup of `<host>.local`, sent from port 5353 straight back to the
/// asker: the query's id, its questions echoed, and an A record (`v4`) and AAAA records (`v6`)
/// for what it asked. `None` when the packet isn't a query for this name, or there is nothing
/// to answer with (Android then waits for the other record type).
pub fn legacy_answer(
    query: &[u8],
    host: &str,
    v4: Option<Ipv4Addr>,
    v6: &[Ipv6Addr],
) -> Option<Vec<u8>> {
    let (id, questions) = parse_query(query)?;
    let ours = format!("{}.local", host.to_ascii_lowercase());
    let mut answers = Vec::new();
    for q in questions.iter().filter(|q| q.name == ours) {
        if matches!(q.qtype, TYPE_A | TYPE_ANY) {
            if let Some(ip) = v4 {
                answers.push(record(&ours, TYPE_A, &ip.octets()));
            }
        }
        if matches!(q.qtype, TYPE_AAAA | TYPE_ANY) {
            for ip in v6 {
                answers.push(record(&ours, TYPE_AAAA, &ip.octets()));
            }
        }
    }
    if answers.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    out.extend_from_slice(&id.to_be_bytes());
    out.extend_from_slice(&0x8400u16.to_be_bytes()); // response, authoritative
    out.extend_from_slice(&(questions.len() as u16).to_be_bytes());
    out.extend_from_slice(&(answers.len() as u16).to_be_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    for q in &questions {
        out.extend_from_slice(&q.raw);
    }
    for a in answers {
        out.extend_from_slice(&a);
    }
    Some(out)
}

/// The address to answer with: the computer's own IPv4 address on the asker's subnet, so a PC on
/// both Ethernet and Wi-Fi names the one the phone can reach. `own` is (address, prefix length).
pub fn address_for(peer: Ipv4Addr, own: &[(Ipv4Addr, u8)]) -> Option<Ipv4Addr> {
    own.iter()
        .filter(|(ip, len)| (1..=32).contains(len) && !ip.is_loopback())
        .find(|(ip, len)| {
            let mask = u32::MAX << (32 - u32::from(*len));
            u32::from(*ip) & mask == u32::from(peer) & mask
        })
        .map(|(ip, _)| *ip)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-shot query as the moto g(60) sends it (QM, one question).
    fn query(id: u16, name: &str, qtype: u16, class: u16) -> Vec<u8> {
        let mut q = id.to_be_bytes().to_vec();
        q.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        q.extend(encode_name(name));
        q.extend_from_slice(&qtype.to_be_bytes());
        q.extend_from_slice(&class.to_be_bytes());
        q
    }

    fn u16_at(b: &[u8], i: usize) -> u16 {
        u16::from_be_bytes([b[i], b[i + 1]])
    }

    const V4: Ipv4Addr = Ipv4Addr::new(192, 168, 86, 69);

    #[test]
    fn answers_an_a_lookup_with_the_id_question_and_address() {
        let q = query(0xBEEF, "hpomenmax.local", TYPE_A, 1);
        let r = legacy_answer(&q, "HPOMENMAX", Some(V4), &[]).unwrap();
        assert_eq!(u16_at(&r, 0), 0xBEEF);
        assert_eq!(u16_at(&r, 2), 0x8400);
        assert_eq!((u16_at(&r, 4), u16_at(&r, 6)), (1, 1));
        // The question is echoed, then the A record: same name, type A, class IN, TTL 10, 4 bytes.
        let qlen = q.len() - 12;
        assert_eq!(&r[12..12 + qlen], &q[12..]);
        let a = &r[12 + qlen..];
        let name = encode_name("hpomenmax.local");
        assert_eq!(&a[..name.len()], &name[..]);
        let rest = &a[name.len()..];
        assert_eq!(u16_at(rest, 0), TYPE_A);
        assert_eq!(u16_at(rest, 2), CLASS_IN);
        assert_eq!(u32::from_be_bytes([rest[4], rest[5], rest[6], rest[7]]), 10);
        assert_eq!(u16_at(rest, 8), 4);
        assert_eq!(&rest[10..14], &[192, 168, 86, 69]);
    }

    #[test]
    fn answers_aaaa_with_every_address_given() {
        let v6: Vec<Ipv6Addr> = vec!["fe80::1".parse().unwrap(), "fdf2::5".parse().unwrap()];
        let r = legacy_answer(&query(1, "pc.local", TYPE_AAAA, 1), "pc", Some(V4), &v6).unwrap();
        assert_eq!(u16_at(&r, 6), 2);
    }

    #[test]
    fn names_match_case_insensitively() {
        assert!(legacy_answer(
            &query(1, "HpOmenMax.LOCAL", TYPE_A, 1),
            "hpomenmax",
            Some(V4),
            &[]
        )
        .is_some());
    }

    #[test]
    fn other_names_types_and_responses_get_nothing() {
        assert!(legacy_answer(&query(1, "other.local", TYPE_A, 1), "pc", Some(V4), &[]).is_none());
        assert!(legacy_answer(&query(1, "pc.local", 16, 1), "pc", Some(V4), &[]).is_none());
        // AAAA with no IPv6 address: nothing to say.
        assert!(legacy_answer(&query(1, "pc.local", TYPE_AAAA, 1), "pc", Some(V4), &[]).is_none());
        let mut response = query(1, "pc.local", TYPE_A, 1);
        response[2] = 0x84;
        assert!(legacy_answer(&response, "pc", Some(V4), &[]).is_none());
        assert!(legacy_answer(&[0; 5], "pc", Some(V4), &[]).is_none());
    }

    #[test]
    fn the_unicast_response_bit_is_dropped_from_the_echoed_question() {
        let r = legacy_answer(&query(1, "pc.local", TYPE_A, 0x8001), "pc", Some(V4), &[]).unwrap();
        let qend = 12 + encode_name("pc.local").len();
        assert_eq!(u16_at(&r, qend + 2), 1);
    }

    #[test]
    fn compressed_names_and_loops_are_handled() {
        // Header, then a pointer to itself: must not loop forever.
        let mut q = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0xC0, 12, 0, 1, 0, 1];
        assert!(legacy_answer(&q, "pc", Some(V4), &[]).is_none());
        q.truncate(14);
        assert!(legacy_answer(&q, "pc", Some(V4), &[]).is_none());
    }

    #[test]
    fn the_address_on_the_askers_subnet_is_chosen() {
        let own = [
            (Ipv4Addr::new(127, 0, 0, 1), 8),
            (Ipv4Addr::new(172, 20, 0, 1), 20),
            (Ipv4Addr::new(192, 168, 86, 69), 24),
        ];
        assert_eq!(
            address_for(Ipv4Addr::new(192, 168, 86, 167), &own),
            Some(V4)
        );
        assert_eq!(address_for(Ipv4Addr::new(10, 0, 0, 2), &own), None);
        // A /0 would match everyone; interfaces never have one, but it must not count.
        assert_eq!(address_for(Ipv4Addr::new(10, 0, 0, 2), &[(V4, 0)]), None);
    }
}
