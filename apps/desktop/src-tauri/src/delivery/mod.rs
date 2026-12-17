//! Platform-neutral delivery core: settings, folder copy, the latest-capture
//! record and the traits the macOS, Windows and Linux backends implement.

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "linux")]
pub mod linux_clipboard;
#[cfg(target_os = "linux")]
pub mod linux_wayland;
#[cfg(target_os = "linux")]
pub mod linux_x11;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod linux_rules;
pub mod paste_keys;
pub mod saved_list;
pub mod win_rules;
#[cfg(target_os = "windows")]
pub mod windows;

/// This OS's paste backend and permissions.
#[cfg(target_os = "linux")]
pub use linux::{LinuxDelivery as PlatformDelivery, LinuxPermissions as PlatformPermissions};
#[cfg(target_os = "macos")]
pub use macos::{MacDelivery as PlatformDelivery, MacPermissions as PlatformPermissions};
#[cfg(target_os = "windows")]
pub use windows::{WinDelivery as PlatformDelivery, WinPermissions as PlatformPermissions};

use crate::store::{CaptureKind, CaptureRecord};
use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::watch;

/// Whether a clipboard write belongs in clipboard history (Maccy, Raycast, Spotlight, Win+V,
/// Klipper). A capture is on the clipboard from the moment it is picked or stopped, so a paste
/// works at once, but only Done's copy is the one to remember: the earlier ones are marked
/// transient, and the history keeps one entry per capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum History {
    Record,
    Skip,
}

/// Shown when "Save to folder" has no custom folder and the Mac has no `~/Downloads`.
pub const NO_DOWNLOADS_MESSAGE: &str =
    "No Downloads folder found. Choose a folder in SnapToCursor's Settings.";

/// Every capture is saved to the save folder and copied. `Paste` ("Paste at cursor" on) also
/// pastes it where the cursor is; `Folder` (off) leaves the pasting to the owner. Named for the
/// old choice between the two, so old settings and phones keep working.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeliveryMode {
    #[default]
    Paste,
    Folder,
}

/// A new install's save folder, inside the owner's Pictures.
pub const DEFAULT_FOLDER_NAME: &str = "SnapToCursor";

/// Captures older than this are deleted from the app's working store, by default.
pub const DEFAULT_CLEANUP_DAYS: u32 = 7;
/// The longest "Delete old captures after N days" the Settings window accepts.
pub const MAX_CLEANUP_DAYS: u32 = 365;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeliveryConfig {
    pub mode: DeliveryMode,
    /// The custom folder; `None` means `~/Downloads`.
    pub folder: Option<PathBuf>,
    /// Delete captures from the app's working store after this many days; `None` keeps them.
    pub cleanup_days: Option<u32>,
    /// "Delete old captures": the files SnapToCursor saved into the save folder go after this
    /// many days too (and its own copies, if sooner). `None`, the default, keeps them.
    pub saved_days: Option<u32>,
    /// "Show a card after each capture": a corner card instead of a notification. On unless
    /// turned off (older settings files have no such field).
    pub card: bool,
}

impl Default for DeliveryConfig {
    fn default() -> Self {
        DeliveryConfig {
            mode: DeliveryMode::default(),
            folder: None,
            cleanup_days: Some(DEFAULT_CLEANUP_DAYS),
            saved_days: None,
            card: true,
        }
    }
}

