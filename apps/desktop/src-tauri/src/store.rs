//! Capture store: streams uploads to disk atomically. The folder is the app's own working
//! store (agents get these paths); `cleanup` deletes old files from it.

use std::path::{Path, PathBuf};

use bytes::Bytes;
use chrono::{DateTime, Local, Utc};
use futures_util::{Stream, StreamExt};
use rand::RngExt;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;

use file_names::extension;
pub use file_names::{owner_extension, sanitize_file_name};

use crate::recording::model::{Audio, Export, Format, Media, Source, Trim};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptureKind {
    Photo,
    Video,
    File,
    /// Taken on the computer by the owner; never sent from the phone.
    Screenshot,
    /// A screen recording the owner made on the computer.
    Recording,
}

impl CaptureKind {
    fn as_str(self) -> &'static str {
        match self {
            CaptureKind::Photo => "photo",
            CaptureKind::Video => "video",
            CaptureKind::File => "file",
            CaptureKind::Screenshot => "screenshot",
            CaptureKind::Recording => "recording",
        }
    }
}

/// Who started a capture: an agent's request, or the owner on their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// Records from before `origin` existed all answered an agent's request.
    #[default]
    Agent,
    Owner,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaptureRecord {
    pub request_id: Option<String>,
    pub kind: CaptureKind,
    pub path: PathBuf,
    pub mime: String,
    pub bytes: u64,
    pub captured_at: DateTime<Utc>,
    pub prompt: Option<String>,
    #[serde(default)]
    pub origin: Origin,
    /// The sanitized file name; set for `File` captures only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// What a recording captured and its export state; set for `Recording` captures only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<Media>,
}

#[derive(Debug, Clone)]
pub struct SaveMeta {
    pub request_id: Option<String>,
    pub kind: CaptureKind,
    pub mime: String,
    pub original_name: String,
    pub prompt: Option<String>,
    pub origin: Origin,
}

#[derive(Debug)]
pub enum StoreError {
    TooLarge,
    Aborted,
    Io(std::io::Error),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::TooLarge => write!(f, "upload exceeds the size limit"),
            StoreError::Aborted => write!(f, "upload was interrupted"),
            StoreError::Io(e) => write!(f, "disk error: {e}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<std::io::Error> for StoreError {
    fn from(e: std::io::Error) -> Self {
        StoreError::Io(e)
    }
}

/// Removes a file on drop unless disarmed; covers the future being cancelled mid-upload.
struct FileGuard {
    path: PathBuf,
    armed: bool,
}

impl Drop for FileGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// The record kept in each `rec_<id>/` folder.
const RECORD_FILE: &str = "record.json";

pub struct Store {
    captures_dir: PathBuf,
}

/// Owner captures never use the client's filename. Agent photos and videos don't either: they
/// aren't quarantined, so a claimed name must not give them an extension like `.hta` or `.pkg`.
/// Agent files keep phase 1's rule (their extension, and quarantine).
fn saved_extension(meta: &SaveMeta) -> String {
    let media = matches!(meta.kind, CaptureKind::Photo | CaptureKind::Video);
    match meta.origin {
        Origin::Owner => owner_extension(&meta.mime).unwrap_or("bin").to_string(),
        Origin::Agent if media => owner_extension(&meta.mime)
            .map(str::to_string)
            .unwrap_or_else(|| extension(&meta.mime, "")),
        Origin::Agent => extension(&meta.mime, &meta.original_name),
    }
}

/// Mark a file as downloaded, so the OS checks it the first time it is opened: macOS's
/// quarantine flag, or Windows' Mark of the Web. The app writes owner-sent files itself, so they
/// would otherwise carry no such mark.
pub fn quarantine(path: &Path) -> std::io::Result<()> {
    crate::platform::quarantine(path)
}

fn random_suffix() -> String {
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let mut rng = rand::rng();
    (0..6)
        .map(|_| CHARS[rng.random_range(0..CHARS.len())] as char)
        .collect()
}

impl Store {
    pub fn new(captures_dir: PathBuf) -> Store {
        Store { captures_dir }
    }

