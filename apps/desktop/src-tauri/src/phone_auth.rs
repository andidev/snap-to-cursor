//! Who may use `/api/*`: a paired phone, proving its own key on every request.
//!
//! # Wire format (the phone page implements this side; see `phone_crypto` for the primitives)
//!
//! `b64u` is base64url without padding. `aad([..])` joins its parts with `\n`. `seal_raw` is
//! XChaCha20-Poly1305 under the phone key: 24-byte random nonce ‖ ciphertext ‖ 16-byte tag.
//!
//! ## Requests (every `/api/*` route but `/api/events` and upload pieces)
//!
//! Headers:
//! - `X-Phone: <phone_id>` (from the `/pair/key` or `/pair/{id}` answer)
//! - `X-Time: <time_ms>`: the computer's time as the phone believes it, decimal milliseconds
//!   since 1970 (the phone keeps the offset from the last `time_ms` it was told)
//! - `X-Nonce: <b64u(16 random bytes)>`, new for every request (a retry is a new request)
//!
//! With `req_aad = aad(["req", METHOD, path, time_ms, nonce])`, where `METHOD` is upper case,
//! `path` is the URI path exactly as sent, without the query, and `time_ms` and `nonce` are the
//! header values exactly as sent:
//! - A request **with a body**: the body is `seal_raw(key, req_aad, plaintext)`, sent as
//!   `Content-Type: application/octet-stream`; there is no `X-Seal`. The plaintext is the JSON
//!   the route takes.
//! - A request **without a body** (GET, or a POST with nothing to say): header
//!   `X-Seal: b64u(seal_raw(key, req_aad, b""))`.
//!
//! Either way the computer opens the seal, which proves the key and binds method, path, time
//! and nonce. A sealed body may be at most [`SEALED_BODY_LIMIT`] bytes (else 413, plain).
//!
//! ## Answers
//!
//! Every 2xx or 4xx answer with a body from a route (not from this layer) is sealed:
//! `Content-Type: application/json`, body = the `Envelope` JSON `{v, n, c}` of
//! `seal(key, aad(["resp", METHOD, path, nonce]), body)`, with the request's own nonce. Answers
//! without a body (204) and 5xx answers are not sealed.
//!
//! ## Refusals (plain JSON, `Cache-Control: no-store`; the phone may not hold a valid key)
//!
//! - 401 `{"reason": "unknown_phone", "time_ms"}`: no `X-Phone`, or it names no phone (never
//!   paired, removed, or Unpair all). Never retried: the phone isn't paired.
//! - 401 `{"reason": "bad_seal", "time_ms"}`: the seal or event MAC doesn't check, or a nonce
//!   or seal isn't well formed.
//! - 400 `{"reason": "stale_time", "time_ms"}`: `X-Time` missing, or more than
//!   [`WINDOW_MS`] off the computer's clock. The phone takes `time_ms` and retries once.
//! - 409 `{"reason": "replayed", "time_ms"}`: this phone's nonce was already used in the window.
//!
//! ## Uploads in pieces (`crate::phone_uploads`)
//!
//! A photo, video or file, whether the owner sends it or it answers an agent's request, goes in
//! pieces of `PIECE_BYTES` = 4 194 304 bytes of plaintext (the last one shorter), so a dropped
//! connection resends only the piece in flight. Pieces may go in any order, two at a time.
//!
//! 1. `POST /api/uploads`, a sealed request with the JSON
//!    `{"name": <file name>, "type": <MIME type, may be "">, "size": <bytes>,
//!    "request_id"?: <the agent request it answers>}`.
//!    200 `{"upload_id": <b64u(16 random bytes)>, "piece_bytes": 4194304}`. The file then has
//!    `count = ceil(size / 4194304)` pieces, numbered from 0. Refused: 400 for `size` 0 or a
//!    malformed body; 413 when `size` is over the upload cap; 404 (request gone) or 409 (request
//!    already answered) for `request_id`.
//! 2. `PUT /api/uploads/{upload_id}/{n}` for each piece, `n` in decimal. Headers `X-Phone`,
//!    `X-Time` and `X-Nonce` as for any request (a new nonce for every attempt), **no** `X-Seal`;
//!    `Content-Type: application/octet-stream`; the body is
//!    `seal_raw(key, aad(["piece", upload_id, n, last, time_ms, nonce]), piece)` with `last` = `"1"`
//!    for the final piece (`n == count - 1`) and `"0"` otherwise, `time_ms` and `nonce` as sent
//!    in the headers. Piece `n` is bytes `n * 4194304 ..` of the file; every piece but the last is
//!    exactly 4194304 bytes. The answers are never sealed:
//!    - 204: written (sending a piece again rewrites it; harmless).
//!    - 400 `{"reason": "bad_piece"}`: the seal doesn't open for this upload, `n` and `last`.
//!    - 400 (text): `n` past the end, or the wrong length for piece `n`.
//!    - 404 (text): no such upload for this phone (finished, cancelled, swept, or another
//!      phone's).
//!    - 413 (text): a body over the piece and its 40-byte seal (with a little slack), refused
//!      from its `Content-Length` before it is read.
//!    - The header refusals below (401 `unknown_phone`, 400 `stale_time`, 401 `bad_seal` for a
//!      malformed nonce, 409 `replayed`).
//! 3. `GET /api/uploads/{upload_id}`, sealed: `{"received": [n, …] (ascending), "size"}`, so a
//!    phone back from a lost connection or a locked screen sends only the missing pieces. For
//!    an upload that finished in the last 30 minutes (`FINISHED_KEEP`, at most the newest 256):
//!    `{"finished": true, "status": <finish's HTTP status>, "answer": <finish's JSON body, or its
//!    text as a JSON string>}`, so a phone whose answer to finish was lost learns it instead of
//!    finishing again. While finish is still saving and delivering it (which goes on even if
//!    the phone stops waiting): `{"finishing": true}`; the phone asks again later. 404 when the
//!    upload is gone (swept, cancelled, forgotten, or the computer restarted): the phone never
//!    takes a 404 for a finished upload.
//! 4. `POST /api/uploads/{upload_id}/finish`, sealed, no body. With every piece in: what sending
//!    the file whole gave: for a free capture 200 `{"id", "kind", "delivery"}`, for a request
//!    201 `{"ok": true}` (or 404/409 when the request was answered or went away meanwhile; the
//!    file is dropped). With pieces missing: 409 `{"missing": [n, …]}`, and the upload stays
//!    open. 404 when the upload is gone.
//! 5. `DELETE /api/uploads/{upload_id}`, sealed, no body: cancels; 204, or 404 when gone.
//!
//! An upload belongs to the phone that opened it; to any other phone it is 404. One left
//! untouched (no piece, status or create) for 10 minutes (`UPLOAD_IDLE`) is removed with what
//! it received; the phone then says so and offers to send again.
//!
//! ## Event stream
//!
//! `GET /api/events?phone=<id>&time=<time_ms>&nonce=<b64u(16 bytes)>&mac=<b64u(mac)>` with
//! `mac = HMAC-SHA256(key, aad(["events", id, time_ms, nonce]))`. Time and nonce are checked
//! as for requests (same refusals). Every event's `data:` is the `Envelope` JSON of
//! `seal(key, aad(["event", <event name>]), <the event's JSON>)`. The first event is
//! `time` `{"time_ms"}`, then `build`, `pending`, `delivery`, then changes and `ping` (`{}`).
//! The stream ends when the phone is removed.
//!
//! `GET /api/events?t=<old shared token>`, while that token may still move a phone over, gets
//! only the plain `build` event and plain pings, so a page open since before the update
//! reloads into the new one. The old token and the pairing secret open nothing else.

