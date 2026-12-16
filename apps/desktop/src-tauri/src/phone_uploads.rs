//! Uploads in pieces: a photo, video or file comes from the phone in sealed 4 MiB pieces, each
//! written at its offset in `<captures>/<upload_id>.part`, so a dropped connection resends only
//! the piece in flight. The wire format is in [`crate::phone_auth`].

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::io::SeekFrom;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use bytes::Bytes;
use rand::Rng;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

use crate::phone_auth::{PieceAuth, PieceRefusal, Refusal};
use crate::phone_server::{
    answer_request, deliver_free, kind_of, queue_error, too_large, PhoneId, PhoneState,
};
use crate::store::{Origin, SaveMeta};

/// Plaintext bytes per piece; the last piece is shorter.
pub const PIECE_BYTES: u64 = 4_194_304;
/// A piece's body: the piece, its seal's 40 bytes, and a little slack.
pub const PIECE_BODY_LIMIT: usize = PIECE_BYTES as usize + 40 + 1024;
/// An upload untouched this long is removed with what it received.
pub const UPLOAD_IDLE: Duration = Duration::from_secs(600);
/// How often idle uploads are looked for.
pub const SWEEP_EVERY: Duration = Duration::from_secs(60);

/// How long a finished upload's answer is kept, for a phone whose answer to finish was lost.
pub const FINISHED_KEEP: Duration = Duration::from_secs(30 * 60);
/// The most finished answers kept; the oldest go first.
pub const FINISHED_CAP: usize = 256;
/// The most of a finish answer kept (a delivery result is a few hundred bytes).
const FINISH_ANSWER_LIMIT: usize = 64 * 1024;

/// An upload id: 16 random bytes, base64url.
const ID_LEN: usize = 22;

/// How many pieces a file of `size` bytes goes in.
pub fn piece_count(size: u64) -> u64 {
    size.div_ceil(PIECE_BYTES)
}

/// The plaintext length of piece `n` (which must exist) of a file of `size` bytes.
fn piece_len(size: u64, n: u64) -> u64 {
    (size - n * PIECE_BYTES).min(PIECE_BYTES)
}

struct Upload {
    /// The phone that opened it; to any other it doesn't exist.
    phone: String,
    /// How the file is saved once complete.
    meta: SaveMeta,
    size: u64,
    received: BTreeSet<u64>,
    touched: Instant,
}

/// Where a finished upload stands, for the phone that sent it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FinishState {
    /// Taken out of the open uploads; saving and delivering it hasn't ended yet.
    Finishing,
    /// What finishing answered: its HTTP status and body.
    Answered(u16, serde_json::Value),
}

/// A finished upload, kept for the phone that sent it.
struct Finished {
    phone: String,
    state: FinishState,
    at: Instant,
}

/// Finished uploads by id, and the ids in the order they were last changed (also the order
/// they expire).
#[derive(Default)]
struct FinishedList {
    by_id: HashMap<String, Finished>,
    order: VecDeque<String>,
}

impl FinishedList {
    /// Puts `id` last, as `state`, within [`FINISHED_CAP`] (expired ones go first, then the
    /// oldest).
    fn set(&mut self, keep: Duration, id: &str, phone: &str, state: FinishState) {
        self.forget_expired(keep);
        if self.by_id.remove(id).is_some() {
            self.order.retain(|o| o != id);
        }
        while self.order.len() >= FINISHED_CAP {
            if let Some(oldest) = self.order.pop_front() {
                self.by_id.remove(&oldest);
            }
        }
        self.order.push_back(id.to_string());
        self.by_id.insert(
            id.to_string(),
            Finished {
                phone: phone.to_string(),
                state,
                at: Instant::now(),
            },
        );
    }

    fn forget_expired(&mut self, keep: Duration) {
        while let Some(id) = self.order.front() {
            if self.by_id.get(id).is_some_and(|f| f.at.elapsed() < keep) {
                break;
            }
            let id = self.order.pop_front().expect("just seen");
            self.by_id.remove(&id);
        }
    }
}

/// Why an upload can't finish.
#[derive(Debug, PartialEq, Eq)]
pub enum Unfinished {
    Gone,
    /// These pieces haven't arrived.
    Missing(Vec<u64>),
}

/// The uploads under way, by id.
pub struct Uploads {
    dir: PathBuf,
    idle: Duration,
    sweep_every: Duration,
    open: Mutex<HashMap<String, Upload>>,
    finished: Mutex<FinishedList>,
    finished_keep: Duration,
    sweeping: AtomicBool,
}