    /// Where captures are saved.
    pub fn captures_dir(&self) -> &Path {
        &self.captures_dir
    }

    /// A fresh `rec_<id>/` folder for a recording, with its id.
    pub fn new_recording_dir(&self) -> std::io::Result<(String, PathBuf)> {
        let id = format!(
            "{}_{}",
            Local::now().format("%Y-%m-%d_%H-%M-%S"),
            random_suffix()
        );
        let dir = self.captures_dir.join(format!("rec_{id}"));
        std::fs::create_dir_all(&dir)?;
        Ok((id, dir))
    }

    /// Writes `dir/record.json` atomically.
    pub fn write_recording_record(&self, dir: &Path, rec: &CaptureRecord) -> std::io::Result<()> {
        let json = serde_json::to_vec_pretty(rec).map_err(std::io::Error::other)?;
        let part = dir.join("record.json.part");
        std::fs::write(&part, json)?;
        std::fs::rename(&part, dir.join(RECORD_FILE))
    }

    pub fn read_recording_record(dir: &Path) -> std::io::Result<CaptureRecord> {
        let bytes = std::fs::read(dir.join(RECORD_FILE))?;
        serde_json::from_slice(&bytes).map_err(std::io::Error::other)
    }

    /// At launch: every recording whose export never finished (`Pending`, or a folder with a
    /// take but no record) becomes `Failed { reason: "interrupted" }`, written back. Returns
    /// the recordings it marked. A video opened from a card and never exported (`scratch`) is
    /// removed instead.
    pub fn recover_recordings(&self) -> Vec<CaptureRecord> {
        let Ok(entries) = std::fs::read_dir(&self.captures_dir) else {
            return vec![];
        };
        let interrupted = Export::Failed {
            reason: "interrupted".into(),
        };
        let mut recovered = vec![];
        for entry in entries.flatten() {
            let dir = entry.path();
            let is_rec = entry.file_name().to_string_lossy().starts_with("rec_") && dir.is_dir();
            if !is_rec {
                continue;
            }
            let rec = match Store::read_recording_record(&dir) {
                Ok(rec) if rec.media.as_ref().is_some_and(|m| m.scratch) => {
                    // A video opened from a card and never exported: the folder only holds a
                    // link to (or a copy of) the file, which is elsewhere.
                    if let Err(e) = std::fs::remove_dir_all(&dir) {
                        eprintln!("removing {} failed: {e}", dir.display());
                    }
                    continue;
                }
                Ok(mut rec) => match rec.media.as_mut() {
                    Some(m) if m.export == Export::Pending => {
                        m.export = interrupted.clone();
                        rec
                    }
                    _ => continue,
                },
                Err(_) => match self.orphan_record(&dir, &interrupted) {
                    Some(rec) => rec,
                    None => continue,
                },
            };
            if self.write_recording_record(&dir, &rec).is_ok() {
                recovered.push(rec);
            }
        }
        recovered
    }

    /// A record for a folder with a take but no readable `record.json`: the app quit mid-take.
    fn orphan_record(&self, dir: &Path, export: &Export) -> Option<CaptureRecord> {
        let take = crate::recording::take_path(dir);
        let meta = std::fs::metadata(&take).ok()?;
        let mime = crate::recording::take_mime(&take);
        let captured_at = meta
            .modified()
            .map(DateTime::<Utc>::from)
            .unwrap_or_else(|_| Utc::now());
        Some(CaptureRecord {
            request_id: None,
            kind: CaptureKind::Recording,
            path: take,
            mime: mime.into(),
            bytes: meta.len(),
            captured_at,
            prompt: None,
            origin: Origin::Owner,
            name: None,
            media: Some(Media {
                source: Source::Display { id: 0 },
                duration_ms: 0,
                width: 0,
                height: 0,
                fps: 0,
                audio: Audio::None,
                mic_stopped_ms: None,
                mic_started_ms: None,
                computer_started_ms: None,
                format: Format::Mp4,
                trim: Trim {
                    start_ms: 0,
                    end_ms: 0,
                },
                export: export.clone(),
                clicks: vec![],
                motion: vec![],
                clicks_unseen: false,
                muted: Default::default(),
                opened_from: None,
                scratch: false,
                skipped_editor: false,
            }),
        })
    }

