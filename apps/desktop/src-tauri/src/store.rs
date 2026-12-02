//! Capture store: streams uploads to disk atomically with a JSON sidecar.

use std::path::PathBuf;

use bytes::Bytes;
use chrono::{DateTime, Local, Utc};
use futures_util::{Stream, StreamExt};
use rand::Rng;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptureKind {
    Photo,
    Video,
}

impl CaptureKind {
    fn as_str(self) -> &'static str {
        match self {
            CaptureKind::Photo => "photo",
            CaptureKind::Video => "video",
        }
    }
}

/// Who started a capture: an agent's request, or the owner on their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// Phase 1 sidecars have no `origin`: they all answered an agent's request.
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

pub struct Store {
    captures_dir: PathBuf,
}

/// The saved extension for a photo or video the owner sends, from its MIME type alone.
/// `None` means the type is not accepted.
pub fn owner_extension(mime: &str) -> Option<&'static str> {
    Some(match mime {
        "image/jpeg" => "jpg",
        "image/heic" => "heic",
        "image/heif" => "heif",
        "image/png" => "png",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/tiff" => "tiff",
        "video/quicktime" => "mov",
        "video/mp4" => "mp4",
        "video/x-m4v" => "m4v",
        _ => return None,
    })
}

/// Owner captures never use the client's filename; agent captures keep phase 1's rule.
fn saved_extension(meta: &SaveMeta) -> String {
    match meta.origin {
        Origin::Owner => owner_extension(&meta.mime).unwrap_or("bin").to_string(),
        Origin::Agent => extension(&meta.mime, &meta.original_name),
    }
}

fn extension(mime: &str, original_name: &str) -> String {
    match mime {
        "image/jpeg" => "jpg",
        "image/heic" => "heic",
        "image/png" => "png",
        "video/quicktime" => "mov",
        "video/mp4" => "mp4",
        _ => {
            let ext = original_name
                .rsplit_once('.')
                .map(|(_, e)| e.to_ascii_lowercase())
                .filter(|e| {
                    !e.is_empty() && e.len() <= 5 && e.chars().all(|c| c.is_ascii_alphanumeric())
                });
            return ext.unwrap_or_else(|| "bin".to_string());
        }
    }
    .to_string()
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
        let now = Utc::now();
        let name = format!(
            "{}_{}_{}.{}",
            now.with_timezone(&Local).format("%Y-%m-%d_%H-%M-%S"),
            meta.kind.as_str(),
            random_suffix(),
            saved_extension(&meta),
        );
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
        };
        let finish = async {
            tokio::fs::rename(&part_path, &final_path).await?;
            guard.armed = false;
            let sidecar = self.captures_dir.join(format!("{name}.json"));
            let json = serde_json::to_vec_pretty(&record).map_err(std::io::Error::other)?;
            tokio::fs::write(sidecar, json).await
        };
        if let Err(e) = finish.await {
            let _ = tokio::fs::remove_file(&part_path).await;
            let _ = tokio::fs::remove_file(&final_path).await;
            guard.armed = false;
            return Err(StoreError::Io(e));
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
mod tests {
    use super::*;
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
    async fn saves_stream_and_sidecar() {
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
        let sidecar = rec.path.with_file_name(format!("{name}.json"));
        let parsed: CaptureRecord =
            serde_json::from_slice(&std::fs::read(sidecar).unwrap()).unwrap();
        assert_eq!(parsed, rec);
        assert!(!entries(&dir.path().join("captures"))
            .iter()
            .any(|n| n.ends_with(".part")));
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
    fn sidecar_without_origin_is_agent() {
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

    #[test]
    fn owner_extension_allow_list() {
        assert_eq!(owner_extension("image/heif"), Some("heif"));
        assert_eq!(owner_extension("video/x-m4v"), Some("m4v"));
        assert_eq!(owner_extension("image/svg+xml"), None);
        assert_eq!(owner_extension("application/x-apple-diskimage"), None);
    }

    #[test]
    fn extension_mapping() {
        assert_eq!(extension("video/quicktime", "x"), "mov");
        assert_eq!(extension("application/octet-stream", "clip.MOV"), "mov");
        assert_eq!(extension("application/octet-stream", "weird"), "bin");
    }
}