/// Read a settings file. Before Downloads became the default folder it was a mode of its
/// own: `"downloads"` loads as Folder with no custom folder, so captures still go there.
fn parse_config(bytes: &[u8]) -> Option<DeliveryConfig> {
    let mut v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    if v.get("mode").and_then(|m| m.as_str()) == Some("downloads") {
        v["mode"] = "folder".into();
        v["folder"] = serde_json::Value::Null;
    }
    serde_json::from_value(v).ok()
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
            .and_then(|b| parse_config(&b))
            .unwrap_or_default();
        let (tx, _rx) = watch::channel(cfg.clone());
        Arc::new(DeliverySettings {
            cfg: Mutex::new(cfg),
            tx,
            path: path.to_path_buf(),
        })
    }

    /// A new install saves into `<Pictures>/SnapToCursor`, made now. Only when nothing was
    /// saved before: an older install keeps Downloads or the folder it chose.
    pub fn first_run_folder(&self, pictures: Option<PathBuf>) {
        if self.path.exists() || self.get().folder.is_some() {
            return;
        }
        let Some(dir) = pictures.map(|p| p.join(DEFAULT_FOLDER_NAME)) else {
            return;
        };
        if let Err(e) = std::fs::create_dir_all(&dir) {
            eprintln!("could not make {}: {e}", dir.display());
            return;
        }
        if let Err(e) = self.set_folder(Some(dir)) {
            eprintln!("could not save the save folder: {e}");
        }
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

    /// `None` turns cleanup off; otherwise 1 to `MAX_CLEANUP_DAYS` days.
    pub fn set_cleanup_days(&self, days: Option<u32>) -> io::Result<DeliveryConfig> {
        if days.is_some_and(|d| !(1..=MAX_CLEANUP_DAYS).contains(&d)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Days must be between 1 and {MAX_CLEANUP_DAYS}"),
            ));
        }
        self.update(|c| c.cleanup_days = days)
    }

    /// "Show a card after each capture" on or off.
    pub fn set_card(&self, on: bool) -> io::Result<DeliveryConfig> {
        self.update(|c| c.card = on)
    }

    /// `None` keeps saved captures; otherwise 1 to `MAX_CLEANUP_DAYS` days.
    pub fn set_saved_days(&self, days: Option<u32>) -> io::Result<DeliveryConfig> {
        if days.is_some_and(|d| !(1..=MAX_CLEANUP_DAYS).contains(&d)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Days must be between 1 and {MAX_CLEANUP_DAYS}"),
            ));
        }
        self.update(|c| c.saved_days = days)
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

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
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
/// never its path. `folder_name: None` means captures are saved to Downloads.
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
    /// Windows: the app in front runs as administrator, and Windows drops keys sent into it.
    Elevated,
    /// Linux on Wayland: the keyboard access for pasting has not been granted.
    NoKeyboard,
}

/// Why a delivery failed, so the phone knows whether the capture-folder note applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailKind {
    /// A setting needs fixing (no folder, folder gone): the message stands alone.
    Config,
    /// The OS refused (a write or a paste failed): sending again may work.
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

/// What a saved capture's name says it is, as macOS names its own (`Screenshot …`,
/// `Screen Recording …`); the phone's say where they came from.
pub fn kind_word(kind: CaptureKind) -> &'static str {
    match kind {
        CaptureKind::Screenshot => "Screenshot",
        CaptureKind::Recording => "Screen Recording",
        CaptureKind::Photo => "Phone Photo",
        CaptureKind::Video => "Phone Video",
        CaptureKind::File => "Phone File",
    }
}

/// `Screenshot 2026-12-10 at 15.23.24.png`: what it is, then when.
pub fn capture_name(kind: CaptureKind, at: DateTime<Local>, ext: &str) -> String {
    format!("{} {}.{ext}", kind_word(kind), at.format("%Y-%m-%d at %H.%M.%S"))
}

/// Copy `src` into `dir` as [`capture_name`], and note it in the saved list (what "Delete old
/// captures" may delete). Never overwrites: a clash gets ` (2)`, ` (3)`, and so on. `dir` must
/// already exist.
pub fn copy_to_folder(
    src: &Path,
    dir: &Path,
    kind: CaptureKind,
    at: DateTime<Local>,
) -> io::Result<PathBuf> {
    let ext = src
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dest = copy_unique(src, dir, &capture_name(kind, at, &ext))?;
    saved_list::note(&dest);
    Ok(dest)
}

/// Copy `src` into `dir` under `name`, keeping it. A clash gets ` (2)`, ` (3)` before the
/// extension (`report (2).pdf`, `README (2)`). `dir` must already exist.
pub fn copy_to_folder_as(src: &Path, dir: &Path, name: &str) -> io::Result<PathBuf> {
    if Path::new(name).file_name() != Some(std::ffi::OsStr::new(name)) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "file name must not contain a path",
        ));
    }
    copy_unique(src, dir, name)
}