    /// The capture time, the sanitized name (File captures only) and the stored file name.
    fn plan(&self, meta: &SaveMeta) -> (DateTime<Utc>, Option<String>, String) {
        let now = Utc::now();
        let stamp = format!(
            "{}_{}_{}",
            now.with_timezone(&Local).format("%Y-%m-%d_%H-%M-%S"),
            meta.kind.as_str(),
            random_suffix(),
        );
        let file_name =
            (meta.kind == CaptureKind::File).then(|| sanitize_file_name(&meta.original_name));
        let name = match &file_name {
            Some(n) => format!("{stamp}_{n}"),
            None => format!("{stamp}.{}", saved_extension(meta)),
        };
        (now, file_name, name)
    }

    /// Saves bytes already in memory (a screenshot), with the same naming and record as
    /// `save_stream`.
    pub fn save_bytes(&self, meta: SaveMeta, bytes: &[u8]) -> Result<CaptureRecord, StoreError> {
        std::fs::create_dir_all(&self.captures_dir)?;
        let (now, file_name, name) = self.plan(&meta);
        let final_path = self.captures_dir.join(&name);
        let part_path = self.captures_dir.join(format!("{name}.part"));
        if let Err(e) = std::fs::write(&part_path, bytes) {
            let _ = std::fs::remove_file(&part_path);
            return Err(e.into());
        }
        if let Err(e) = std::fs::rename(&part_path, &final_path) {
            let _ = std::fs::remove_file(&part_path);
            return Err(e.into());
        }
        if meta.kind == CaptureKind::File {
            if let Err(e) = quarantine(&final_path) {
                eprintln!("could not quarantine {}: {e}", final_path.display());
            }
        }
        Ok(CaptureRecord {
            request_id: meta.request_id,
            kind: meta.kind,
            path: final_path,
            mime: meta.mime,
            bytes: bytes.len() as u64,
            captured_at: now,
            prompt: meta.prompt,
            origin: meta.origin,
            name: file_name,
            media: None,
        })
    }

    /// Takes a file already written in full (`part`, an upload's pieces) as a capture: the same
    /// naming, record and quarantine as `save_stream`, renamed into place rather than copied. On
    /// failure `part` is removed.
    pub fn adopt_file(&self, meta: SaveMeta, part: &Path) -> Result<CaptureRecord, StoreError> {
        let adopted = (|| {
            std::fs::create_dir_all(&self.captures_dir)?;
            let bytes = std::fs::metadata(part)?.len();
            let (now, file_name, name) = self.plan(&meta);
            let final_path = self.captures_dir.join(&name);
            std::fs::rename(part, &final_path)?;
            std::io::Result::Ok((now, file_name, final_path, bytes))
        })();
        let (now, file_name, final_path, bytes) = match adopted {
            Ok(a) => a,
            Err(e) => {
                let _ = std::fs::remove_file(part);
                return Err(e.into());
            }
        };
        if meta.kind == CaptureKind::File {
            if let Err(e) = quarantine(&final_path) {
                eprintln!("could not quarantine {}: {e}", final_path.display());
            }
        }
        Ok(CaptureRecord {
            request_id: meta.request_id,
            kind: meta.kind,
            path: final_path,
            mime: meta.mime,
            bytes,
            captured_at: now,
            prompt: meta.prompt,
            origin: meta.origin,
            name: file_name,
            media: None,
        })
    }

