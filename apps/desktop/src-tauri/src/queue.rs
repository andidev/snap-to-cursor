//! In-memory request queue connecting agent asks (MCP tools) to the phone.
//!
//! Every `wait` ends with an answer (resolved or still pending), and entries
//! expire after `REQUEST_TTL_SECS`, so nothing hangs forever. A capture
//! resolves only the request it was sent for.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};
use rand::RngExt;
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, watch};
use tokio::time::Instant;

use crate::config::REQUEST_TTL_SECS;
use crate::store::{CaptureKind, CaptureRecord};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PendingRequest {
    pub id: String,
    pub kind: CaptureKind,
    pub prompt: String,
    pub max_seconds: Option<u32>,
    pub frames: u32,
    /// Wall clock, for display only. Expiry uses tokio's clock.
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Captured(CaptureRecord),
    Declined { reason: Option<String> },
}

#[derive(Debug, Clone, PartialEq)]
pub enum WaitResult {
    Resolved(Outcome),
    StillPending,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueError {
    /// No such request: never existed, expired, or its outcome was already collected.
    Unknown,
    AlreadyResolved,
}

struct Entry {
    request: PendingRequest,
    deadline: Instant,
    outcome: Option<Outcome>,
    seq: u64,
}

#[derive(Default)]
struct Inner {
    entries: HashMap<String, Entry>,
    next_seq: u64,
}

pub struct Queue {
    inner: Mutex<Inner>,
    /// Bumped on every state change; wakes in-flight `wait`s.
    wake: watch::Sender<u64>,
    /// Fires on any change to `pending()`.
    changes: broadcast::Sender<()>,
}

impl Queue {
    pub fn new() -> Arc<Queue> {
        Arc::new(Queue {
            inner: Mutex::new(Inner::default()),
            wake: watch::channel(0).0,
            changes: broadcast::channel(16).0,
        })
    }

    /// Drops expired entries; returns true if a pending one was removed.
    fn sweep(inner: &mut Inner) -> bool {
        let now = Instant::now();
        let mut pending_dropped = false;
        inner.entries.retain(|_, e| {
            let keep = e.deadline > now;
            if !keep && e.outcome.is_none() {
                pending_dropped = true;
            }
            keep
        });
        pending_dropped
    }

    fn notify(&self, pending_changed: bool) {
        self.wake.send_modify(|v| *v = v.wrapping_add(1));
        if pending_changed {
            let _ = self.changes.send(());
        }
    }

    pub fn create(
        &self,
        kind: CaptureKind,
        prompt: String,
        max_seconds: Option<u32>,
        frames: u32,
    ) -> PendingRequest {
        let request;
        {
            let mut inner = self.inner.lock().unwrap();
            Self::sweep(&mut inner);
            let id = loop {
                let id = random_id();
                if !inner.entries.contains_key(&id) {
                    break id;
                }
            };
            request = PendingRequest {
                id: id.clone(),
                kind,
                prompt,
                max_seconds,
                frames,
                created_at: Utc::now(),
            };
            let seq = inner.next_seq;
            inner.next_seq += 1;
            inner.entries.insert(
                id,
                Entry {
                    request: request.clone(),
                    deadline: Instant::now() + Duration::from_secs(REQUEST_TTL_SECS),
                    outcome: None,
                    seq,
                },
            );
        }
        self.notify(true);
        request
    }

    /// Waits up to `timeout` for the outcome of `id`, collecting (removing) it.
    ///
    /// If two `wait`s on the same id are in flight, whichever sees the outcome
    /// first collects it; the other gets `Err(Unknown)`.
    pub async fn wait(&self, id: &str, timeout: Duration) -> Result<WaitResult, QueueError> {
        let give_up = Instant::now() + timeout;
        // Subscribe before the first check so no resolve can slip between.
        let mut rx = self.wake.subscribe();
        loop {
            let (expired, entry_deadline) = {
                let mut inner = self.inner.lock().unwrap();
                let swept = Self::sweep(&mut inner);
                let result = match inner.entries.get(id) {
                    None => Some(Err(QueueError::Unknown)),
                    Some(e) if e.outcome.is_some() => {
                        let outcome = inner.entries.remove(id).unwrap().outcome.unwrap();
                        Some(Ok(WaitResult::Resolved(outcome)))
                    }
                    Some(_) => None,
                };
                if let Some(r) = result {
                    drop(inner);
                    if swept {
                        self.notify(true);
                    }
                    return r;
                }
                (swept, inner.entries[id].deadline)
            };
            if expired {
                self.notify(true);
            }
            if Instant::now() >= give_up {
                return Ok(WaitResult::StillPending);
            }
            let sleep_until = give_up.min(entry_deadline);
            tokio::select! {
                _ = rx.changed() => {}
                _ = tokio::time::sleep_until(sleep_until) => {}
            }
        }
    }

