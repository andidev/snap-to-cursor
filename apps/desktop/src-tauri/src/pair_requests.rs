//! "Pair this phone" requests: an unpaired phone asks, the owner allows or denies it in
//! Settings, and the phone that asked (and only it: it holds the request's secret id) collects
//! the pairing token.
//!
//! One request is open at a time; a newer one replaces it. The phone and the Mac both show the
//! request's short code, so the owner can tell their phone's request from someone else's.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::{Rng, RngExt};
use serde::Serialize;

/// An unanswered request lapses after this long.
pub const REQUEST_TTL: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    Pending,
    Allowed,
    Denied,
}

struct Entry {
    id: String,
    code: String,
    device: String,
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
    /// False when it replaced a request that was still open (Settings is already showing one).
    #[serde(skip)]
    pub first: bool,
}

/// Where a request stands, as the phone that made it sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Poll {
    Pending,
    Allowed,
    Denied,
    /// Unknown id: never made, lapsed, replaced, or already collected.
    Gone,
}

pub struct PairRequests {
    ttl: Duration,
    entry: Mutex<Option<Entry>>,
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
        PairRequests {
            ttl,
            entry: Mutex::new(None),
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

    /// Open a request from `device` (a short label such as "iPhone · Safari"), replacing any other.
    pub fn create(&self, device: String) -> NewRequest {
        let mut slot = self.entry.lock().unwrap();
        let first = !self
            .live(&mut slot)
            .is_some_and(|e| e.answer == Answer::Pending);
        let id = secret_id();
        let code = format!("{:04}", rand::rng().random_range(0..10_000));
        *slot = Some(Entry {
            id: id.clone(),
            code: code.clone(),
            device,
            created: Instant::now(),
            answer: Answer::Pending,
        });
        drop(slot);
        self.notify();
        NewRequest { id, code, first }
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
        drop(slot);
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
                *slot = None;
                Poll::Allowed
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

/// A short label for the phone from its User-Agent, such as "iPhone · Safari".
pub fn device_label(user_agent: &str) -> String {
    let ua = user_agent;
    let device = if ua.contains("iPhone") {
        "iPhone".to_string()
    } else if ua.contains("iPad") {
        "iPad".to_string()
    } else if ua.contains("Android") {
        crate::i18n::t("pair-device-android", &[])
    } else if ua.contains("Macintosh") {
        "Mac".to_string()
    } else {
        crate::i18n::t("pair-device-phone", &[])
    };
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

    #[test]
    fn allowed_request_is_collected_once() {
        let r = PairRequests::default();
        let req = r.create("iPhone".into());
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
        assert_eq!(r.poll(&req.id), Poll::Allowed);
        assert_eq!(r.poll(&req.id), Poll::Gone);
    }

    #[test]
    fn denied_request_reports_denied() {
        let r = PairRequests::default();
        let req = r.create("iPhone".into());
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
        r.create("iPhone".into());
        assert_eq!(r.poll("guess"), Poll::Gone);
    }

    #[test]
    fn newer_request_replaces_older() {
        let r = PairRequests::default();
        let a = r.create("iPhone".into());
        let b = r.create("iPad".into());
        assert!(!b.first);
        assert_eq!(r.poll(&a.id), Poll::Gone);
        assert_eq!(r.pending().unwrap().device, "iPad");
    }

    #[test]
    fn answer_must_name_the_open_request() {
        let r = PairRequests::default();
        let a = r.create("iPhone".into());
        let b = r.create("iPad".into());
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
        let req = r.create("iPhone".into());
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(r.pending(), None);
        assert!(!r.answer(&req.code, true));
        assert_eq!(r.poll(&req.id), Poll::Gone);
        assert!(r.create("iPhone".into()).first);
    }

    #[tokio::test]
    async fn wait_returns_when_answered() {
        let r = std::sync::Arc::new(PairRequests::default());
        let req = r.create("iPhone".into());
        let r2 = r.clone();
        let code = req.code.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            r2.answer(&code, true);
        });
        assert_eq!(r.wait(&req.id, Duration::from_secs(5)).await, Poll::Allowed);
    }

    #[tokio::test]
    async fn wait_times_out_while_pending() {
        let r = PairRequests::default();
        let req = r.create("iPhone".into());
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
    }
}