use std::collections::{HashSet, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use subtle::ConstantTimeEq;

use crate::phone_crypto::{aad, mac, open_raw, seal};
use crate::phones::Phones;

/// How far a request's time may be from the computer's clock.
pub const WINDOW_MS: u64 = 120_000;
/// The most request nonces remembered.
pub const REPLAY_CAP: usize = 4096;
/// How long a nonce is remembered: twice the window, so a nonce can't come back on either side,
/// and a minute more. The time check uses the wall clock while nonces expire on `Instant`: when
/// the wall clock steps back (a time sync, waking from sleep), a captured request can be inside
/// the window again; the margin keeps its nonce remembered through a step of up to a minute,
/// and closes the edge where a request seen at its window's end could come back the moment its
/// nonce expires.
pub const REPLAY_TTL: Duration = Duration::from_millis(2 * WINDOW_MS + 60_000);
/// A sealed JSON body: a few KiB of plaintext and the seal's 40 bytes, with room to spare.
pub const SEALED_BODY_LIMIT: usize = 16 * 1024;

const NONCE_LEN: usize = 16;

/// Milliseconds since 1970 on this computer's clock. Pairing answers, refusals and the event
/// stream carry it, so a phone whose clock is off can correct for it.
pub fn time_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Request nonces seen in the last [`REPLAY_TTL`], at most [`REPLAY_CAP`]: expired ones go
/// first, then the oldest.
pub struct Replay {
    cap: usize,
    ttl: Duration,
    seen: Mutex<Seen>,
}

#[derive(Default)]
struct Seen {
    set: HashSet<String>,
    /// In the order they were seen, which is also the order they expire in.
    order: VecDeque<(Instant, String)>,
}

impl Default for Replay {
    fn default() -> Replay {
        Replay::with_limits(REPLAY_CAP, REPLAY_TTL)
    }
}

impl Replay {
    pub fn with_limits(cap: usize, ttl: Duration) -> Replay {
        Replay {
            cap,
            ttl,
            seen: Mutex::default(),
        }
    }

    /// Records `nonce`; false when it was already seen and hasn't expired.
    pub fn first_use(&self, nonce: &str) -> bool {
        self.first_use_at(nonce, Instant::now())
    }

    fn first_use_at(&self, nonce: &str, now: Instant) -> bool {
        let mut seen = self.seen.lock().unwrap();
        let Seen { set, order } = &mut *seen;
        while let Some((at, _)) = order.front() {
            if now.saturating_duration_since(*at) < self.ttl {
                break;
            }
            let (_, old) = order.pop_front().expect("front exists");
            set.remove(&old);
        }
        if set.contains(nonce) {
            return false;
        }
        if order.len() >= self.cap {
            if let Some((_, old)) = order.pop_front() {
                set.remove(&old);
            }
        }
        set.insert(nonce.to_string());
        order.push_back((now, nonce.to_string()));
        true
    }
}

/// Why this layer turned a request away. Plain, with the computer's time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    UnknownPhone,
    BadSeal,
    StaleTime,
    Replayed,
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        let (status, reason) = match self {
            Refusal::UnknownPhone => (StatusCode::UNAUTHORIZED, "unknown_phone"),
            Refusal::BadSeal => (StatusCode::UNAUTHORIZED, "bad_seal"),
            Refusal::StaleTime => (StatusCode::BAD_REQUEST, "stale_time"),
            Refusal::Replayed => (StatusCode::CONFLICT, "replayed"),
        };
        let body = serde_json::json!({ "reason": reason, "time_ms": time_ms() });
        let mut res = (status, Json(body)).into_response();
        res.headers_mut().insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("no-store"),
        );
        res
    }
}