    pub fn resolve(&self, id: &str, outcome: Outcome) -> Result<(), QueueError> {
        let (result, swept) = {
            let mut inner = self.inner.lock().unwrap();
            let swept = Self::sweep(&mut inner);
            let result = match inner.entries.get_mut(id) {
                None => Err(QueueError::Unknown),
                Some(e) if e.outcome.is_some() => Err(QueueError::AlreadyResolved),
                Some(e) => {
                    e.outcome = Some(outcome);
                    // A late capture still gets a full TTL to be collected.
                    e.deadline = Instant::now() + Duration::from_secs(REQUEST_TTL_SECS);
                    Ok(())
                }
            };
            (result, swept)
        };
        if swept || result.is_ok() {
            self.notify(true);
        }
        result
    }

    /// Background task: expires entries on time and broadcasts on `subscribe`
    /// when a pending request is dropped, even if nobody else touches the
    /// queue. Spawn it once; it runs until the runtime shuts down.
    pub async fn run_expiry(self: Arc<Self>) {
        // Subscribe before each look at the entries so a `create` that lands
        // in between is not missed.
        let mut rx = self.wake.subscribe();
        loop {
            let (swept, next) = {
                let mut inner = self.inner.lock().unwrap();
                let swept = Self::sweep(&mut inner);
                (swept, inner.entries.values().map(|e| e.deadline).min())
            };
            if swept {
                self.notify(true);
            }
            match next {
                Some(deadline) => {
                    tokio::select! {
                        _ = rx.changed() => {}
                        _ = tokio::time::sleep_until(deadline) => {}
                    }
                }
                None => {
                    if rx.changed().await.is_err() {
                        return;
                    }
                }
            }
        }
    }

    /// Unresolved requests, newest first.
    pub fn pending(&self) -> Vec<PendingRequest> {
        let (mut list, swept) = {
            let mut inner = self.inner.lock().unwrap();
            let swept = Self::sweep(&mut inner);
            let list: Vec<(u64, PendingRequest)> = inner
                .entries
                .values()
                .filter(|e| e.outcome.is_none())
                .map(|e| (e.seq, e.request.clone()))
                .collect();
            (list, swept)
        };
        if swept {
            self.notify(true);
        }
        list.sort_by_key(|a| std::cmp::Reverse(a.0));
        list.into_iter().map(|(_, r)| r).collect()
    }

    /// The still-pending request `id`, or why it is not: `Unknown` (never existed or
    /// expired) / `AlreadyResolved`. Lets callers fail fast before accepting a big upload.
    pub fn lookup(&self, id: &str) -> Result<PendingRequest, QueueError> {
        let (result, swept) = {
            let mut inner = self.inner.lock().unwrap();
            let swept = Self::sweep(&mut inner);
            let result = match inner.entries.get(id) {
                None => Err(QueueError::Unknown),
                Some(e) if e.outcome.is_some() => Err(QueueError::AlreadyResolved),
                Some(e) => Ok(e.request.clone()),
            };
            (result, swept)
        };
        if swept {
            self.notify(true);
        }
        result
    }

    /// The request `id` as created, whether still pending or resolved but not yet
    /// collected; `None` if unknown or expired. Lets a waiter recover its parameters.
    pub fn request(&self, id: &str) -> Option<PendingRequest> {
        let (result, swept) = {
            let mut inner = self.inner.lock().unwrap();
            let swept = Self::sweep(&mut inner);
            (inner.entries.get(id).map(|e| e.request.clone()), swept)
        };
        if swept {
            self.notify(true);
        }
        result
    }