    pub async fn save_stream<S, E>(
        &self,
        meta: SaveMeta,
        body: S,
        max_bytes: u64,
    ) -> Result<CaptureRecord, StoreError>
    where
        S: Stream<Item = Result<Bytes, E>> + Unpin,
    {
        tokio::fs::create_dir_all(&self.captures_dir).await?;
        let (now, file_name, name) = self.plan(&meta);
        let final_path = self.captures_dir.join(&name);
        let part_path = self.captures_dir.join(format!("{name}.part"));

        let mut guard = FileGuard {
            path: part_path.clone(),
            armed: true,
        };
        let result = self.write_part(&part_path, body, max_bytes).await;
        let bytes = match result {
            Ok(n) => n,
            Err(e) => {
                let _ = tokio::fs::remove_file(&part_path).await;
                return Err(e);
            }
        };

        let record = CaptureRecord {
            request_id: meta.request_id,
            kind: meta.kind,
            path: final_path.clone(),
            mime: meta.mime,
            bytes,
            captured_at: now,
            prompt: meta.prompt,
            origin: meta.origin,
            name: file_name,
            media: None,
        };
        if let Err(e) = tokio::fs::rename(&part_path, &final_path).await {
            let _ = tokio::fs::remove_file(&part_path).await;
            guard.armed = false;
            return Err(StoreError::Io(e));
        }
        guard.armed = false;
        if meta.kind == CaptureKind::File {
            if let Err(e) = quarantine(&final_path) {
                eprintln!("could not quarantine {}: {e}", final_path.display());
            }
        }
        Ok(record)
    }

    async fn write_part<S, E>(
        &self,
        part: &PathBuf,
        mut body: S,
        max_bytes: u64,
    ) -> Result<u64, StoreError>
    where
        S: Stream<Item = Result<Bytes, E>> + Unpin,
    {
        let mut file = tokio::fs::File::create(part).await?;
        let mut total: u64 = 0;
        while let Some(chunk) = body.next().await {
            let chunk = chunk.map_err(|_| StoreError::Aborted)?;
            total += chunk.len() as u64;
            if total > max_bytes {
                return Err(StoreError::TooLarge);
            }
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        Ok(total)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::recording::model::{Click, Motion};
    use futures_util::stream;

    fn meta() -> SaveMeta {
        SaveMeta {
            request_id: None,
            kind: CaptureKind::Photo,
            mime: "image/jpeg".into(),
            original_name: "IMG_1.jpg".into(),
            prompt: None,
            origin: Origin::Agent,
        }
    }

    #[test]
    fn save_bytes_writes_a_png_record() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        let m = SaveMeta {
            kind: CaptureKind::Screenshot,
            origin: Origin::Owner,
            mime: "image/png".into(),
            original_name: "screenshot.png".into(),
            ..meta()
        };
        let png = b"\x89PNG fake";
        let rec = store.save_bytes(m, png).unwrap();
        assert_eq!(rec.kind, CaptureKind::Screenshot);
        assert_eq!(rec.mime, "image/png");
        assert_eq!(rec.origin, Origin::Owner);
        assert_eq!(rec.bytes, png.len() as u64);
        assert_eq!(rec.name, None);
        let saved = rec.path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            saved.contains("_screenshot_") && saved.ends_with(".png"),
            "{saved}"
        );
        assert_eq!(std::fs::read(&rec.path).unwrap(), png);
        let leftovers = std::fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(leftovers, 1);
    }

    #[test]
    fn sanitize_file_name_cases() {
        assert_eq!(sanitize_file_name("report.pdf"), "report.pdf");
        assert_eq!(sanitize_file_name("../../.zshrc"), "zshrc");
        assert_eq!(sanitize_file_name("a/b\\c.pdf"), "c.pdf");
        assert_eq!(sanitize_file_name("x:y\u{7}.txt"), "x-y.txt");
        assert_eq!(
            sanitize_file_name("invoice\u{202E}fdp.zip"),
            "invoicefdp.zip"
        );
        assert_eq!(sanitize_file_name("a\u{200B}b.txt"), "ab.txt");
        assert_eq!(sanitize_file_name(""), "file.bin");
        assert_eq!(sanitize_file_name("..."), "file.bin");
        // Found by the fuzzer (crates/file-names/fuzz).
        assert_eq!(sanitize_file_name(". .zshrc"), "zshrc");
        assert_eq!(sanitize_file_name(" . . .%"), "%");
        // Nothing a shell would act on if the path is pasted at a prompt.
        assert_eq!(sanitize_file_name("Invoice (final).pdf"), "Invoice -final-.pdf");
        assert_eq!(sanitize_file_name("a$(b);c|d&e`f`.pdf"), "a--b--c-d-e-f-.pdf");
        assert_eq!(sanitize_file_name("Résumé 🎉.pdf"), "Résumé 🎉.pdf");
        assert_eq!(sanitize_file_name("report.pdf. "), "report.pdf");
        assert_eq!(sanitize_file_name("NUL.txt"), "_NUL.txt");
    }

