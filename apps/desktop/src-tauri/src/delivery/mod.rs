//! Platform-neutral delivery core: settings, folder copy, the latest-capture
//! record and the traits the macOS backend implements.

#[cfg(target_os = "macos")]
pub mod macos;
pub mod paste_keys;

use crate::store::{CaptureKind, CaptureRecord};
use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::watch;

pub const NO_FOLDER_MESSAGE: &str = "No custom folder set. Choose one in SnapToCursor's Settings.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeliveryMode {
    #[default]
    Paste,
    Downloads,
    Folder,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DeliveryConfig {
    pub mode: DeliveryMode,
    pub folder: Option<PathBuf>,
}

pub struct DeliverySettings {
    cfg: Mutex<DeliveryConfig>,
    tx: watch::Sender<DeliveryConfig>,
    path: PathBuf,
}

impl DeliverySettings {
    pub fn load(path: &Path) -> Arc<DeliverySettings> {
        let cfg: DeliveryConfig = std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let (tx, _rx) = watch::channel(cfg.clone());
        Arc::new(DeliverySettings {
            cfg: Mutex::new(cfg),
            tx,
            path: path.to_path_buf(),
        })
    }

    pub fn get(&self) -> DeliveryConfig {
        self.cfg.lock().unwrap().clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<DeliveryConfig> {
        self.tx.subscribe()
    }

    pub fn set_mode(&self, mode: DeliveryMode) -> io::Result<DeliveryConfig> {
        self.update(|c| c.mode = mode)
    }

    pub fn set_folder(&self, folder: Option<PathBuf>) -> io::Result<DeliveryConfig> {
        self.update(|c| c.folder = folder)
    }

    fn update(&self, f: impl FnOnce(&mut DeliveryConfig)) -> io::Result<DeliveryConfig> {
        let mut guard = self.cfg.lock().unwrap();
        let mut next = guard.clone();
        f(&mut next);
        write_atomic(
            &self.path,
            &serde_json::to_vec_pretty(&next).map_err(io::Error::other)?,
        )?;
        *guard = next.clone();
        self.tx.send_replace(next.clone());
        Ok(next)
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// Last path component, e.g. "Downloads" for `~/Downloads`.
pub fn folder_display_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.display().to_string())
}

/// What the phone sees of the delivery settings: the mode and the custom folder's name,
/// never its path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveryView {
    pub mode: DeliveryMode,
    pub folder_name: Option<String>,
}