impl Uploads {
    /// Uploads whose `.part` files go in `dir` (the captures folder).
    pub fn new(dir: PathBuf) -> Uploads {
        Uploads::with_timing(dir, UPLOAD_IDLE, SWEEP_EVERY)
    }

    /// `UPLOAD_IDLE` and `SWEEP_EVERY` in the app; tests shorten them.
    pub fn with_timing(dir: PathBuf, idle: Duration, sweep_every: Duration) -> Uploads {
        Uploads {
            dir,
            idle,
            sweep_every,
            open: Mutex::default(),
            finished: Mutex::default(),
            finished_keep: FINISHED_KEEP,
            sweeping: AtomicBool::new(false),
        }
    }

    /// `FINISHED_KEEP` in the app; tests shorten it.
    pub fn keep_finished_for(mut self, keep: Duration) -> Uploads {
        self.finished_keep = keep;
        self
    }

    /// Keeps what finishing `phone`'s upload `id` answered, for [`FINISHED_KEEP`].
    fn remember_finished(&self, id: &str, phone: &str, status: u16, answer: serde_json::Value) {
        self.finished.lock().unwrap().set(
            self.finished_keep,
            id,
            phone,
            FinishState::Answered(status, answer),
        );
    }

    /// Where `phone`'s finished upload `id` stands, while it is kept.
    fn finished_answer(&self, id: &str, phone: &str) -> Option<FinishState> {
        let mut list = self.finished.lock().unwrap();
        list.forget_expired(self.finished_keep);
        list.by_id
            .get(id)
            .filter(|f| f.phone == phone)
            .map(|f| f.state.clone())
    }

    fn part(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.part"))
    }

    /// Opens an upload of `size` bytes for `phone`, with an empty `.part` file; returns its id.
    fn create(&self, phone: &str, meta: SaveMeta, size: u64) -> std::io::Result<String> {
        std::fs::create_dir_all(&self.dir)?;
        let mut bytes = [0u8; 16];
        rand::rng().fill_bytes(&mut bytes);
        let id = URL_SAFE_NO_PAD.encode(bytes);
        // In the list before its file exists, so a sweep never takes the file for a leftover.
        self.open.lock().unwrap().insert(
            id.clone(),
            Upload {
                phone: phone.to_string(),
                meta,
                size,
                received: BTreeSet::new(),
                touched: Instant::now(),
            },
        );
        if let Err(e) = std::fs::File::create(self.part(&id)) {
            self.open.lock().unwrap().remove(&id);
            return Err(e);
        }
        Ok(id)
    }

    /// `f` on `phone`'s upload `id`, which counts as touched; None when there is none.
    fn with<T>(&self, id: &str, phone: &str, f: impl FnOnce(&mut Upload) -> T) -> Option<T> {
        let mut open = self.open.lock().unwrap();
        let upload = open.get_mut(id).filter(|u| u.phone == phone)?;
        upload.touched = Instant::now();
        Some(f(upload))
    }

    /// The pieces received, ascending, and the file's size.
    fn status(&self, id: &str, phone: &str) -> Option<(Vec<u64>, u64)> {
        self.with(id, phone, |u| {
            (u.received.iter().copied().collect(), u.size)
        })
    }

    /// Writes piece `n` at its offset. False when the upload is gone (or goes meanwhile).
    async fn write(&self, id: &str, phone: &str, n: u64, piece: &[u8]) -> std::io::Result<bool> {
        if self.with(id, phone, |_| ()).is_none() {
            return Ok(false);
        }
        // Never created here: a piece arriving after a cancel must not bring the file back.
        let mut file = match tokio::fs::OpenOptions::new()
            .write(true)
            .open(self.part(id))
            .await
        {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
        };
        file.seek(SeekFrom::Start(n * PIECE_BYTES)).await?;
        file.write_all(piece).await?;
        file.flush().await?;
        Ok(self
            .with(id, phone, |u| {
                u.received.insert(n);
            })
            .is_some())
    }