/// A request that proved its phone's key: what its answer is sealed with.
pub struct Verified {
    pub phone: String,
    key: [u8; 32],
    method: String,
    path: String,
    nonce: String,
}

impl Verified {
    /// The sealed answer for a route's `body`.
    pub fn seal_answer(&self, body: &[u8]) -> Vec<u8> {
        let a = aad(&["resp", &self.method, &self.path, &self.nonce]);
        serde_json::to_vec(&seal(&self.key, &a, body)).expect("an envelope serializes")
    }

    /// An event's data, sealed for its name.
    pub fn seal_event(&self, name: &str, data: &[u8]) -> String {
        let env = seal(&self.key, &aad(&["event", name]), data);
        serde_json::to_string(&env).expect("an envelope serializes")
    }
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

/// The checks that need no key, in order: a known phone, a time within the window, and a
/// well-formed nonce. Returns the phone's id and key.
fn check_headers(
    phones: &Phones,
    id: Option<&str>,
    time: Option<&str>,
    nonce: Option<&str>,
) -> Result<(String, [u8; 32]), Refusal> {
    let phone = id
        .and_then(|id| phones.get(id))
        .ok_or(Refusal::UnknownPhone)?;
    let time = time
        .filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|t| t.parse::<u64>().ok())
        .ok_or(Refusal::StaleTime)?;
    if time.abs_diff(time_ms()) > WINDOW_MS {
        return Err(Refusal::StaleTime);
    }
    let nonce_ok = nonce
        .and_then(|n| URL_SAFE_NO_PAD.decode(n).ok())
        .is_some_and(|n| n.len() == NONCE_LEN);
    if !nonce_ok {
        return Err(Refusal::BadSeal);
    }
    Ok((phone.id, phone.key))
}