impl From<&DeliveryConfig> for DeliveryView {
    fn from(cfg: &DeliveryConfig) -> Self {
        DeliveryView {
            mode: cfg.mode,
            folder_name: cfg.folder.as_deref().map(folder_display_name),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeliveryOutcome {
    Pasted,
    Copied,
    Saved,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CopyReason {
    NotTrusted,
    NoTarget,
    /// The screen is locked or the session is not on the console: a keystroke would go nowhere.
    Locked,
}

/// Why a delivery failed, so the phone knows whether the capture-folder note applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailKind {
    /// A setting needs fixing (no folder, folder gone): the message stands alone.
    Config,
    /// The OS refused: the phone adds "It's also in SnapToCursor's captures folder."
    Os,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveryResult {
    pub mode: DeliveryMode,
    pub result: DeliveryOutcome,
    pub app: Option<String>,
    pub folder: Option<String>,
    pub message: Option<String>,
    pub reason: Option<CopyReason>,
    /// Set on `failed` only.
    #[serde(default)]
    pub kind: Option<FailKind>,
}

/// `s` with exactly one trailing period added when it has none.
fn sentence(s: String) -> String {
    let t = s.trim_end();
    if t.ends_with(['.', '!', '?']) {
        t.to_string()
    } else {
        format!("{t}.")
    }
}

impl DeliveryResult {
    fn failed(mode: DeliveryMode, message: String, kind: FailKind) -> Self {
        DeliveryResult {
            mode,
            result: DeliveryOutcome::Failed,
            app: None,
            folder: None,
            message: Some(message),
            reason: None,
            kind: Some(kind),
        }
    }

    /// A settings problem; the message is shown as is.
    pub fn failed_config(mode: DeliveryMode, message: String) -> Self {
        Self::failed(mode, message, FailKind::Config)
    }

    /// An OS or backend error; the message gets a closing period if it lacks one.
    pub fn failed_os(mode: DeliveryMode, message: String) -> Self {
        Self::failed(mode, sentence(message), FailKind::Os)
    }
}

/// Owner-facing wording for a failed copy into `dir`.
pub(crate) fn io_failure(mode: DeliveryMode, dir: &Path, e: &io::Error) -> DeliveryResult {
    let name = folder_display_name(dir);
    match e.kind() {
        io::ErrorKind::NotFound if !dir.is_dir() => DeliveryResult::failed_config(
            mode,
            format!("The folder {name} is gone. Choose another in SnapToCursor's Settings."),
        ),
        io::ErrorKind::PermissionDenied => {
            DeliveryResult::failed_os(mode, format!("SnapToCursor can't write to {name}."))
        }
        _ => DeliveryResult::failed_os(mode, e.to_string()),
    }
}

pub fn timestamped_name(at: DateTime<Local>, ext: &str) -> String {
    format!("SnapToCursor {}.{ext}", at.format("%Y-%m-%d at %H.%M.%S"))
}

/// Copy `src` into `dir` as `SnapToCursor <timestamp>.<ext>`. Never overwrites:
/// a clash gets ` (2)`, ` (3)`, and so on. `dir` must already exist.
pub fn copy_to_folder(src: &Path, dir: &Path, at: DateTime<Local>) -> io::Result<PathBuf> {
    let ext = src
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_default();
    let base = timestamped_name(at, &ext);
    let stem_len = base.len() - if ext.is_empty() { 0 } else { ext.len() + 1 };
    let (stem, tail) = base.split_at(stem_len);
    for n in 1u32.. {
        let name = if n == 1 {
            base.clone()
        } else {
            format!("{stem} ({n}){tail}")
        };
        let dest = dir.join(name);
        let mut out = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&dest)
        {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        let copied = std::fs::File::open(src).and_then(|mut i| io::copy(&mut i, &mut out));
        if let Err(e) = copied.and_then(|_| out.flush()) {
            drop(out);
            let _ = std::fs::remove_file(&dest);
            return Err(e);
        }
        return Ok(dest);
    }
    unreachable!()
}

pub struct PasteInput {
    pub kind: CaptureKind,
    pub original: PathBuf,
    pub agent_jpeg: Option<PathBuf>,
}

pub trait Delivery: Send + Sync {
    fn paste(&self, cap: &PasteInput) -> DeliveryResult;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotificationStatus {
    Granted,
    Denied,
    NotDetermined,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionPane {
    Accessibility,
    Notifications,
}

pub trait Permissions: Send + Sync {
    fn accessibility(&self) -> bool;
    fn notifications(&self) -> NotificationStatus;
    fn prompt_accessibility(&self);
    fn open_settings(&self, which: PermissionPane);
}

/// The most recent owner-initiated capture, for `get_latest_capture`.
#[derive(Default)]
pub struct LatestCapture(Mutex<Option<CaptureRecord>>);

impl LatestCapture {
    pub fn set(&self, rec: CaptureRecord) {
        *self.0.lock().unwrap() = Some(rec);
    }

    pub fn get_since(&self, max_age: chrono::Duration) -> Option<CaptureRecord> {
        let rec = self.0.lock().unwrap().clone()?;
        (Utc::now() - rec.captured_at <= max_age).then_some(rec)
    }
}

fn copy_into(
    mode: DeliveryMode,
    dir: &Path,
    input: &PasteInput,
    now: DateTime<Local>,
) -> DeliveryResult {
    match copy_to_folder(&input.original, dir, now) {
        Ok(_) => DeliveryResult {
            mode,
            result: DeliveryOutcome::Saved,
            app: None,
            folder: Some(folder_display_name(dir)),
            message: None,
            reason: None,
            kind: None,
        },
        Err(e) => io_failure(mode, dir, &e),
    }
}

pub fn deliver(
    cfg: &DeliveryConfig,
    input: &PasteInput,
    backend: &dyn Delivery,
    downloads_dir: &Path,
    now: DateTime<Local>,
) -> DeliveryResult {
    match cfg.mode {
        DeliveryMode::Paste => backend.paste(input),
        DeliveryMode::Downloads => copy_into(DeliveryMode::Downloads, downloads_dir, input, now),
        DeliveryMode::Folder => match &cfg.folder {
            Some(dir) => copy_into(DeliveryMode::Folder, dir, input, now),
            None => {
                DeliveryResult::failed_config(DeliveryMode::Folder, NO_FOLDER_MESSAGE.to_string())
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{CaptureKind, CaptureRecord};
    use chrono::{Local, TimeZone, Utc};
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::time::Duration;

    fn at() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 1, 23, 20, 3).unwrap()
    }

    fn input(src: PathBuf) -> PasteInput {
        PasteInput {
            kind: CaptureKind::Photo,
            original: src,
            agent_jpeg: None,
        }
    }

    struct Fake(Mutex<u32>);
    impl Delivery for Fake {
        fn paste(&self, _cap: &PasteInput) -> DeliveryResult {
            *self.0.lock().unwrap() += 1;
            DeliveryResult {
                mode: DeliveryMode::Paste,
                result: DeliveryOutcome::Pasted,
                app: Some("X".into()),
                folder: None,
                message: None,
                reason: None,
                kind: None,
            }
        }
    }

    #[test]
    fn settings_default_is_paste() {
        let d = tempfile::tempdir().unwrap();
        let s = DeliverySettings::load(&d.path().join("delivery.json"));
        assert_eq!(s.get().mode, DeliveryMode::Paste);
        assert_eq!(s.get().folder, None);
    }

    #[test]
    fn settings_round_trip() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("delivery.json");
        let s = DeliverySettings::load(&f);
        s.set_mode(DeliveryMode::Folder).unwrap();
        s.set_folder(Some(d.path().to_path_buf())).unwrap();
        let again = DeliverySettings::load(&f).get();
        assert_eq!(again.mode, DeliveryMode::Folder);
        assert_eq!(again.folder, Some(d.path().to_path_buf()));
        assert!(std::fs::read_to_string(&f).unwrap().contains("\"folder\""));
    }

    #[test]
    fn settings_bad_file_defaults() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("delivery.json");
        std::fs::write(&f, "not json").unwrap();
        assert_eq!(DeliverySettings::load(&f).get().mode, DeliveryMode::Paste);
    }

    #[tokio::test]
    async fn set_mode_notifies_subscribers() {
        let d = tempfile::tempdir().unwrap();
        let s = DeliverySettings::load(&d.path().join("delivery.json"));
        let mut rx = s.subscribe();
        s.set_mode(DeliveryMode::Downloads).unwrap();
        tokio::time::timeout(Duration::from_secs(1), rx.changed())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(rx.borrow().mode, DeliveryMode::Downloads);
    }

    #[test]
    fn timestamped_name_format() {
        assert_eq!(
            timestamped_name(at(), "jpg"),
            "SnapToCursor 2026-12-01 at 23.20.03.jpg"
        );
    }

    #[test]
    fn folder_display_name_is_last_component() {
        assert_eq!(
            folder_display_name(Path::new("/Users/a/Downloads")),
            "Downloads"
        );
    }

    #[test]
    fn copy_resolves_name_clash() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("a.jpg");
        std::fs::write(&src, b"bytes").unwrap();
        let out = d.path().join("out");
        std::fs::create_dir(&out).unwrap();
        let p1 = copy_to_folder(&src, &out, at()).unwrap();
        let p2 = copy_to_folder(&src, &out, at()).unwrap();
        assert_eq!(
            p1.file_name().unwrap(),
            "SnapToCursor 2026-12-01 at 23.20.03.jpg"
        );
        assert_eq!(
            p2.file_name().unwrap(),
            "SnapToCursor 2026-12-01 at 23.20.03 (2).jpg"
        );
        assert_eq!(std::fs::read(&p1).unwrap(), std::fs::read(&p2).unwrap());
    }

    #[test]
    fn folder_missing_reports_failed() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("a.jpg");
        std::fs::write(&src, b"x").unwrap();
        let cfg = DeliveryConfig {
            mode: DeliveryMode::Folder,
            folder: Some(d.path().join("gone")),
        };
        let fake = Fake(Mutex::new(0));
        let r = deliver(&cfg, &input(src.clone()), &fake, d.path(), at());
        assert_eq!(r.result, DeliveryOutcome::Failed);
        assert!(!r.message.unwrap().is_empty());
        assert!(src.exists());
    }

    #[test]
    fn folder_gone_is_a_config_failure() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("a.jpg");
        std::fs::write(&src, b"x").unwrap();
        let cfg = DeliveryConfig {
            mode: DeliveryMode::Folder,
            folder: Some(d.path().join("Receipts")),
        };
        let r = deliver(&cfg, &input(src), &Fake(Mutex::new(0)), d.path(), at());
        assert_eq!(r.result, DeliveryOutcome::Failed);
        assert_eq!(
            r.message.as_deref(),
            Some("The folder Receipts is gone. Choose another in SnapToCursor's Settings.")
        );
        assert_eq!(r.kind, Some(FailKind::Config));
    }

    #[test]
    fn folder_not_writable_is_an_os_failure() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("a.jpg");
        std::fs::write(&src, b"x").unwrap();
        let locked = d.path().join("Locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
        let cfg = DeliveryConfig {
            mode: DeliveryMode::Folder,
            folder: Some(locked.clone()),
        };
        let r = deliver(&cfg, &input(src), &Fake(Mutex::new(0)), d.path(), at());
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(r.result, DeliveryOutcome::Failed);
        assert_eq!(
            r.message.as_deref(),
            Some("SnapToCursor can't write to Locked.")
        );
        assert_eq!(r.kind, Some(FailKind::Os));
    }

    #[test]
    fn other_io_error_ends_with_one_period() {
        let dir = Path::new("/x/Out");
        let r = io_failure(
            DeliveryMode::Downloads,
            dir,
            &io::Error::other("disk on fire"),
        );
        assert_eq!(r.message.as_deref(), Some("disk on fire."));
        assert_eq!(r.kind, Some(FailKind::Os));
        let r = io_failure(
            DeliveryMode::Downloads,
            dir,
            &io::Error::other("Disk full."),
        );
        assert_eq!(r.message.as_deref(), Some("Disk full."));
    }

    #[test]
    fn os_failure_adds_a_missing_period() {
        let r = DeliveryResult::failed_os(DeliveryMode::Paste, "could not write".into());
        assert_eq!(r.message.as_deref(), Some("could not write."));
        assert_eq!(r.kind, Some(FailKind::Os));
        assert_eq!(
            serde_json::to_value(&r).unwrap()["kind"],
            serde_json::json!("os")
        );
    }

    #[test]
    fn folder_unset_reports_failed() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("a.jpg");
        std::fs::write(&src, b"x").unwrap();
        let cfg = DeliveryConfig {
            mode: DeliveryMode::Folder,
            folder: None,
        };
        let r = deliver(&cfg, &input(src), &Fake(Mutex::new(0)), d.path(), at());
        assert_eq!(r.result, DeliveryOutcome::Failed);
        assert_eq!(
            r.message.as_deref(),
            Some("No custom folder set. Choose one in SnapToCursor's Settings.")
        );
        assert_eq!(r.kind, Some(FailKind::Config));
    }

    #[test]
    fn downloads_mode_saves() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("a.jpg");
        std::fs::write(&src, b"x").unwrap();
        let dl = d.path().join("Downloads");
        std::fs::create_dir(&dl).unwrap();
        let cfg = DeliveryConfig {
            mode: DeliveryMode::Downloads,
            folder: None,
        };
        let r = deliver(&cfg, &input(src), &Fake(Mutex::new(0)), &dl, at());
        assert_eq!(r.result, DeliveryOutcome::Saved);
        assert_eq!(r.folder.as_deref(), Some("Downloads"));
    }