fn copy_unique(src: &Path, dir: &Path, base: &str) -> io::Result<PathBuf> {
    let ext_len = Path::new(base).extension().map_or(0, |e| e.len() + 1);
    let (stem, tail) = base.split_at(base.len() - ext_len);
    for n in 1u32.. {
        let name = if n == 1 {
            base.to_string()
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
    /// The sanitized original name of a File capture; Folder copies keep it.
    pub file_name: Option<String>,
}

pub trait Delivery: Send + Sync {
    /// Copies, then pastes where the cursor is (or says why it only copied).
    fn paste(&self, cap: &PasteInput) -> DeliveryResult;
    /// Only copies: ready for the owner to paste.
    fn copy(&self, cap: &PasteInput) -> Result<(), String>;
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
    /// Windows: the network settings, to switch a Public Wi-Fi to Private.
    Network,
    /// macOS: Privacy & Security > Screen Recording, for screenshots.
    ScreenRecording,
}

pub trait Permissions: Send + Sync {
    fn accessibility(&self) -> bool;
    fn notifications(&self) -> NotificationStatus;
    fn prompt_accessibility(&self);
    fn open_settings(&self, which: PermissionPane);
    /// Linux Wayland: whether the app may press keys through the desktop. `None` everywhere
    /// else.
    fn keyboard(&self) -> Option<linux_rules::KeyboardStatus> {
        None
    }
}

/// The most recent owner-initiated capture, for `get_latest_capture`.
#[derive(Default)]
pub struct LatestCapture(Mutex<Option<CaptureRecord>>);

impl LatestCapture {
    pub fn set(&self, rec: CaptureRecord) {
        *self.0.lock().unwrap() = Some(rec);
    }

    /// The latest capture, however old.
    pub fn get(&self) -> Option<CaptureRecord> {
        self.0.lock().unwrap().clone()
    }

    pub fn get_since(&self, max_age: chrono::Duration) -> Option<CaptureRecord> {
        let rec = self.0.lock().unwrap().clone()?;
        (Utc::now() - rec.captured_at <= max_age).then_some(rec)
    }
}

fn saved(dir: &Path, message: Option<String>) -> DeliveryResult {
    DeliveryResult {
        mode: DeliveryMode::Folder,
        result: DeliveryOutcome::Saved,
        app: None,
        folder: Some(folder_display_name(dir)),
        message,
        reason: None,
        kind: None,
    }
}

/// What the phone shows when the custom folder failed and Downloads took the capture.
fn fallback_message(dir: &Path, e: &io::Error) -> String {
    let name = folder_display_name(dir);
    match e.kind() {
        io::ErrorKind::NotFound if !dir.is_dir() => format!(
            "The folder {name} is gone, so it was saved to Downloads. Choose another in SnapToCursor's Settings."
        ),
        io::ErrorKind::PermissionDenied => {
            format!("SnapToCursor can't write to {name}, so it was saved to Downloads.")
        }
        _ => format!("Couldn't save to {name}, so it was saved to Downloads."),
    }
}

/// Save a copy (into the save folder, or Downloads when none is set) and copy it, pasting it at
/// the cursor too when that is on. Fails only when it could neither be saved nor copied; a
/// failed half is said in the message.
pub fn deliver(
    cfg: &DeliveryConfig,
    input: &PasteInput,
    backend: &dyn Delivery,
    downloads_dir: Option<&Path>,
    now: DateTime<Local>,
) -> DeliveryResult {
    deliver_with_path(cfg, input, backend, downloads_dir, now).0
}

/// [`deliver`], and the file it saved, or why nothing was saved.
pub fn deliver_with_path(
    cfg: &DeliveryConfig,
    input: &PasteInput,
    backend: &dyn Delivery,
    downloads_dir: Option<&Path>,
    now: DateTime<Local>,
) -> (DeliveryResult, Result<PathBuf, String>) {
    let (saved, file) = save_with_path(cfg, input, downloads_dir, now);
    let file = file.ok_or_else(|| saved.message.clone().unwrap_or_default());
    let clip = match cfg.mode {
        DeliveryMode::Paste => backend.paste(input),
        DeliveryMode::Folder => match backend.copy(input) {
            Ok(()) => DeliveryResult {
                mode: DeliveryMode::Folder,
                result: DeliveryOutcome::Copied,
                app: None,
                folder: None,
                message: None,
                reason: None,
                kind: None,
            },
            Err(e) => DeliveryResult::failed_os(DeliveryMode::Folder, e),
        },
    };
    let clip = DeliveryResult { mode: cfg.mode, ..clip };
    let result = match (clip.result, saved.result) {
        (DeliveryOutcome::Failed, DeliveryOutcome::Failed) => DeliveryResult { mode: cfg.mode, ..saved },
        // Saved, though not copied: say why it isn't on the clipboard.
        (DeliveryOutcome::Failed, _) => DeliveryResult {
            mode: cfg.mode,
            message: Some(match (&saved.message, &clip.message) {
                (Some(s), Some(c)) => format!("{s} Couldn't copy it: {c}"),
                (None, Some(c)) => format!("Couldn't copy it: {c}"),
                (s, None) => s.clone().unwrap_or_default(),
            }),
            ..saved
        },
        // Pasted or copied, though not saved.
        (_, DeliveryOutcome::Failed) => DeliveryResult {
            message: Some(match (&clip.message, &saved.message) {
                (Some(c), Some(s)) => format!("{c} Not saved: {s}"),
                (None, Some(s)) => format!("Not saved: {s}"),
                (c, None) => c.clone().unwrap_or_default(),
            }),
            ..clip
        },
        (_, _) => DeliveryResult {
            folder: saved.folder,
            message: clip.message.or(saved.message),
            ..clip
        },
    };
    (result, file)
}

/// Save a copy into the save folder, or Downloads when none is set. When the save folder
/// fails, Downloads takes the capture instead, so it always lands somewhere the owner can see.
pub fn save(
    cfg: &DeliveryConfig,
    input: &PasteInput,
    downloads_dir: Option<&Path>,
    now: DateTime<Local>) -> DeliveryResult {
    save_with_path(cfg, input, downloads_dir, now).0
}

/// [`save`], and the file it wrote (`None` when nothing was saved): the name can differ from
/// [`capture_name`] when one already exists.
pub fn save_with_path(
    cfg: &DeliveryConfig,
    input: &PasteInput,
    downloads_dir: Option<&Path>,
    now: DateTime<Local>,
) -> (DeliveryResult, Option<PathBuf>) {
    let mode = DeliveryMode::Folder;
    let copy = |dir: &Path| {
        let dest = match input.file_name.as_deref() {
            Some(name) => copy_to_folder_as(&input.original, dir, name),
            None => copy_to_folder(&input.original, dir, input.kind, now),
        }?;
        if input.kind == CaptureKind::File {
            if let Err(e) = crate::store::quarantine(&dest) {
                eprintln!("could not quarantine {}: {e}", dest.display());
            }
        }
        Ok::<PathBuf, io::Error>(dest)
    };
    match (cfg.folder.as_deref(), downloads_dir) {
        (None, None) => (
            DeliveryResult::failed_config(mode, NO_DOWNLOADS_MESSAGE.to_string()),
            None,
        ),
        (None, Some(dl)) => match copy(dl) {
            Ok(file) => (saved(dl, None), Some(file)),
            Err(e) => (io_failure(mode, dl, &e), None),
        },
        (Some(dir), dl) => match copy(dir) {
            Ok(file) => (saved(dir, None), Some(file)),
            Err(e) => match dl.map(|dl| (dl, copy(dl))) {
                Some((dl, Ok(file))) => (saved(dl, Some(fallback_message(dir, &e))), Some(file)),
                // Report the custom folder's problem: that's the one to fix.
                _ => (io_failure(mode, dir, &e), None),
            },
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

    #[test]
    fn old_delivery_json_turns_the_card_on() {
        let old = br#"{"mode":"paste","folder":null,"cleanup_days":7,"saved_days":null}"#;
        assert!(parse_config(old).unwrap().card);
        assert!(DeliveryConfig::default().card);
        let off = br#"{"mode":"paste","card":false}"#;
        assert!(!parse_config(off).unwrap().card);
    }

    fn input(src: PathBuf) -> PasteInput {
        PasteInput {
            kind: CaptureKind::Photo,
            original: src,
            agent_jpeg: None,
            file_name: None,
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
        fn copy(&self, _cap: &PasteInput) -> Result<(), String> {
            *self.0.lock().unwrap() += 100;
            Ok(())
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
    fn cleanup_defaults_to_seven_days_and_can_be_turned_off() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("delivery.json");
        // A file from before the setting existed gets the default.
        std::fs::write(&f, r#"{"mode":"paste","folder":null}"#).unwrap();
        let s = DeliverySettings::load(&f);
        assert_eq!(s.get().cleanup_days, Some(7));
        s.set_cleanup_days(None).unwrap();
        assert_eq!(DeliverySettings::load(&f).get().cleanup_days, None);
        s.set_cleanup_days(Some(30)).unwrap();
        assert_eq!(DeliverySettings::load(&f).get().cleanup_days, Some(30));
    }

    #[test]
    fn cleanup_days_out_of_range_are_refused() {
        let d = tempfile::tempdir().unwrap();
        let s = DeliverySettings::load(&d.path().join("delivery.json"));
        assert!(s.set_cleanup_days(Some(0)).is_err());
        assert!(s.set_cleanup_days(Some(366)).is_err());
        assert_eq!(s.get().cleanup_days, Some(7));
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
        s.set_mode(DeliveryMode::Folder).unwrap();
        tokio::time::timeout(Duration::from_secs(1), rx.changed())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(rx.borrow().mode, DeliveryMode::Folder);
    }

    #[test]
    fn names_say_what_it_is_then_when() {
        let name = |k| capture_name(k, at(), "x");
        assert_eq!(name(CaptureKind::Screenshot), "Screenshot 2026-12-01 at 23.20.03.x");
        assert_eq!(name(CaptureKind::Recording), "Screen Recording 2026-12-01 at 23.20.03.x");
        assert_eq!(name(CaptureKind::Photo), "Phone Photo 2026-12-01 at 23.20.03.x");
        assert_eq!(name(CaptureKind::Video), "Phone Video 2026-12-01 at 23.20.03.x");
        assert_eq!(name(CaptureKind::File), "Phone File 2026-12-01 at 23.20.03.x");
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
        let p1 = copy_to_folder(&src, &out, CaptureKind::Photo, at()).unwrap();
        let p2 = copy_to_folder(&src, &out, CaptureKind::Photo, at()).unwrap();
        assert_eq!(
            p1.file_name().unwrap(),
            "Phone Photo 2026-12-01 at 23.20.03.jpg"
        );
        assert_eq!(
            p2.file_name().unwrap(),
            "Phone Photo 2026-12-01 at 23.20.03 (2).jpg"
        );
        assert_eq!(std::fs::read(&p1).unwrap(), std::fs::read(&p2).unwrap());
    }

    #[test]
    fn save_with_path_names_the_file_it_wrote() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("a.jpg");
        std::fs::write(&src, b"x").unwrap();
        let out = d.path().join("Out");
        std::fs::create_dir(&out).unwrap();
        let cfg = DeliveryConfig {
            mode: DeliveryMode::Folder,
            folder: Some(out.clone()),
            ..Default::default()
        };
        let (r, p1) = save_with_path(&cfg, &input(src.clone()), None, at());
        assert_eq!(r.result, DeliveryOutcome::Saved);
        let (_, p2) = save_with_path(&cfg, &input(src.clone()), None, at());
        let (p1, p2) = (p1.unwrap(), p2.unwrap());
        assert_ne!(p1, p2);
        assert!(p1.is_file() && p2.is_file());
        assert_eq!(
            p2.file_name().unwrap().to_string_lossy(),
            "Phone Photo 2026-12-01 at 23.20.03 (2).jpg"
        );
        let gone = DeliveryConfig {
            folder: Some(d.path().join("gone")),
            ..cfg
        };
        assert_eq!(save_with_path(&gone, &input(src), None, at()).1, None);
    }

    #[test]
    fn folder_missing_reports_failed() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("a.jpg");
        std::fs::write(&src, b"x").unwrap();
        let cfg = DeliveryConfig {
            mode: DeliveryMode::Folder,
            folder: Some(d.path().join("gone")),
            ..Default::default()
        };
        let r = save(&cfg, &input(src.clone()), None, at());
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
            ..Default::default()
        };
        let r = save(&cfg, &input(src), None, at());
        assert_eq!(r.result, DeliveryOutcome::Failed);
        assert_eq!(
            r.message.as_deref(),
            Some("The folder Receipts is gone. Choose another in SnapToCursor's Settings.")
        );
        assert_eq!(r.kind, Some(FailKind::Config));
    }

    #[cfg(unix)]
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
            ..Default::default()
        };
        let r = save(&cfg, &input(src), None, at());
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(r.result, DeliveryOutcome::Failed);
        assert_eq!(
            r.message.as_deref(),
            Some("SnapToCursor can't write to Locked.")
        );
        assert_eq!(r.kind, Some(FailKind::Os));
    }

    #[test]
    fn gone_custom_folder_falls_back_to_downloads() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("a.jpg");
        std::fs::write(&src, b"x").unwrap();
        let dl = d.path().join("Downloads");
        std::fs::create_dir(&dl).unwrap();
        let cfg = DeliveryConfig {
            mode: DeliveryMode::Folder,
            folder: Some(d.path().join("Receipts")),
            ..Default::default()
        };
        let r = save(&cfg, &input(src), Some(&dl), at());
        assert_eq!(r.result, DeliveryOutcome::Saved);
        assert_eq!(r.folder.as_deref(), Some("Downloads"));
        assert_eq!(
            r.message.as_deref(),
            Some("The folder Receipts is gone, so it was saved to Downloads. Choose another in SnapToCursor's Settings.")
        );
        assert_eq!(std::fs::read_dir(&dl).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn unwritable_custom_folder_falls_back_to_downloads() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("a.jpg");
        std::fs::write(&src, b"x").unwrap();
        let dl = d.path().join("Downloads");
        std::fs::create_dir(&dl).unwrap();
        let locked = d.path().join("Locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
        let cfg = DeliveryConfig {
            mode: DeliveryMode::Folder,
            folder: Some(locked.clone()),
            ..Default::default()
        };
        let r = save(&cfg, &input(src), Some(&dl), at());
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(r.result, DeliveryOutcome::Saved);
        assert_eq!(
            r.message.as_deref(),
            Some("SnapToCursor can't write to Locked, so it was saved to Downloads.")
        );
    }

    #[test]
    fn when_downloads_fails_too_the_custom_folder_problem_is_reported() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("a.jpg");
        std::fs::write(&src, b"x").unwrap();
        let cfg = DeliveryConfig {
            mode: DeliveryMode::Folder,
            folder: Some(d.path().join("Receipts")),
            ..Default::default()
        };
        let missing_dl = d.path().join("NoDownloads");
        let r = save(&cfg, &input(src), Some(&missing_dl), at());
        assert_eq!(r.result, DeliveryOutcome::Failed);
        assert_eq!(
            r.message.as_deref(),
            Some("The folder Receipts is gone. Choose another in SnapToCursor's Settings.")
        );
    }

    #[test]
    fn no_custom_folder_and_no_downloads_is_a_config_failure() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("a.jpg");
        std::fs::write(&src, b"x").unwrap();
        let cfg = DeliveryConfig {
            mode: DeliveryMode::Folder,
            ..Default::default()
        };
        let r = save(&cfg, &input(src), None, at());
        assert_eq!(r.message.as_deref(), Some(NO_DOWNLOADS_MESSAGE));
        assert_eq!(r.kind, Some(FailKind::Config));
    }

    #[test]
    fn other_io_error_ends_with_one_period() {
        let dir = Path::new("/x/Out");
        let r = io_failure(DeliveryMode::Folder, dir, &io::Error::other("disk on fire"));
        assert_eq!(r.message.as_deref(), Some("disk on fire."));
        assert_eq!(r.kind, Some(FailKind::Os));
        let r = io_failure(DeliveryMode::Folder, dir, &io::Error::other("Disk full."));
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
    fn folder_unset_saves_to_downloads() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("a.jpg");
        std::fs::write(&src, b"x").unwrap();
        let dl = d.path().join("Downloads");
        std::fs::create_dir(&dl).unwrap();
        let cfg = DeliveryConfig {
            mode: DeliveryMode::Folder,
            folder: None,
            ..Default::default()
        };
        let r = save(&cfg, &input(src), Some(&dl), at());
        assert_eq!(r.result, DeliveryOutcome::Saved);
        assert_eq!(r.folder.as_deref(), Some("Downloads"));
        assert_eq!(std::fs::read_dir(&dl).unwrap().count(), 1);
    }

    #[test]
    fn custom_folder_wins_over_downloads() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("a.jpg");
        std::fs::write(&src, b"x").unwrap();
        let dl = d.path().join("Downloads");
        let shots = d.path().join("Shots");
        std::fs::create_dir(&dl).unwrap();
        std::fs::create_dir(&shots).unwrap();
        let cfg = DeliveryConfig {
            mode: DeliveryMode::Folder,
            folder: Some(shots.clone()),
            ..Default::default()
        };
        let r = save(&cfg, &input(src), Some(&dl), at());
        assert_eq!(r.folder.as_deref(), Some("Shots"));
        assert_eq!(std::fs::read_dir(&shots).unwrap().count(), 1);
        assert_eq!(std::fs::read_dir(&dl).unwrap().count(), 0);
    }

    #[test]
    fn legacy_downloads_mode_loads_as_folder_with_no_custom_folder() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("delivery.json");
        std::fs::write(&f, r#"{"mode":"downloads","folder":"/Users/a/Shots"}"#).unwrap();
        let cfg = DeliverySettings::load(&f).get();
        assert_eq!(cfg.mode, DeliveryMode::Folder);
        assert_eq!(cfg.folder, None);
    }

    #[test]
    fn legacy_folder_mode_keeps_its_folder() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("delivery.json");
        std::fs::write(&f, r#"{"mode":"folder","folder":"/Users/a/Shots"}"#).unwrap();
        let cfg = DeliverySettings::load(&f).get();
        assert_eq!(cfg.mode, DeliveryMode::Folder);
        assert_eq!(cfg.folder, Some(PathBuf::from("/Users/a/Shots")));
    }

    #[test]
    fn copy_as_keeps_name() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("blob.tmp");
        std::fs::write(&src, b"bytes").unwrap();
        let out = d.path().join("out");
        std::fs::create_dir(&out).unwrap();
        let p = copy_to_folder_as(&src, &out, "report.pdf").unwrap();
        assert_eq!(p, out.join("report.pdf"));
        assert_eq!(std::fs::read(&p).unwrap(), b"bytes");
    }

    #[test]
    fn copy_as_rejects_path_names() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("blob.tmp");
        std::fs::write(&src, b"bytes").unwrap();
        for bad in ["../x", ""] {
            let e = copy_to_folder_as(&src, d.path(), bad).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::InvalidInput, "{bad:?}");
        }
    }

    #[test]
    fn folder_copy_of_file_is_quarantined() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("blob.tmp");
        std::fs::write(&src, b"bytes").unwrap();
        let out = d.path().join("out");
        std::fs::create_dir(&out).unwrap();
        let cfg = DeliveryConfig {
            mode: DeliveryMode::Folder,
            folder: Some(out.clone()),
            ..Default::default()
        };
        let mut inp = input(src);
        inp.kind = CaptureKind::File;
        inp.file_name = Some("a.zip".into());
        save(&cfg, &inp, None, at());
        let attr = crate::store::tests::quarantine_attr(&out.join("a.zip"));
        if cfg!(target_os = "linux") {
            assert_eq!(attr, None, "Linux files carry no downloaded-file mark");
        } else {
            let attr = attr.expect("mark");
            assert!(crate::store::tests::is_our_mark(&attr), "{attr:?}");
        }
    }

    #[test]
    fn copy_as_resolves_name_clash() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("blob.tmp");
        std::fs::write(&src, b"bytes").unwrap();
        let out = d.path().join("out");
        std::fs::create_dir(&out).unwrap();
        let p1 = copy_to_folder_as(&src, &out, "report.pdf").unwrap();
        let p2 = copy_to_folder_as(&src, &out, "report.pdf").unwrap();
        assert_eq!(p1.file_name().unwrap(), "report.pdf");
        assert_eq!(p2.file_name().unwrap(), "report (2).pdf");
        let r1 = copy_to_folder_as(&src, &out, "README").unwrap();
        let r2 = copy_to_folder_as(&src, &out, "README").unwrap();
        assert_eq!(r1.file_name().unwrap(), "README");
        assert_eq!(r2.file_name().unwrap(), "README (2)");
    }

    #[test]
    fn folder_mode_file_keeps_its_name() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("blob.tmp");
        std::fs::write(&src, b"bytes").unwrap();
        let out = d.path().join("out");
        std::fs::create_dir(&out).unwrap();
        let cfg = DeliveryConfig {
            mode: DeliveryMode::Folder,
            folder: Some(out.clone()),
            ..DeliveryConfig::default()
        };
        let mut inp = input(src);
        inp.kind = CaptureKind::File;
        inp.file_name = Some("report.pdf".into());
        let r = save(&cfg, &inp, None, at());
        assert_eq!(r.result, DeliveryOutcome::Saved);
        assert_eq!(std::fs::read(out.join("report.pdf")).unwrap(), b"bytes");
    }

    #[test]
    fn every_capture_is_saved_and_copied_and_pasted_only_when_asked() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("a.jpg");
        std::fs::write(&src, b"x").unwrap();
        let dl = d.path().join("Downloads");
        std::fs::create_dir(&dl).unwrap();
        for (mode, calls, outcome) in [
            (DeliveryMode::Paste, 1, DeliveryOutcome::Pasted),
            (DeliveryMode::Folder, 100, DeliveryOutcome::Copied),
        ] {
            let cfg = DeliveryConfig {
                mode,
                ..Default::default()
            };
            let fake = Fake(Mutex::new(0));
            let r = deliver(&cfg, &input(src.clone()), &fake, Some(&dl), at());
            assert_eq!(*fake.0.lock().unwrap(), calls, "{mode:?}");
            assert_eq!(r.result, outcome);
            assert_eq!(r.mode, mode);
            assert_eq!(r.folder.as_deref(), Some("Downloads"));
        }
        assert_eq!(std::fs::read_dir(&dl).unwrap().count(), 2);
    }

    #[test]
    fn copied_but_not_saved_says_why() {
        let d = tempfile::tempdir().unwrap();
        let cfg = DeliveryConfig {
            mode: DeliveryMode::Folder,
            ..Default::default()
        };
        let r = deliver(&cfg, &input(d.path().join("a.jpg")), &Fake(Mutex::new(0)), None, at());
        assert_eq!(r.result, DeliveryOutcome::Copied);
        assert_eq!(r.message.as_deref(), Some(format!("Not saved: {NO_DOWNLOADS_MESSAGE}").as_str()));
    }

    #[test]
    fn paste_mode_calls_backend() {
        let d = tempfile::tempdir().unwrap();
        let fake = Fake(Mutex::new(0));
        let cfg = DeliveryConfig::default();
        let r = deliver(&cfg, &input(d.path().join("a.jpg")), &fake, None, at());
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
            name: None,
            media: None,
        };
        l.set(rec.clone());
        assert!(l.get_since(chrono::Duration::seconds(60)).is_none());
        assert!(l.get_since(chrono::Duration::seconds(300)).is_some());
        rec.captured_at = Utc::now();
        l.set(rec);
        assert!(l.get_since(chrono::Duration::seconds(60)).is_some());
    }
}