/// Records a proven request's nonce; refused when this phone already used it in the window.
fn first_use(replay: &Replay, phone: &str, nonce: &str) -> Result<(), Refusal> {
    if !replay.first_use(&format!("{phone}\n{nonce}")) {
        return Err(Refusal::Replayed);
    }
    Ok(())
}

/// The checks every request and stream share, in order: [`check_headers`], the key (`proves`),
/// and a nonce not seen before. The nonce is remembered only once the key checks, so nobody
/// without it can fill the set.
fn check(
    phones: &Phones,
    replay: &Replay,
    id: Option<&str>,
    time: Option<&str>,
    nonce: Option<&str>,
    proves: impl FnOnce(&[u8; 32]) -> bool,
) -> Result<[u8; 32], Refusal> {
    let (phone, key) = check_headers(phones, id, time, nonce)?;
    if !proves(&key) {
        return Err(Refusal::BadSeal);
    }
    first_use(replay, &phone, nonce.unwrap_or_default())?;
    Ok(key)
}

/// A piece upload (`PUT /api/uploads/{id}/{n}`) whose headers check out. Its body, not an
/// `X-Seal`, proves the key: the route opens it with [`PieceAuth::open`] once it knows whether
/// the piece is the last.
#[derive(Clone)]
pub struct PieceAuth {
    pub phone: String,
    key: [u8; 32],
    time: String,
    nonce: String,
}

/// Why a piece's body didn't open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PieceRefusal {
    /// The seal doesn't check for this upload, piece number and last-piece flag.
    BadPiece,
    Replayed,
}

/// Checks a piece's `X-Phone`, `X-Time` and `X-Nonce`; the body is checked later.
pub fn verify_piece_headers(phones: &Phones, headers: &HeaderMap) -> Result<PieceAuth, Refusal> {
    let id = header(headers, "x-phone");
    let time = header(headers, "x-time");
    let nonce = header(headers, "x-nonce");
    let (phone, key) = check_headers(phones, id, time, nonce)?;
    Ok(PieceAuth {
        phone,
        key,
        time: time.unwrap_or_default().to_string(),
        nonce: nonce.unwrap_or_default().to_string(),
    })
}

impl PieceAuth {
    /// Opens piece `n` of `upload_id`; `last` is what the computer expects from the upload's
    /// size. Its nonce is remembered only once it opens.
    pub fn open(
        &self,
        replay: &Replay,
        upload_id: &str,
        n: u64,
        last: bool,
        body: &[u8],
    ) -> Result<Vec<u8>, PieceRefusal> {
        let a = aad(&[
            "piece",
            upload_id,
            &n.to_string(),
            if last { "1" } else { "0" },
            &self.time,
            &self.nonce,
        ]);
        let plain = open_raw(&self.key, &a, body).ok_or(PieceRefusal::BadPiece)?;
        first_use(replay, &self.phone, &self.nonce).map_err(|_| PieceRefusal::Replayed)?;
        Ok(plain)
    }
}

