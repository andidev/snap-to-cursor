//! Uploads in pieces: a photo, video or file comes from the phone in sealed 4 MiB pieces, each
//! written at its offset in `<captures>/<upload_id>.part`, so a dropped connection resends only
//! the piece in flight. The wire format is in [`crate::phone_auth`].

use std::collections::{BTreeSet, HashMap};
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
            sweeping: AtomicBool::new(false),
        }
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
    match state.uploads.status(&id, &phone) {
        Some((received, size)) => {
            Json(serde_json::json!({ "received": received, "size": size })).into_response()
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
    let request_id = meta.request_id.clone();
    let record = match state.store.adopt_file(meta, &part) {
        Ok(record) => record,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Could not save file: {e}"),
            )
                .into_response()
        }
    };
    match request_id {
        Some(request) => answer_request(&state, &request, record),
        None => deliver_free(&state, record).await,
    }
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
            Duration::from_millis(100),
            SWEEP_EVERY,
        );
        let old = uploads.create("p", meta(), 3).unwrap();
        let fresh = uploads.create("p", meta(), 3).unwrap();
        assert_eq!(old.len(), ID_LEN);
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert!(uploads.write(&fresh, "p", 0, b"abc").await.unwrap());
        tokio::time::sleep(Duration::from_millis(60)).await;
        uploads.sweep();
        assert!(uploads.status(&old, "p").is_none());
        assert!(!uploads.part(&old).exists());
        assert_eq!(uploads.status(&fresh, "p"), Some((vec![0], 3)));
        assert!(uploads.part(&fresh).exists());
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