    /// Takes a complete upload out of the list, with how to save it and its `.part` file.
    fn finish(&self, id: &str, phone: &str) -> Result<(SaveMeta, PathBuf), Unfinished> {
        let mut open = self.open.lock().unwrap();
        let upload = open
            .get_mut(id)
            .filter(|u| u.phone == phone)
            .ok_or(Unfinished::Gone)?;
        upload.touched = Instant::now();
        let missing: Vec<u64> = (0..piece_count(upload.size))
            .filter(|n| !upload.received.contains(n))
            .collect();
        if !missing.is_empty() {
            return Err(Unfinished::Missing(missing));
        }
        let upload = open.remove(id).expect("just found");
        // Under the same lock, so the status route never finds it neither open nor finishing.
        self.finished
            .lock()
            .unwrap()
            .set(self.finished_keep, id, phone, FinishState::Finishing);
        Ok((upload.meta, self.part(id)))
    }

    /// Cancels `phone`'s upload `id` and removes its `.part` file. False when there is none.
    fn cancel(&self, id: &str, phone: &str) -> bool {
        let mut open = self.open.lock().unwrap();
        if !open.get(id).is_some_and(|u| u.phone == phone) {
            return false;
        }
        open.remove(id);
        drop(open);
        let _ = std::fs::remove_file(self.part(id));
        true
    }

    /// A phone is uploading: an upload touched within the idle time, or one being saved and
    /// delivered.
    pub fn busy(&self) -> bool {
        let uploading = self
            .open
            .lock()
            .unwrap()
            .values()
            .any(|u| u.touched.elapsed() < self.idle);
        uploading || {
            let mut list = self.finished.lock().unwrap();
            list.forget_expired(self.finished_keep);
            list.by_id
                .values()
                .any(|f| f.state == FinishState::Finishing)
        }
    }

    /// Removes the uploads untouched for the idle time, with their `.part` files.
    pub fn sweep(&self) {
        let idle: Vec<String> = {
            let mut open = self.open.lock().unwrap();
            let idle: Vec<String> = open
                .iter()
                .filter(|(_, u)| u.touched.elapsed() >= self.idle)
                .map(|(id, _)| id.clone())
                .collect();
            for id in &idle {
                open.remove(id);
            }
            idle
        };
        for id in idle {
            let _ = std::fs::remove_file(self.part(&id));
        }
    }

    /// Removes `.part` files named like an upload that isn't under way: left by a quit or a
    /// crash mid-upload. Other `.part` files (a capture being saved) aren't touched.
    fn remove_leftovers(&self) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let open = self.open.lock().unwrap();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".part")) else {
                continue;
            };
            let upload_like = id.len() == ID_LEN
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
            if upload_like && !open.contains_key(id) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    /// Once per `Uploads`, in the running Tokio runtime: removes leftover `.part` files, then
    /// sweeps every `sweep_every` until the `Uploads` is dropped.
    pub fn start_sweeper(self: &Arc<Self>) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        if self.sweeping.swap(true, Ordering::SeqCst) {
            return;
        }
        let uploads = Arc::downgrade(self);
        let every = self.sweep_every;
        runtime.spawn(async move {
            let mut ticks = tokio::time::interval(every);
            ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            ticks.tick().await;
            match uploads.upgrade() {
                Some(u) => u.remove_leftovers(),
                None => return,
            }
            loop {
                ticks.tick().await;
                match uploads.upgrade() {
                    Some(u) => u.sweep(),
                    None => return,
                }
            }
        });
    }
}

/// What `POST /api/uploads` carries.
#[derive(serde::Deserialize)]
struct CreateBody {
    #[serde(default)]
    name: String,
    #[serde(rename = "type", default)]
    mime: String,
    size: u64,
    #[serde(default)]
    request_id: Option<String>,
}

fn gone() -> Response {
    (StatusCode::NOT_FOUND, "This upload is gone").into_response()
}

fn bad_request(msg: &str) -> Response {
    (StatusCode::BAD_REQUEST, msg.to_string()).into_response()
}

/// The upload's MIME type: as the phone said, or guessed from the name when it said nothing
/// useful.
fn upload_mime(mime: String, name: &str) -> String {
    if mime.is_empty() || mime == "application/octet-stream" {
        if let Some(guess) = mime_guess::from_path(name).first() {
            return guess.essence_str().to_string();
        }
    }
    mime
}