    #[test]
    fn sanitize_caps_length_keeps_extension() {
        let long = format!("{}.pdf", "é".repeat(300));
        let s = sanitize_file_name(&long);
        assert!(s.chars().count() <= 100, "{}", s.chars().count());
        assert!(s.ends_with(".pdf"));
    }

    #[test]
    fn sanitize_caps_bytes_for_cjk() {
        let s = sanitize_file_name(&format!("{}.pdf", "漢".repeat(300)));
        assert!(s.len() <= 150, "{}", s.len());
        assert!(s.ends_with(".pdf"));
    }

    #[tokio::test]
    async fn cjk_file_name_saves() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        let m = SaveMeta {
            kind: CaptureKind::File,
            origin: Origin::Owner,
            mime: "application/pdf".into(),
            original_name: format!("{}.pdf", "漢".repeat(300)),
            ..meta()
        };
        let rec = store
            .save_stream(m, ok_chunks(&[b"%PDF"]), 1024)
            .await
            .unwrap();
        assert!(rec.path.exists());
        assert!(rec.name.unwrap().ends_with(".pdf"));
    }

    #[tokio::test]
    async fn file_kind_keeps_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        let m = SaveMeta {
            kind: CaptureKind::File,
            origin: Origin::Owner,
            mime: "application/pdf".into(),
            original_name: "Q3 report.pdf".into(),
            ..meta()
        };
        let rec = store
            .save_stream(m, ok_chunks(&[b"%PDF"]), 1024)
            .await
            .unwrap();
        assert_eq!(rec.name.as_deref(), Some("Q3 report.pdf"));
        let saved = rec.path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(saved.contains("_file_"), "{saved}");
        assert!(saved.ends_with("_Q3 report.pdf"), "{saved}");
        assert!(!saved.ends_with(".pdf.pdf"), "{saved}");
    }

    /// The OS's downloaded-file mark on `path`, if any.
    pub(crate) fn quarantine_attr(path: &Path) -> Option<String> {
        crate::platform::quarantine_mark(path)
    }

    /// Whether `mark` is the one SnapToCursor writes on this OS.
    pub(crate) fn is_our_mark(mark: &str) -> bool {
        match crate::platform::Platform::current() {
            crate::platform::Platform::Windows => mark == crate::platform::zone_identifier_text(),
            crate::platform::Platform::Mac => {
                mark.starts_with("0081;") && mark.ends_with(";SnapToCursor;")
            }
            // Linux files carry no downloaded-file mark.
            crate::platform::Platform::Linux => false,
        }
    }

    #[tokio::test]
    async fn file_capture_is_quarantined() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        let m = SaveMeta {
            kind: CaptureKind::File,
            origin: Origin::Owner,
            mime: "application/zip".into(),
            original_name: "a.zip".into(),
            ..meta()
        };
        let rec = store
            .save_stream(m, ok_chunks(&[b"PK"]), 1024)
            .await
            .unwrap();
        let attr = quarantine_attr(&rec.path);
        if cfg!(target_os = "linux") {
            assert_eq!(attr, None, "Linux files carry no downloaded-file mark");
        } else {
            let attr = attr.expect("downloaded-file mark");
            assert!(is_our_mark(&attr), "{attr:?}");
        }
    }

    #[tokio::test]
    async fn photo_capture_is_not_quarantined() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        let rec = store
            .save_stream(meta(), ok_chunks(&[b"jpg"]), 1024)
            .await
            .unwrap();
        assert_eq!(quarantine_attr(&rec.path), None);
    }

    fn ok_chunks(
        chunks: &[&'static [u8]],
    ) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Unpin {
        stream::iter(
            chunks
                .iter()
                .map(|c| Ok(Bytes::from_static(c)))
                .collect::<Vec<_>>(),
        )
    }

    fn entries(dir: &std::path::Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .map(|d| {
                d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    #[tokio::test]
    async fn saves_stream_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("captures"));
        let rec = store
            .save_stream(meta(), ok_chunks(&[b"ab", b"cd", b"ef"]), 100)
            .await
            .unwrap();
        assert_eq!(std::fs::read(&rec.path).unwrap(), b"abcdef");
        assert_eq!(rec.bytes, 6);
        let name = rec.path.file_name().unwrap().to_string_lossy().into_owned();
        let re_ok = {
            let b = name.as_bytes();
            // 2026-01-02_03-04-05_photo_abc123.jpg
            let pat = "dddd-dd-dd_dd-dd-dd_photo_xxxxxx.jpg";
            b.len() == pat.len()
                && pat.bytes().zip(b).all(|(p, c)| match p {
                    b'd' => c.is_ascii_digit(),
                    b'x' => c.is_ascii_lowercase() || c.is_ascii_digit(),
                    _ => p == *c,
                })
        };
        assert!(re_ok, "unexpected name {name}");
        // Only the capture itself: no JSON sidecar, no leftover .part file.
        assert_eq!(entries(&dir.path().join("captures")), vec![name]);
    }

    #[test]
    fn adopt_file_renames_with_the_same_naming_and_quarantine() {
        let dir = tempfile::tempdir().unwrap();
        let caps = dir.path().join("captures");
        let store = Store::new(caps.clone());
        std::fs::create_dir_all(&caps).unwrap();
        let part = caps.join("upload.part");
        std::fs::write(&part, b"PK zip").unwrap();
        let m = SaveMeta {
            kind: CaptureKind::File,
            origin: Origin::Owner,
            mime: "application/zip".into(),
            original_name: "../a b.zip".into(),
            ..meta()
        };
        let rec = store.adopt_file(m, &part).unwrap();
        assert_eq!(rec.bytes, 6);
        assert_eq!(rec.name.as_deref(), Some("a b.zip"));
        assert_eq!(rec.origin, Origin::Owner);
        let name = rec.path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name.contains("_file_") && name.ends_with("_a b.zip"),
            "{name}"
        );
        assert_eq!(std::fs::read(&rec.path).unwrap(), b"PK zip");
        // Renamed, not copied: only the capture is left.
        assert_eq!(entries(&caps), vec![name]);
        if !cfg!(target_os = "linux") {
            let attr = quarantine_attr(&rec.path).expect("downloaded-file mark");
            assert!(is_our_mark(&attr), "{attr:?}");
        }
        // A photo is named by its type and not quarantined.
        let part = caps.join("photo.part");
        std::fs::write(&part, b"jpg").unwrap();
        let rec = store.adopt_file(meta(), &part).unwrap();
        assert!(rec.path.to_string_lossy().ends_with(".jpg"));
        assert_eq!(quarantine_attr(&rec.path), None);
        assert!(!part.exists());
    }

    #[test]
    fn adopt_file_without_the_part_fails() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("captures"));
        let r = store.adopt_file(meta(), &dir.path().join("missing.part"));
        assert!(matches!(r, Err(StoreError::Io(_))));
    }

    #[tokio::test]
    async fn too_large_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let caps = dir.path().join("captures");
        let store = Store::new(caps.clone());
        let r = store
            .save_stream(meta(), ok_chunks(&[b"123456", b"12345"]), 10)
            .await;
        assert!(matches!(r, Err(StoreError::TooLarge)));
        assert!(entries(&caps).is_empty());
    }

    #[tokio::test]
    async fn aborted_stream_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let caps = dir.path().join("captures");
        let store = Store::new(caps.clone());
        let s = stream::iter(vec![
            Ok(Bytes::from_static(b"abc")),
            Err(std::io::Error::other("connection reset")),
        ]);
        let r = store.save_stream(meta(), s, 100).await;
        assert!(matches!(r, Err(StoreError::Aborted)));
        assert!(entries(&caps).is_empty());
    }

    #[tokio::test]
    async fn cancelled_save_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let caps = dir.path().join("captures");
        let store = Store::new(caps.clone());
        let first = stream::iter(vec![Ok::<Bytes, std::io::Error>(Bytes::from_static(
            b"abc",
        ))]);
        let s = first.chain(stream::pending());
        let fut = store.save_stream(meta(), Box::pin(s), 100);
        // Let it write the first chunk and stall, then drop the future (client disconnect).
        let _ = tokio::time::timeout(std::time::Duration::from_millis(200), fut).await;
        assert!(
            entries(&caps).is_empty(),
            "left behind: {:?}",
            entries(&caps)
        );
    }

    #[test]
    fn record_without_origin_is_agent() {
        let json = r#"{"request_id":"r1","kind":"photo","path":"/x.jpg","mime":"image/jpeg",
            "bytes":1,"captured_at":"2026-12-01T10:00:00Z","prompt":null}"#;
        let rec: CaptureRecord = serde_json::from_str(json).unwrap();
        assert_eq!(rec.origin, Origin::Agent);
        let mut owner = rec.clone();
        owner.origin = Origin::Owner;
        assert!(serde_json::to_string(&owner)
            .unwrap()
            .contains(r#""origin":"owner""#));
    }

    fn recording(export: Export) -> CaptureRecord {
        CaptureRecord {
            request_id: None,
            kind: CaptureKind::Recording,
            path: PathBuf::from("video.mp4"),
            mime: "video/mp4".into(),
            bytes: 9,
            captured_at: Utc::now(),
            prompt: None,
            origin: Origin::Owner,
            name: None,
            media: Some(Media {
                source: Source::Window {
                    id: 7,
                    title: "Docs".into(),
                },
                duration_ms: 12_500,
                width: 1920,
                height: 1080,
                fps: 30,
                audio: Audio::Both,
                mic_stopped_ms: None,
                mic_started_ms: None,
                computer_started_ms: None,
                format: Format::Gif,
                trim: Trim {
                    start_ms: 500,
                    end_ms: 9_000,
                },
                export,
                clicks: vec![Click {
                    t_ms: 1_000,
                    x: 10,
                    y: 20,
                }],
                motion: vec![Motion {
                    start_ms: 0,
                    end_ms: 2_000,
                    rect: (1, 2, 3, 4),
                }],
                clicks_unseen: false,
                muted: Default::default(),
                opened_from: None,
                scratch: false,
                skipped_editor: false,
            }),
        }
    }

    #[test]
    fn recording_record_round_trips() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::new(d.path().to_path_buf());
        let (id, dir) = store.new_recording_dir().unwrap();
        assert_eq!(dir, d.path().join(format!("rec_{id}")));
        let rec = recording(Export::Failed {
            reason: "disk full".into(),
        });
        store.write_recording_record(&dir, &rec).unwrap();
        assert_eq!(Store::read_recording_record(&dir).unwrap(), rec);
        let json = std::fs::read_to_string(dir.join("record.json")).unwrap();
        assert!(json.contains(r#""kind": "recording""#));
        assert!(json.contains(r#""window""#));
        // A record from before recordings existed has no `media`.
        let old = r#"{"request_id":null,"kind":"photo","path":"/x.jpg","mime":"image/jpeg","bytes":1,"captured_at":"2026-01-01T00:00:00Z","prompt":null}"#;
        let rec: CaptureRecord = serde_json::from_str(old).unwrap();
        assert_eq!(rec.media, None);
        assert!(!serde_json::to_string(&rec).unwrap().contains("media"));
    }

    #[test]
    fn startup_recovers_interrupted_recordings() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::new(d.path().to_path_buf());
        let interrupted = Export::Failed {
            reason: "interrupted".into(),
        };
        let (_, pending) = store.new_recording_dir().unwrap();
        store
            .write_recording_record(&pending, &recording(Export::Pending))
            .unwrap();
        let (_, no_record) = store.new_recording_dir().unwrap();
        std::fs::write(no_record.join("take.mov"), b"mov").unwrap();
        let (_, ready) = store.new_recording_dir().unwrap();
        store
            .write_recording_record(&ready, &recording(Export::Ready))
            .unwrap();
        std::fs::create_dir(d.path().join("other")).unwrap();

        assert_eq!(store.recover_recordings().len(), 2);
        for dir in [&pending, &no_record] {
            let media = Store::read_recording_record(dir).unwrap().media.unwrap();
            assert_eq!(media.export, interrupted);
        }
        let media = Store::read_recording_record(&ready).unwrap().media.unwrap();
        assert_eq!(media.export, Export::Ready);
        // Recovering again changes nothing.
        assert!(store.recover_recordings().is_empty());
    }

    /// A video opened from a card and never exported only holds a link to (or a copy of) the
    /// file: recovery takes its folder away instead of showing a failed recording. Once
    /// exported, it is a recording like any other.
    #[test]
    fn startup_removes_unsaved_opened_videos() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::new(d.path().to_path_buf());
        let opened = |scratch: bool| {
            let mut rec = recording(Export::Pending);
            let m = rec.media.as_mut().unwrap();
            m.opened_from = Some(PathBuf::from("/phone/IMG_2.MOV"));
            m.scratch = scratch;
            rec
        };
        let (_, unsaved) = store.new_recording_dir().unwrap();
        std::fs::write(unsaved.join("take.mov"), b"mov").unwrap();
        store
            .write_recording_record(&unsaved, &opened(true))
            .unwrap();
        let (_, exporting) = store.new_recording_dir().unwrap();
        store
            .write_recording_record(&exporting, &opened(false))
            .unwrap();

        let recovered = store.recover_recordings();
        assert_eq!(recovered.len(), 1);
        assert!(!unsaved.exists());
        let media = Store::read_recording_record(&exporting)
            .unwrap()
            .media
            .unwrap();
        assert_eq!(
            media.export,
            Export::Failed {
                reason: "interrupted".into()
            }
        );
    }

    #[test]
    fn a_record_from_before_opened_videos_still_loads() {
        let mut json = serde_json::to_value(recording(Export::Ready)).unwrap();
        let media = json["media"].as_object_mut().unwrap();
        assert!(!media.contains_key("opened_from"));
        assert!(!media.contains_key("scratch"));
        assert!(!media.contains_key("skipped_editor"));
        let rec: CaptureRecord = serde_json::from_value(json).unwrap();
        let m = rec.media.unwrap();
        assert_eq!(
            (m.opened_from, m.scratch, m.skipped_editor),
            (None, false, false)
        );
    }

    #[test]
    fn owner_extension_allow_list() {
        assert_eq!(owner_extension("image/heif"), Some("heif"));
        assert_eq!(owner_extension("video/x-m4v"), Some("m4v"));
        assert_eq!(owner_extension("image/svg+xml"), None);
        assert_eq!(owner_extension("application/x-apple-diskimage"), None);
    }

    #[test]
    fn agent_media_extension_ignores_the_claimed_name() {
        // Photos and videos aren't quarantined, so their extension must never come from the
        // sender: an "image/gif" named x.hta would otherwise be saved as an unflagged .hta.
        let gif = SaveMeta {
            mime: "image/gif".into(),
            original_name: "x.hta".into(),
            ..meta()
        };
        assert_eq!(saved_extension(&gif), "gif");
        let m4v = SaveMeta {
            kind: CaptureKind::Video,
            mime: "video/x-m4v".into(),
            original_name: "x.pkg".into(),
            ..meta()
        };
        assert_eq!(saved_extension(&m4v), "m4v");
        // Files keep their own extension; they are quarantined.
        let file = SaveMeta {
            kind: CaptureKind::File,
            mime: "application/octet-stream".into(),
            original_name: "notes.zip".into(),
            ..meta()
        };
        assert_eq!(saved_extension(&file), "zip");
    }

    #[test]
    fn extension_mapping() {
        assert_eq!(extension("video/quicktime", "x"), "mov");
        assert_eq!(extension("application/octet-stream", "clip.MOV"), "mov");
        assert_eq!(extension("application/octet-stream", "weird"), "bin");
    }
}
