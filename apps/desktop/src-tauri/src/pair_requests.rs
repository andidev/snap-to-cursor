//! "Pair this phone" requests: an unpaired phone asks, the owner allows or denies it in
//! Settings, and the phone that asked (and only it: it holds the request's secret id) collects
//! the answer; an allowed phone then agrees its key with the computer over the public key it
//! sent with the request.
//!
//! One request is open at a time. The phone that made it may ask again (replacing it); another
//! phone waits until it is answered or lapses, so nobody on the network can keep pushing the
//! owner's request out. A phone the owner denied waits [`DENIED_WAIT`] before asking again. The
//! phone and the Mac both show the request's short code, so the owner can tell their phone's
//! request from someone else's.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::{Rng, RngExt};
use serde::Serialize;

/// An unanswered request lapses after this long.
pub const REQUEST_TTL: Duration = Duration::from_secs(120);
/// How long a phone the owner denied waits before it may ask again.
pub const DENIED_WAIT: Duration = Duration::from_secs(120);
/// Denied phones remembered at most; the oldest is forgotten first.
const DENIED_MAX: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    Pending,
    Allowed,
    Denied,
}

struct Entry {
    peer: IpAddr,
    id: String,
    code: String,
    device: String,
    /// The phone's X25519 public key, for the key agreed once the owner allows it.
    phone_pub: [u8; 32],
    created: Instant,
    answer: Answer,
}

/// What Settings shows for the open request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PairRequestView {
    pub code: String,
    pub device: String,
}

/// A new request, as the phone gets it back.
#[derive(Debug, Clone, Serialize)]
pub struct NewRequest {
    pub id: String,
    pub code: String,
    /// False when it replaced this phone's own open request (Settings is already showing it).
    #[serde(skip)]
    pub first: bool,
}

/// Another phone's request is open, or this phone was just denied: ask again after `retry_after`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Busy {
    pub retry_after: Duration,
}

/// Where a request stands, as the phone that made it sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Poll {
    Pending,
    /// The owner allowed it: the phone's public key and label, to pair it with.
    Allowed {
        phone_pub: [u8; 32],
        device: String,
    },
    Denied,
    /// Unknown id: never made, lapsed, replaced, or already collected.
    Gone,
}

pub struct PairRequests {
    ttl: Duration,
    denied_wait: Duration,
    entry: Mutex<Option<Entry>>,
    /// Phones the owner denied, and when.
    denied: Mutex<HashMap<IpAddr, Instant>>,
    changes: tokio::sync::watch::Sender<u64>,
}

impl Default for PairRequests {
    fn default() -> PairRequests {
        PairRequests::with_ttl(REQUEST_TTL)
    }
}

fn secret_id() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

impl PairRequests {
    pub fn with_ttl(ttl: Duration) -> PairRequests {
        PairRequests::with_limits(ttl, DENIED_WAIT)
    }

    pub fn with_limits(ttl: Duration, denied_wait: Duration) -> PairRequests {
        PairRequests {
            ttl,
            denied_wait,
            entry: Mutex::new(None),
            denied: Mutex::new(HashMap::new()),
            changes: tokio::sync::watch::Sender::new(0),
        }
    }

    fn notify(&self) {
        self.changes.send_modify(|n| *n += 1);
    }