/// Checks a request's `X-Phone`, `X-Time`, `X-Nonce` and seal. `body` is the sealed body, or
/// None when the request carries `X-Seal` instead. Returns the request and its opened body
/// (empty for `X-Seal`).
pub fn verify_request(
    phones: &Phones,
    replay: &Replay,
    method: &str,
    path: &str,
    headers: &HeaderMap,
    body: Option<&[u8]>,
) -> Result<(Verified, Vec<u8>), Refusal> {
    let id = header(headers, "x-phone");
    let time = header(headers, "x-time");
    let nonce = header(headers, "x-nonce");
    let mut plain = None;
    let key = check(phones, replay, id, time, nonce, |key| {
        let a = aad(&[
            "req",
            method,
            path,
            time.unwrap_or_default(),
            nonce.unwrap_or_default(),
        ]);
        plain = match body {
            Some(sealed) => open_raw(key, &a, sealed),
            None => header(headers, "x-seal")
                .and_then(|s| URL_SAFE_NO_PAD.decode(s).ok())
                .and_then(|sealed| open_raw(key, &a, &sealed))
                .filter(Vec::is_empty),
        };
        plain.is_some()
    })?;
    let verified = Verified {
        phone: id.unwrap_or_default().to_string(),
        key,
        method: method.to_string(),
        path: path.to_string(),
        nonce: nonce.unwrap_or_default().to_string(),
    };
    Ok((verified, plain.unwrap_or_default()))
}

/// Checks an event-stream URL's `phone`, `time`, `nonce` and `mac`.
pub fn verify_events(
    phones: &Phones,
    replay: &Replay,
    id: Option<&str>,
    time: Option<&str>,
    nonce: Option<&str>,
    tag: Option<&str>,
) -> Result<Verified, Refusal> {
    let key = check(phones, replay, id, time, nonce, |key| {
        let want = mac(
            key,
            &aad(&[
                "events",
                id.unwrap_or_default(),
                time.unwrap_or_default(),
                nonce.unwrap_or_default(),
            ]),
        );
        tag.and_then(|t| URL_SAFE_NO_PAD.decode(t).ok())
            .is_some_and(|got| bool::from(got.ct_eq(&want)))
    })?;
    Ok(Verified {
        phone: id.unwrap_or_default().to_string(),
        key,
        method: "GET".into(),
        path: "/api/events".into(),
        nonce: nonce.unwrap_or_default().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nonce_is_refused_the_second_time() {
        let r = Replay::default();
        assert!(r.first_use("a"));
        assert!(!r.first_use("a"));
        assert!(r.first_use("b"));
    }

    #[test]
    fn a_nonce_is_forgotten_after_the_window() {
        let r = Replay::with_limits(10, Duration::from_secs(240));
        let t0 = Instant::now();
        assert!(r.first_use_at("a", t0));
        assert!(!r.first_use_at("a", t0 + Duration::from_secs(239)));
        assert!(r.first_use_at("a", t0 + Duration::from_secs(240)));
    }

    #[test]
    fn a_nonce_is_still_refused_just_after_twice_the_window() {
        // Time is checked on the wall clock and nonces expire on `Instant`: a minute's margin
        // keeps a nonce remembered after a clock step back makes its request fresh again.
        let r = Replay::default();
        let t0 = Instant::now();
        let twice = Duration::from_millis(2 * WINDOW_MS);
        assert!(r.first_use_at("a", t0));
        assert!(!r.first_use_at("a", t0 + twice + Duration::from_millis(1)));
        assert!(!r.first_use_at("a", t0 + twice + Duration::from_secs(59)));
        assert!(r.first_use_at("a", t0 + twice + Duration::from_secs(60)));
    }

    #[test]
    fn a_full_set_drops_expired_nonces_first_then_the_oldest() {
        let r = Replay::with_limits(3, Duration::from_secs(10));
        let t0 = Instant::now();
        assert!(r.first_use_at("old", t0));
        assert!(r.first_use_at("a", t0 + Duration::from_secs(5)));
        assert!(r.first_use_at("b", t0 + Duration::from_secs(6)));
        // "old" has expired: it goes, and "a" and "b" stay.
        assert!(r.first_use_at("c", t0 + Duration::from_secs(10)));
        assert!(!r.first_use_at("a", t0 + Duration::from_secs(10)));
        assert!(!r.first_use_at("b", t0 + Duration::from_secs(10)));
        // Full with nothing expired: the oldest ("a") goes.
        assert!(r.first_use_at("d", t0 + Duration::from_secs(11)));
        assert!(r.first_use_at("a", t0 + Duration::from_secs(11)));
        assert_eq!(r.seen.lock().unwrap().order.len(), 3);
    }
}