    pub fn subscribe(&self) -> broadcast::Receiver<()> {
        self.changes.subscribe()
    }
}

fn random_id() -> String {
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let mut rng = rand::rng();
    (0..8)
        .map(|_| CHARS[rng.random_range(0..CHARS.len())] as char)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn record(id: &str) -> CaptureRecord {
        CaptureRecord {
            request_id: Some(id.to_string()),
            kind: CaptureKind::Photo,
            path: PathBuf::from(format!("/tmp/{id}.jpg")),
            mime: "image/jpeg".into(),
            bytes: 3,
            captured_at: Utc::now(),
            prompt: None,
            origin: crate::store::Origin::Agent,
            name: None,
            media: None,
        }
    }

    fn photo(q: &Queue, prompt: &str) -> PendingRequest {
        q.create(CaptureKind::Photo, prompt.into(), None, 1)
    }

    #[test]
    fn ids_are_eight_lowercase_alphanumeric() {
        let q = Queue::new();
        let r = photo(&q, "x");
        assert_eq!(r.id.len(), 8);
        assert!(r
            .id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()));
    }

    #[tokio::test(start_paused = true)]
    async fn wait_returns_capture_when_resolved() {
        let q = Queue::new();
        let r = photo(&q, "whiteboard");
        let q2 = q.clone();
        let id = r.id.clone();
        let waiter = tokio::spawn(async move { q2.wait(&id, Duration::from_secs(30)).await });
        tokio::time::sleep(Duration::from_secs(1)).await;
        let rec = record(&r.id);
        q.resolve(&r.id, Outcome::Captured(rec.clone())).unwrap();
        assert_eq!(
            waiter.await.unwrap(),
            Ok(WaitResult::Resolved(Outcome::Captured(rec)))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn wait_returns_declined() {
        let q = Queue::new();
        let r = photo(&q, "x");
        let out = Outcome::Declined {
            reason: Some("no".into()),
        };
        q.resolve(&r.id, out.clone()).unwrap();
        assert_eq!(
            q.wait(&r.id, Duration::from_secs(1)).await,
            Ok(WaitResult::Resolved(out))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn wait_times_out_still_pending_and_request_stays_listed() {
        let q = Queue::new();
        let r = photo(&q, "x");
        assert_eq!(
            q.wait(&r.id, Duration::from_secs(5)).await,
            Ok(WaitResult::StillPending)
        );
        assert_eq!(q.pending(), vec![r]);
    }

    #[tokio::test(start_paused = true)]
    async fn capture_after_wait_timeout_is_held_for_next_wait() {
        let q = Queue::new();
        let r = photo(&q, "x");
        assert_eq!(
            q.wait(&r.id, Duration::from_secs(5)).await,
            Ok(WaitResult::StillPending)
        );
        let rec = record(&r.id);
        q.resolve(&r.id, Outcome::Captured(rec.clone())).unwrap();
        assert!(q.pending().is_empty());
        assert_eq!(
            q.wait(&r.id, Duration::from_secs(5)).await,
            Ok(WaitResult::Resolved(Outcome::Captured(rec)))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn outcome_collected_once() {
        let q = Queue::new();
        let r = photo(&q, "x");
        q.resolve(&r.id, Outcome::Captured(record(&r.id))).unwrap();
        assert!(matches!(
            q.wait(&r.id, Duration::from_secs(1)).await,
            Ok(WaitResult::Resolved(_))
        ));
        assert_eq!(
            q.wait(&r.id, Duration::from_secs(1)).await,
            Err(QueueError::Unknown)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn two_requests_resolve_independently() {
        let q = Queue::new();
        let a = photo(&q, "a");
        let b = photo(&q, "b");
        let rec_b = record(&b.id);
        q.resolve(&b.id, Outcome::Captured(rec_b.clone())).unwrap();
        assert_eq!(
            q.wait(&a.id, Duration::from_secs(1)).await,
            Ok(WaitResult::StillPending)
        );
        assert_eq!(
            q.wait(&b.id, Duration::from_secs(1)).await,
            Ok(WaitResult::Resolved(Outcome::Captured(rec_b)))
        );
        assert_eq!(q.pending(), vec![a]);
    }

    #[tokio::test(start_paused = true)]
    async fn resolve_twice_is_already_resolved() {
        let q = Queue::new();
        let r = photo(&q, "x");
        q.resolve(&r.id, Outcome::Declined { reason: None })
            .unwrap();
        assert_eq!(
            q.resolve(&r.id, Outcome::Declined { reason: None }),
            Err(QueueError::AlreadyResolved)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn resolve_unknown_is_unknown() {
        let q = Queue::new();
        assert_eq!(
            q.resolve("nope1234", Outcome::Declined { reason: None }),
            Err(QueueError::Unknown)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn request_is_available_until_collected() {
        let q = Queue::new();
        let r = photo(&q, "x");
        assert_eq!(q.request(&r.id), Some(r.clone()));
        q.resolve(&r.id, Outcome::Declined { reason: None })
            .unwrap();
        assert_eq!(
            q.request(&r.id),
            Some(r.clone()),
            "resolved but not yet collected"
        );
        q.wait(&r.id, Duration::from_secs(1)).await.unwrap();
        assert_eq!(q.request(&r.id), None);
        assert_eq!(q.request("nope1234"), None);
    }

    #[tokio::test(start_paused = true)]
    async fn pending_newest_first() {
        let q = Queue::new();
        let a = photo(&q, "a");
        let b = photo(&q, "b");
        let c = photo(&q, "c");
        assert_eq!(q.pending(), vec![c, b, a]);
    }

    #[tokio::test(start_paused = true)]
    async fn subscribe_fires_on_create_and_resolve() {
        let q = Queue::new();
        let mut rx = q.subscribe();
        let r = photo(&q, "x");
        assert!(rx.try_recv().is_ok());
        q.resolve(&r.id, Outcome::Declined { reason: None })
            .unwrap();
        assert!(rx.try_recv().is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn expires_after_ttl() {
        let q = Queue::new();
        let r = photo(&q, "x");
        tokio::time::sleep(Duration::from_secs(REQUEST_TTL_SECS + 1)).await;
        assert!(q.pending().is_empty());
        assert_eq!(
            q.wait(&r.id, Duration::from_secs(1)).await,
            Err(QueueError::Unknown)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn held_outcome_expires_after_ttl() {
        let q = Queue::new();
        let r = photo(&q, "x");
        q.resolve(&r.id, Outcome::Declined { reason: None })
            .unwrap();
        tokio::time::sleep(Duration::from_secs(REQUEST_TTL_SECS + 1)).await;
        assert_eq!(
            q.wait(&r.id, Duration::from_secs(1)).await,
            Err(QueueError::Unknown)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn late_outcome_gets_a_full_ttl_to_be_collected() {
        let q = Queue::new();
        let r = photo(&q, "x");
        tokio::time::sleep(Duration::from_secs(REQUEST_TTL_SECS - 10)).await;
        q.resolve(&r.id, Outcome::Declined { reason: None })
            .unwrap();
        // Past the creation deadline, but within a TTL of the resolution.
        tokio::time::sleep(Duration::from_secs(100)).await;
        assert_eq!(
            q.wait(&r.id, Duration::from_secs(1)).await,
            Ok(WaitResult::Resolved(Outcome::Declined { reason: None }))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn wait_longer_than_ttl_ends_unknown_not_hang() {
        let q = Queue::new();
        let r = photo(&q, "x");
        assert_eq!(
            q.wait(&r.id, Duration::from_secs(REQUEST_TTL_SECS * 2))
                .await,
            Err(QueueError::Unknown)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn expiry_fires_subscribe_without_other_calls() {
        let q = Queue::new();
        let mut rx = q.subscribe();
        photo(&q, "x");
        rx.try_recv().unwrap(); // create event
        tokio::spawn(q.clone().run_expiry());
        tokio::time::sleep(Duration::from_secs(REQUEST_TTL_SECS + 1)).await;
        assert!(rx.try_recv().is_ok(), "expiry must broadcast");
        assert!(q.pending().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn expiry_task_picks_up_new_earlier_deadline() {
        let q = Queue::new();
        tokio::spawn(q.clone().run_expiry());
        tokio::time::sleep(Duration::from_secs(10)).await; // task idles on empty queue
        let mut rx = q.subscribe();
        photo(&q, "x");
        rx.try_recv().unwrap(); // create event
        tokio::time::sleep(Duration::from_secs(REQUEST_TTL_SECS + 1)).await;
        assert!(rx.try_recv().is_ok(), "expiry must broadcast");
        assert!(q.pending().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn already_resolved_path_broadcasts_when_sweep_removed_something() {
        let q = Queue::new();
        photo(&q, "b"); // expires first
        tokio::time::sleep(Duration::from_secs(10)).await;
        let a = photo(&q, "a");
        q.resolve(&a.id, Outcome::Declined { reason: None })
            .unwrap();
        tokio::time::sleep(Duration::from_secs(REQUEST_TTL_SECS - 5)).await; // b expired, a alive
        let mut rx = q.subscribe();
        assert_eq!(
            q.resolve(&a.id, Outcome::Declined { reason: None }),
            Err(QueueError::AlreadyResolved)
        );
        assert!(rx.try_recv().is_ok(), "sweep removed b; must broadcast");
    }
}