/// `POST /api/uploads`: opens an upload, refusing it at once when it is over the cap or answers
/// a request that is gone or already answered.
pub(crate) async fn create(
    State(state): State<PhoneState>,
    Extension(PhoneId(phone)): Extension<PhoneId>,
    body: Bytes,
) -> Response {
    let Ok(body) = serde_json::from_slice::<CreateBody>(&body) else {
        return bad_request("Expected {name, type, size}");
    };
    if body.size == 0 {
        return bad_request("The file is empty");
    }
    if body.size > state.max_upload_bytes {
        return too_large().into_response();
    }
    let mime = upload_mime(body.mime, &body.name);
    let meta = match &body.request_id {
        Some(id) => {
            let request = match state.queue.lookup(id) {
                Ok(r) => r,
                Err(e) => return queue_error(e),
            };
            // Any kind answers a request: the owner may judge a video, or a file made earlier,
            // the better answer. The agent is told what arrived.
            SaveMeta {
                request_id: Some(request.id.clone()),
                kind: kind_of(&mime),
                mime,
                original_name: body.name,
                prompt: Some(request.prompt.clone()),
                origin: Origin::Agent,
            }
        }
        None => SaveMeta {
            request_id: None,
            kind: kind_of(&mime),
            mime,
            original_name: body.name,
            prompt: None,
            origin: Origin::Owner,
        },
    };
    match state.uploads.create(&phone, meta, body.size) {
        Ok(id) => {
            Json(serde_json::json!({ "upload_id": id, "piece_bytes": PIECE_BYTES })).into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Could not save file: {e}"),
        )
            .into_response(),
    }
}

/// `PUT /api/uploads/{id}/{n}`: one piece, opened with the key of the phone its headers name
/// ([`PieceAuth`]); written at its offset. Answers are never sealed.
pub(crate) async fn put_piece(
    State(state): State<PhoneState>,
    Path((id, n)): Path<(String, String)>,
    Extension(auth): Extension<PieceAuth>,
    body: Body,
) -> Response {
    let Some((_, size)) = state.uploads.status(&id, &auth.phone) else {
        return gone();
    };
    let count = piece_count(size);
    let Some(n) = n.parse::<u64>().ok().filter(|n| *n < count) else {
        return bad_request("No such piece");
    };
    // Debug builds only: an injected slow network (e2e cancel check).
    #[cfg(debug_assertions)]
    crate::debug_hooks::capture_gate().await;
    let Ok(sealed) = axum::body::to_bytes(body, PIECE_BODY_LIMIT).await else {
        return (StatusCode::PAYLOAD_TOO_LARGE, "Too large").into_response();
    };
    let piece = match auth.open(&state.replay, &id, n, n + 1 == count, &sealed) {
        Ok(p) => p,
        Err(PieceRefusal::BadPiece) => {
            let body = Json(serde_json::json!({ "reason": "bad_piece" }));
            return (StatusCode::BAD_REQUEST, body).into_response();
        }
        Err(PieceRefusal::Replayed) => return Refusal::Replayed.into_response(),
    };
    state.phones.touch(&auth.phone);
    if piece.len() as u64 != piece_len(size, n) {
        return bad_request("Wrong piece length");
    }
    match state.uploads.write(&id, &auth.phone, n, &piece).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => gone(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Could not save file: {e}"),
        )
            .into_response(),
    }
}

/// `GET /api/uploads/{id}`: the pieces received and the file's size.
pub(crate) async fn status(
    State(state): State<PhoneState>,
    Path(id): Path<String>,
    Extension(PhoneId(phone)): Extension<PhoneId>,
) -> Response {
    if let Some((received, size)) = state.uploads.status(&id, &phone) {
        return Json(serde_json::json!({ "received": received, "size": size })).into_response();
    }
    match state.uploads.finished_answer(&id, &phone) {
        Some(FinishState::Finishing) => {
            Json(serde_json::json!({ "finishing": true })).into_response()
        }
        Some(FinishState::Answered(status, answer)) => {
            Json(serde_json::json!({ "finished": true, "status": status, "answer": answer }))
                .into_response()
        }
        None => gone(),
    }
}