    /// Drop the entry when it is unanswered and older than the TTL.
    fn live<'a>(&self, slot: &'a mut Option<Entry>) -> Option<&'a mut Entry> {
        if slot
            .as_ref()
            .is_some_and(|e| e.answer == Answer::Pending && e.created.elapsed() >= self.ttl)
        {
            *slot = None;
        }
        slot.as_mut()
    }

    /// Open a request from `device` (a short label such as "iPhone · Safari") at `peer`, holding
    /// the phone's public key `phone_pub`. It replaces `peer`'s own open request; while another
    /// phone's is open, or soon after the owner denied `peer`, it is refused.
    pub fn create(
        &self,
        device: String,
        peer: IpAddr,
        phone_pub: [u8; 32],
    ) -> Result<NewRequest, Busy> {
        {
            let mut denied = self.denied.lock().unwrap();
            denied.retain(|_, at| at.elapsed() < self.denied_wait);
            if let Some(at) = denied.get(&peer) {
                return Err(Busy {
                    retry_after: self.denied_wait.saturating_sub(at.elapsed()),
                });
            }
        }
        let mut slot = self.entry.lock().unwrap();
        let open = self
            .live(&mut slot)
            .filter(|e| e.answer == Answer::Pending)
            .map(|e| (e.peer, e.created));
        if let Some((owner, created)) = open {
            if owner != peer {
                return Err(Busy {
                    retry_after: self.ttl.saturating_sub(created.elapsed()),
                });
            }
        }
        let id = secret_id();
        let code = format!("{:04}", rand::rng().random_range(0..10_000));
        *slot = Some(Entry {
            peer,
            id: id.clone(),
            code: code.clone(),
            device,
            phone_pub,
            created: Instant::now(),
            answer: Answer::Pending,
        });
        drop(slot);
        self.notify();
        Ok(NewRequest {
            id,
            code,
            first: open.is_none(),
        })
    }

    /// The request waiting for the owner, if any.
    pub fn pending(&self) -> Option<PairRequestView> {
        let mut slot = self.entry.lock().unwrap();
        self.live(&mut slot)
            .filter(|e| e.answer == Answer::Pending)
            .map(|e| PairRequestView {
                code: e.code.clone(),
                device: e.device.clone(),
            })
    }

    /// Allow or deny the open request whose code is `code`. False when it is no longer open
    /// (lapsed, or replaced by another phone's request since Settings showed it).
    pub fn answer(&self, code: &str, allow: bool) -> bool {
        let mut slot = self.entry.lock().unwrap();
        let Some(e) = self.live(&mut slot) else {
            return false;
        };
        if e.answer != Answer::Pending || e.code != code {
            return false;
        }
        e.answer = if allow {
            Answer::Allowed
        } else {
            Answer::Denied
        };
        let peer = e.peer;
        drop(slot);
        if !allow {
            let mut denied = self.denied.lock().unwrap();
            if denied.len() >= DENIED_MAX {
                if let Some(oldest) = denied.iter().min_by_key(|(_, at)| **at).map(|(p, _)| *p) {
                    denied.remove(&oldest);
                }
            }
            denied.insert(peer, Instant::now());
        }
        self.notify();
        true
    }

    /// Where request `id` stands. An answer is handed out once: the entry goes when it is read.
    pub fn poll(&self, id: &str) -> Poll {
        let mut slot = self.entry.lock().unwrap();
        let Some(e) = self.live(&mut slot) else {
            return Poll::Gone;
        };
        if !bool::from(subtle::ConstantTimeEq::ct_eq(
            e.id.as_bytes(),
            id.as_bytes(),
        )) {
            return Poll::Gone;
        }
        match e.answer {
            Answer::Pending => Poll::Pending,
            Answer::Allowed => {
                let e = slot.take().expect("the live entry");
                Poll::Allowed {
                    phone_pub: e.phone_pub,
                    device: e.device,
                }
            }
            Answer::Denied => {
                *slot = None;
                Poll::Denied
            }
        }
    }

    /// `poll`, but while the request is pending wait up to `timeout` for it to be answered.
    pub async fn wait(&self, id: &str, timeout: Duration) -> Poll {
        let deadline = tokio::time::Instant::now() + timeout;
        let mut changes = self.changes.subscribe();
        loop {
            let now = self.poll(id);
            if now != Poll::Pending {
                return now;
            }
            // A lapse sends no change; the poll at the deadline sees it.
            if tokio::time::timeout_at(deadline, changes.changed())
                .await
                .is_err()
            {
                return self.poll(id);
            }
        }
    }
}

/// What a phone page may say about itself when it pairs: it runs as a Home Screen app.
pub const HOME_SCREEN: &str = "home-screen";