    #[test]
    fn paste_mode_calls_backend() {
        let d = tempfile::tempdir().unwrap();
        let fake = Fake(Mutex::new(0));
        let cfg = DeliveryConfig::default();
        let r = deliver(&cfg, &input(d.path().join("a.jpg")), &fake, d.path(), at());
        assert_eq!(*fake.0.lock().unwrap(), 1);
        assert_eq!(r.result, DeliveryOutcome::Pasted);
    }

    #[test]
    fn latest_respects_max_age() {
        let l = LatestCapture::default();
        assert!(l.get_since(chrono::Duration::seconds(60)).is_none());
        let mut rec = CaptureRecord {
            request_id: None,
            kind: CaptureKind::Photo,
            path: PathBuf::from("/x.jpg"),
            mime: "image/jpeg".into(),
            bytes: 1,
            captured_at: Utc::now() - chrono::Duration::seconds(120),
            prompt: None,
            origin: crate::store::Origin::Agent,
        };
        l.set(rec.clone());
        assert!(l.get_since(chrono::Duration::seconds(60)).is_none());
        assert!(l.get_since(chrono::Duration::seconds(300)).is_some());
        rec.captured_at = Utc::now();
        l.set(rec);
        assert!(l.get_since(chrono::Duration::seconds(60)).is_some());
    }
}