/// `POST /api/uploads/{id}/finish`: with every piece in, saves the file and delivers it (a
/// free capture) or answers the request with it, as sending it whole did.
pub(crate) async fn finish(
    State(state): State<PhoneState>,
    Path(id): Path<String>,
    Extension(PhoneId(phone)): Extension<PhoneId>,
) -> Response {
    let (meta, part) = match state.uploads.finish(&id, &phone) {
        Ok(done) => done,
        Err(Unfinished::Gone) => return gone(),
        Err(Unfinished::Missing(missing)) => {
            let body = Json(serde_json::json!({ "missing": missing }));
            return (StatusCode::CONFLICT, body).into_response();
        }
    };
    // Detached: a phone that gives up waiting (its timeout, a locked screen) drops this
    // handler, but must not stop the delivery halfway or lose its answer.
    let delivering = tokio::spawn(save_and_deliver(state, id, phone, meta, part));
    delivering
        .await
        .unwrap_or_else(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Delivery failed").into_response())
}

/// Saves a finished upload and delivers it (a free capture) or answers the request with it,
/// then keeps the answer, so a phone whose answer was lost learns it from the status route
/// instead of finishing (and delivering) again.
async fn save_and_deliver(
    state: PhoneState,
    id: String,
    phone: String,
    meta: SaveMeta,
    part: PathBuf,
) -> Response {
    let request_id = meta.request_id.clone();
    let answer = match state.store.adopt_file(meta, &part) {
        Ok(record) => match request_id {
            Some(request) => answer_request(&state, &request, record),
            None => deliver_free(&state, record, &phone).await,
        },
        // Not saved: the phone hears it, and may send the file again.
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Could not save file: {e}"),
        )
            .into_response(),
    };
    let (parts, body) = answer.into_parts();
    let bytes = axum::body::to_bytes(body, FINISH_ANSWER_LIMIT)
        .await
        .unwrap_or_default();
    let kept = serde_json::from_slice(&bytes).unwrap_or_else(|_| {
        serde_json::Value::String(String::from_utf8_lossy(&bytes).into_owned())
    });
    state
        .uploads
        .remember_finished(&id, &phone, parts.status.as_u16(), kept);
    Response::from_parts(parts, Body::from(bytes))
}