/// A phone's label from its User-Agent and the page's own `label`: "iPhone · Home Screen" when
/// the page says [`HOME_SCREEN`], else [`device_label`]. Any other `label` is ignored, so no
/// text a phone sends is ever stored or shown.
pub fn phone_label(user_agent: &str, label: Option<&str>) -> String {
    if label == Some(HOME_SCREEN) {
        let home = crate::i18n::t("pair-device-home-screen", &[]);
        format!("{} \u{b7} {home}", device_name(user_agent))
    } else {
        device_label(user_agent)
    }
}

fn device_name(ua: &str) -> String {
    if ua.contains("iPhone") {
        "iPhone".to_string()
    } else if ua.contains("iPad") {
        "iPad".to_string()
    } else if ua.contains("Android") {
        crate::i18n::t("pair-device-android", &[])
    } else if ua.contains("Macintosh") {
        "Mac".to_string()
    } else {
        crate::i18n::t("pair-device-phone", &[])
    }
}

/// A short label for the phone from its User-Agent, such as "iPhone · Safari".
pub fn device_label(user_agent: &str) -> String {
    let ua = user_agent;
    let device = device_name(ua);
    let browser = if ua.contains("CriOS") {
        Some("Chrome")
    } else if ua.contains("FxiOS") || ua.contains("Firefox") {
        Some("Firefox")
    } else if ua.contains("EdgiOS") || ua.contains("EdgA") || ua.contains("Edg/") {
        Some("Edge")
    } else if ua.contains("Chrome") {
        Some("Chrome")
    } else if ua.contains("Safari") {
        Some("Safari")
    } else {
        None
    };
    match browser {
        Some(b) => format!("{device} \u{b7} {b}"),
        None => device,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P1: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(192, 168, 1, 20));
    const P2: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(192, 168, 1, 21));
    const PUB: [u8; 32] = [7; 32];

    fn allowed(device: &str) -> Poll {
        Poll::Allowed {
            phone_pub: PUB,
            device: device.into(),
        }
    }

    #[test]
    fn another_phone_waits_while_a_request_is_open() {
        let r = PairRequests::default();
        let a = r.create("iPhone".into(), P1, PUB).unwrap();
        let busy = r.create("iPad".into(), P2, PUB).unwrap_err();
        assert!(busy.retry_after > Duration::ZERO && busy.retry_after <= REQUEST_TTL);
        assert_eq!(r.poll(&a.id), Poll::Pending, "the first request stays open");
        assert_eq!(r.pending().unwrap().device, "iPhone");
    }

    #[test]
    fn another_phone_may_ask_once_the_request_is_answered() {
        let r = PairRequests::default();
        let a = r.create("iPhone".into(), P1, PUB).unwrap();
        assert!(r.answer(&a.code, true));
        assert!(r.create("iPad".into(), P2, PUB).unwrap().first);
    }

    #[test]
    fn denied_phone_waits_before_asking_again() {
        let r = PairRequests::default();
        let a = r.create("iPhone".into(), P1, PUB).unwrap();
        assert!(r.answer(&a.code, false));
        let busy = r.create("iPhone".into(), P1, PUB).unwrap_err();
        assert!(busy.retry_after > Duration::ZERO && busy.retry_after <= DENIED_WAIT);
        assert!(
            r.create("iPad".into(), P2, PUB).is_ok(),
            "other phones aren't held up"
        );
    }

    #[test]
    fn denied_phone_may_ask_again_later() {
        let r = PairRequests::with_limits(REQUEST_TTL, Duration::from_millis(1));
        let a = r.create("iPhone".into(), P1, PUB).unwrap();
        assert!(r.answer(&a.code, false));
        assert_eq!(r.poll(&a.id), Poll::Denied);
        std::thread::sleep(Duration::from_millis(5));
        assert!(r.create("iPhone".into(), P1, PUB).is_ok());
    }

    #[test]
    fn allowed_request_is_collected_once() {
        let r = PairRequests::default();
        let req = r.create("iPhone".into(), P1, PUB).unwrap();
        assert!(req.first);
        assert_eq!(req.code.len(), 4);
        assert_eq!(
            r.pending(),
            Some(PairRequestView {
                code: req.code.clone(),
                device: "iPhone".into()
            })
        );
        assert_eq!(r.poll(&req.id), Poll::Pending);
        assert!(r.answer(&req.code, true));
        assert_eq!(r.pending(), None);
        assert_eq!(r.poll(&req.id), allowed("iPhone"));
        assert_eq!(r.poll(&req.id), Poll::Gone);
    }

    #[test]
    fn denied_request_reports_denied() {
        let r = PairRequests::default();
        let req = r.create("iPhone".into(), P1, PUB).unwrap();
        assert!(r.answer(&req.code, false));
        assert_eq!(r.poll(&req.id), Poll::Denied);
        assert!(
            !r.answer(&req.code, true),
            "answered requests stay answered"
        );
    }

    #[test]
    fn unknown_id_is_gone() {
        let r = PairRequests::default();
        r.create("iPhone".into(), P1, PUB).unwrap();
        assert_eq!(r.poll("guess"), Poll::Gone);
    }

    #[test]
    fn same_phone_asking_again_replaces_its_request() {
        let r = PairRequests::default();
        let a = r.create("iPhone".into(), P1, PUB).unwrap();
        let b = r.create("iPad".into(), P1, PUB).unwrap();
        assert!(!b.first);
        assert_eq!(r.poll(&a.id), Poll::Gone);
        assert_eq!(r.pending().unwrap().device, "iPad");
    }

    #[test]
    fn answer_must_name_the_open_request() {
        let r = PairRequests::default();
        let a = r.create("iPhone".into(), P1, PUB).unwrap();
        let b = r.create("iPad".into(), P1, PUB).unwrap();
        if a.code != b.code {
            assert!(
                !r.answer(&a.code, true),
                "a replaced request can't be allowed"
            );
        }
        assert_eq!(r.poll(&b.id), Poll::Pending);
    }

    #[test]
    fn unanswered_request_lapses() {
        let r = PairRequests::with_ttl(Duration::from_millis(1));
        let req = r.create("iPhone".into(), P1, PUB).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(r.pending(), None);
        assert!(!r.answer(&req.code, true));
        assert_eq!(r.poll(&req.id), Poll::Gone);
        assert!(r.create("iPhone".into(), P1, PUB).unwrap().first);
    }

    #[tokio::test]
    async fn wait_returns_when_answered() {
        let r = std::sync::Arc::new(PairRequests::default());
        let req = r.create("iPhone".into(), P1, PUB).unwrap();
        let r2 = r.clone();
        let code = req.code.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            r2.answer(&code, true);
        });
        assert_eq!(
            r.wait(&req.id, Duration::from_secs(5)).await,
            allowed("iPhone")
        );
    }

    #[tokio::test]
    async fn wait_times_out_while_pending() {
        let r = PairRequests::default();
        let req = r.create("iPhone".into(), P1, PUB).unwrap();
        assert_eq!(
            r.wait(&req.id, Duration::from_millis(30)).await,
            Poll::Pending
        );
    }

    #[test]
    fn device_labels() {
        let safari = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";
        let chrome_ios = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/131.0 Mobile/15E148 Safari/604.1";
        let android = "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Mobile Safari/537.36";
        assert_eq!(device_label(safari), "iPhone \u{b7} Safari");
        assert_eq!(device_label(chrome_ios), "iPhone \u{b7} Chrome");
        assert_eq!(device_label(android), "Android phone \u{b7} Chrome");
        assert_eq!(device_label(""), "Phone");
        assert_eq!(phone_label(safari, None), "iPhone \u{b7} Safari");
        assert_eq!(
            phone_label(safari, Some(HOME_SCREEN)),
            "iPhone \u{b7} Home Screen"
        );
        assert_eq!(
            phone_label(android, Some("Pixel <script>")),
            "Android phone \u{b7} Chrome"
        );
    }
}