/// `DELETE /api/uploads/{id}`: cancels it and removes what it received.
pub(crate) async fn cancel(
    State(state): State<PhoneState>,
    Path(id): Path<String>,
    Extension(PhoneId(phone)): Extension<PhoneId>,
) -> Response {
    if state.uploads.cancel(&id, &phone) {
        StatusCode::NO_CONTENT.into_response()
    } else {
        gone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::CaptureKind;

    fn meta() -> SaveMeta {
        SaveMeta {
            request_id: None,
            kind: CaptureKind::Video,
            mime: "video/mp4".into(),
            original_name: "clip.mp4".into(),
            prompt: None,
            origin: Origin::Owner,
        }
    }

    #[test]
    fn pieces_cover_the_file() {
        assert_eq!(piece_count(1), 1);
        assert_eq!(piece_count(PIECE_BYTES), 1);
        assert_eq!(piece_count(PIECE_BYTES + 1), 2);
        assert_eq!(piece_len(PIECE_BYTES + 1, 0), PIECE_BYTES);
        assert_eq!(piece_len(PIECE_BYTES + 1, 1), 1);
        assert_eq!(piece_len(PIECE_BYTES, 0), PIECE_BYTES);
    }

    #[tokio::test]
    async fn a_sweep_keeps_touched_uploads_and_removes_idle_ones() {
        let dir = tempfile::tempdir().unwrap();
        let uploads = Uploads::with_timing(
            dir.path().to_path_buf(),
            // Idle after 1 s. A sleep is never shorter than asked, so `old` (1.2 s untouched)
            // is always idle; `fresh` (touched ~0.6 s before the sweep) keeps 0.4 s of room for
            // a slow CI machine, where 40 ms of room wasn't enough.
            Duration::from_millis(1000),
            SWEEP_EVERY,
        );
        let old = uploads.create("p", meta(), 3).unwrap();
        let fresh = uploads.create("p", meta(), 3).unwrap();
        assert_eq!(old.len(), ID_LEN);
        tokio::time::sleep(Duration::from_millis(600)).await;
        assert!(uploads.write(&fresh, "p", 0, b"abc").await.unwrap());
        tokio::time::sleep(Duration::from_millis(600)).await;
        uploads.sweep();
        assert!(uploads.status(&old, "p").is_none());
        assert!(!uploads.part(&old).exists());
        assert_eq!(uploads.status(&fresh, "p"), Some((vec![0], 3)));
        assert!(uploads.part(&fresh).exists());
    }

    #[tokio::test]
    async fn a_finished_upload_is_forgotten_after_thirty_minutes() {
        assert_eq!(FINISHED_KEEP, Duration::from_secs(1800));
        let dir = tempfile::tempdir().unwrap();
        let uploads =
            Uploads::new(dir.path().to_path_buf()).keep_finished_for(Duration::from_millis(100));
        let answer = serde_json::json!({ "ok": true });
        uploads.remember_finished("old", "p", 201, answer.clone());
        tokio::time::sleep(Duration::from_millis(60)).await;
        uploads.remember_finished("new", "p", 201, answer.clone());
        assert_eq!(
            uploads.finished_answer("old", "p"),
            Some(FinishState::Answered(201, answer.clone()))
        );
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert_eq!(uploads.finished_answer("old", "p"), None);
        assert_eq!(
            uploads.finished_answer("new", "p"),
            Some(FinishState::Answered(201, answer))
        );
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert_eq!(uploads.finished_answer("new", "p"), None);
        assert!(uploads.finished.lock().unwrap().by_id.is_empty());
    }

    #[test]
    fn finished_answers_are_bounded_oldest_first() {
        let dir = tempfile::tempdir().unwrap();
        let uploads = Uploads::new(dir.path().to_path_buf());
        for i in 0..=FINISHED_CAP {
            uploads.remember_finished(&format!("u{i}"), "p", 200, serde_json::json!(i));
        }
        assert_eq!(uploads.finished_answer("u0", "p"), None);
        assert_eq!(
            uploads.finished_answer("u1", "p"),
            Some(FinishState::Answered(200, serde_json::json!(1)))
        );
        assert_eq!(uploads.finished.lock().unwrap().by_id.len(), FINISHED_CAP);
    }

    #[test]
    fn a_finishing_upload_counts_toward_the_bound_and_becomes_its_answer() {
        let dir = tempfile::tempdir().unwrap();
        let uploads = Uploads::new(dir.path().to_path_buf());
        let id = uploads.create("p", meta(), 3).unwrap();
        uploads.with(&id, "p", |u| {
            u.received.insert(0);
        });
        assert!(uploads.finish(&id, "p").is_ok());
        assert_eq!(uploads.status(&id, "p"), None);
        assert_eq!(
            uploads.finished_answer(&id, "p"),
            Some(FinishState::Finishing)
        );
        assert_eq!(uploads.finished_answer(&id, "q"), None);
        assert_eq!(uploads.finished.lock().unwrap().order.len(), 1);
        uploads.remember_finished(&id, "p", 200, serde_json::json!({ "id": "x" }));
        assert_eq!(
            uploads.finished_answer(&id, "p"),
            Some(FinishState::Answered(200, serde_json::json!({ "id": "x" })))
        );
        // Still one entry: the answer replaced the marker.
        assert_eq!(uploads.finished.lock().unwrap().order.len(), 1);
        for i in 0..FINISHED_CAP {
            uploads.remember_finished(&format!("u{i}"), "p", 200, serde_json::json!(i));
        }
        assert_eq!(uploads.finished_answer(&id, "p"), None);
    }

    #[test]
    fn busy_while_an_upload_is_open_or_finishing() {
        let dir = tempfile::tempdir().unwrap();
        let uploads = Uploads::new(dir.path().to_path_buf());
        assert!(!uploads.busy());
        let id = uploads.create("p", meta(), 3).unwrap();
        assert!(uploads.busy());
        uploads.with(&id, "p", |u| {
            u.received.insert(0);
        });
        assert!(uploads.finish(&id, "p").is_ok());
        assert!(uploads.busy(), "finishing");
        uploads.remember_finished(&id, "p", 200, serde_json::json!({ "id": "x" }));
        assert!(!uploads.busy(), "answered");
    }

    #[test]
    fn an_upload_idle_past_the_limit_is_not_busy() {
        let dir = tempfile::tempdir().unwrap();
        let uploads = Uploads::new(dir.path().to_path_buf());
        let id = uploads.create("p", meta(), 3).unwrap();
        let long_ago = Instant::now()
            .checked_sub(UPLOAD_IDLE + Duration::from_secs(1))
            .expect("the clock reaches back past the idle limit");
        uploads.open.lock().unwrap().get_mut(&id).unwrap().touched = long_ago;
        assert!(!uploads.busy());
    }

    #[test]
    fn leftovers_spare_open_uploads_and_other_part_files() {
        let dir = tempfile::tempdir().unwrap();
        let uploads = Uploads::new(dir.path().to_path_buf());
        let open = uploads.create("p", meta(), 3).unwrap();
        for name in [
            "AAAAAAAAAAAAAAAAAAAAAA.part",
            "2026-12-12_10-00-00_photo_abc123.jpg.part",
            "x.jpg",
        ] {
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        uploads.remove_leftovers();
        let mut left: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        let mut want = vec![
            format!("{open}.part"),
            "2026-12-12_10-00-00_photo_abc123.jpg.part".to_string(),
            "x.jpg".to_string(),
        ];
        want.sort();
        assert_eq!(left, want);
    }
}
