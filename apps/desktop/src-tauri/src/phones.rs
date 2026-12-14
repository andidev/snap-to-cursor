//! The paired phones: each with its own key, the pairing secret a QR code carries, and the old
//! shared token kept aside for one year so phones paired before the update can move over.
//!
//! Files beside the settings, all written atomically and owner-only ([`write_owner_only`]):
//! `pairing-secret`, `phones.json`, and `legacy.json` (`{token, until}`, the old `pairing-token`
//! moved aside on the first run of this version; deleted once `until` passes).

use std::collections::BTreeSet;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::Rng;
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;

use crate::config::Paths;
use crate::phone_crypto::{derive_phone_key, proof_ok, KeyPair};

/// How long the old token moves phones over, from the first run of this version.
const LEGACY_FOR: Duration = Duration::from_secs(365 * 24 * 60 * 60);
/// `touch` writes `phones.json` at most this often; last-seen times in between live in memory.
const TOUCH_WRITE_EVERY: Duration = Duration::from_secs(60);

/// What a phone is, as neutral codes (never client text): the label is built from these in the
/// owner's current language whenever it is shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub kind: DeviceKind,
    /// One of [`BROWSERS`]; anything else is never stored or shown.
    #[serde(default)]
    pub browser: Option<String>,
    /// The page runs as a Home Screen app.
    #[serde(default)]
    pub home_screen: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceKind {
    Iphone,
    Ipad,
    Android,
    Mac,
    #[serde(other)]
    Phone,
}

/// A bare User-Agent, no page `label`.
impl From<&str> for Device {
    fn from(user_agent: &str) -> Device {
        Device::from_request(user_agent, None)
    }
}

const BROWSERS: [&str; 4] = ["Chrome", "Firefox", "Edge", "Safari"];

impl Device {
    /// From a User-Agent and the page's own `label` (only `home_screen` is honoured).
    pub fn from_request(user_agent: &str, label: Option<&str>) -> Device {
        let ua = user_agent;
        let kind = if ua.contains("iPhone") {
            DeviceKind::Iphone
        } else if ua.contains("iPad") {
            DeviceKind::Ipad
        } else if ua.contains("Android") {
            DeviceKind::Android
        } else if ua.contains("Macintosh") {
            DeviceKind::Mac
        } else {
            DeviceKind::Phone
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
        Device {
            kind,
            browser: browser.map(str::to_string),
            home_screen: label == Some(crate::pair_requests::HOME_SCREEN),
        }
    }

    /// The label in the owner's current language.
    pub fn label_now(&self) -> String {
        self.label_in(&crate::i18n::current())
    }

    /// The device's own name in language `tag`, such as "iPhone" (no browser).
    pub fn name_in(&self, tag: &str) -> String {
        let t = |id: &str| crate::i18n::format_in(tag, id, &[]);
        match self.kind {
            DeviceKind::Iphone => "iPhone".to_string(),
            DeviceKind::Ipad => "iPad".to_string(),
            DeviceKind::Android => t("pair-device-android"),
            DeviceKind::Mac => "Mac".to_string(),
            DeviceKind::Phone => t("pair-device-phone"),
        }
    }

    /// The label in language `tag`, such as "iPhone \u{b7} Safari".
    pub fn label_in(&self, tag: &str) -> String {
        let t = |id: &str| crate::i18n::format_in(tag, id, &[]);
        let name = self.name_in(tag);
        if self.home_screen {
            return format!("{name} \u{b7} {}", t("pair-device-home-screen"));
        }
        match self.browser.as_deref().filter(|b| BROWSERS.contains(b)) {
            Some(b) => format!("{name} \u{b7} {b}"),
            None => name,
        }
    }
}

/// One paired phone. `Debug` leaves the key out.
#[derive(Clone, PartialEq, Eq)]
pub struct PhoneEntry {
    pub id: String,
    pub key: [u8; 32],
    /// Rendered when it paired (or as stored, for a phone without a `device`); show
    /// [`PhoneEntry::label_in`] instead.
    pub label: String,
    pub device: Option<Device>,
    pub paired_at: SystemTime,
    pub moved_over: Option<SystemTime>,
    pub last_seen: Option<SystemTime>,
}

impl PhoneEntry {
    /// The label in language `tag`: built from `device`, else the stored text.
    pub fn label_in(&self, tag: &str) -> String {
        match &self.device {
            Some(d) => d.label_in(tag),
            None => self.label.clone(),
        }
    }

    /// The label in the owner's current language.
    pub fn label_now(&self) -> String {
        self.label_in(&crate::i18n::current())
    }

    /// The device's own name in the owner's language ("iPhone"), if the phone's kind is known.
    pub fn device_name_now(&self) -> Option<String> {
        self.device
            .as_ref()
            .map(|d| d.name_in(&crate::i18n::current()))
    }
}

impl fmt::Debug for PhoneEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PhoneEntry")
            .field("id", &self.id)
            .field("key", &"<hidden>")
            .field("label", &self.label)
            .field("paired_at", &self.paired_at)
            .field("moved_over", &self.moved_over)
            .field("last_seen", &self.last_seen)
            .finish()
    }
}

/// A phone as Settings lists it: no key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PhoneView {
    pub id: String,
    pub label: String,
    pub paired_at_ms: u64,
    pub moved_over_ms: Option<u64>,
    pub last_seen_ms: Option<u64>,
}

/// `phones.json`.
#[derive(Default, Serialize, Deserialize)]
struct Stored {
    phones: Vec<StoredPhone>,
    /// Ids removed one by one or by Unpair all, so a removed phone is told apart from one never
    /// paired here.
    #[serde(default)]
    removed: BTreeSet<String>,
}

#[derive(Serialize, Deserialize)]
struct StoredPhone {
    id: String,
    /// base64url.
    key: String,
    label: String,
    /// Neutral codes the label is built from; absent in files an older version wrote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device: Option<Device>,
    paired_at_ms: u64,
    moved_over_ms: Option<u64>,
    last_seen_ms: Option<u64>,
}

/// `legacy.json`: the old shared token and when it stops moving phones over (ms since 1970).
#[derive(Serialize, Deserialize)]
struct Legacy {
    token: String,
    until: u64,
}

struct Inner {
    secret: String,
    phones: Vec<PhoneEntry>,
    removed: BTreeSet<String>,
    legacy: Option<Legacy>,
    /// When `phones.json` was last written; `touch` waits `TOUCH_WRITE_EVERY` after it.
    written: Option<Instant>,
}

pub struct Phones {
    secret_file: PathBuf,
    phones_file: PathBuf,
    legacy_file: PathBuf,
    inner: Mutex<Inner>,
    /// Bumped by `remove` and `unpair_all`, so open streams of a removed phone end.
    revocations: tokio::sync::watch::Sender<u64>,
}

fn random_b64(len: usize) -> String {
    let mut bytes = vec![0u8; len];
    rand::rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn to_ms(t: SystemTime) -> u64 {
    t.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn from_ms(ms: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_millis(ms)
}

/// Write `bytes` atomically, with mode 0600 on Unix (never briefly readable by others).
pub(crate) fn write_owner_only(file: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = file.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    // Windows: the per-user app data folder is already private to the owner.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut f = opts.open(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    std::fs::rename(&tmp, file)
}

/// A file restored from a backup or left by an older build may be readable by other users:
/// tightened on every load.
fn make_owner_only(_file: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let owner_only = std::fs::Permissions::from_mode(0o600);
        if let Err(e) = std::fs::set_permissions(_file, owner_only) {
            eprintln!("could not make {} owner-only: {e}", _file.display());
        }
    }
}

/// A file's trimmed contents, or None when it is missing or empty.
fn read_nonempty(file: &Path) -> Option<String> {
    let s = std::fs::read_to_string(file).ok()?;
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

impl StoredPhone {
    fn entry(&self) -> Option<PhoneEntry> {
        let key = URL_SAFE_NO_PAD.decode(&self.key).ok()?.try_into().ok()?;
        Some(PhoneEntry {
            id: self.id.clone(),
            key,
            label: self.label.clone(),
            device: self.device.clone(),
            paired_at: from_ms(self.paired_at_ms),
            moved_over: self.moved_over_ms.map(from_ms),
            last_seen: self.last_seen_ms.map(from_ms),
        })
    }

    fn from(e: &PhoneEntry) -> StoredPhone {
        StoredPhone {
            id: e.id.clone(),
            key: URL_SAFE_NO_PAD.encode(e.key),
            label: e.label.clone(),
            device: e.device.clone(),
            paired_at_ms: to_ms(e.paired_at),
            moved_over_ms: e.moved_over.map(to_ms),
            last_seen_ms: e.last_seen.map(to_ms),
        }
    }
}

impl Phones {
    /// Loads the phones in `dir`. On the first run of this version, the old `pairing-token`
    /// moves into `legacy.json` for one year and a new pairing secret is made.
    pub fn load_or_create(dir: &Path) -> io::Result<Phones> {
        let paths = Paths::under(dir);
        let legacy = Self::load_legacy(&paths.token_file, &paths.legacy_file)?;
        let secret = match read_nonempty(&paths.secret_file) {
            Some(s) => {
                make_owner_only(&paths.secret_file);
                s
            }
            None => {
                let s = random_b64(32);
                write_owner_only(&paths.secret_file, s.as_bytes())?;
                s
            }
        };
        let stored = match std::fs::read(&paths.phones_file) {
            Ok(bytes) => {
                make_owner_only(&paths.phones_file);
                match serde_json::from_slice::<Stored>(&bytes) {
                    Ok(stored) => stored,
                    Err(e) => {
                        // Kept aside (still owner-only), never overwritten by the next write.
                        let bad = paths.phones_file.with_extension("json.bad");
                        eprintln!(
                            "could not read {}: {e}; kept as {} and starting with no phones",
                            paths.phones_file.display(),
                            bad.display()
                        );
                        std::fs::rename(&paths.phones_file, &bad)?;
                        Stored::default()
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Stored::default(),
            Err(e) => return Err(e),
        };
        Ok(Phones {
            secret_file: paths.secret_file,
            phones_file: paths.phones_file,
            legacy_file: paths.legacy_file,
            inner: Mutex::new(Inner {
                secret,
                phones: stored
                    .phones
                    .iter()
                    .filter_map(|p| {
                        let entry = p.entry();
                        if entry.is_none() {
                            eprintln!(
                                "dropped phone {} from phones.json: its key is not 32 bytes",
                                p.id
                            );
                        }
                        entry
                    })
                    .collect(),
                removed: stored.removed,
                legacy,
                written: None,
            }),
            revocations: tokio::sync::watch::Sender::new(0),
        })
    }

    /// Moves `pairing-token` aside (written before the token file goes, so a crash in between
    /// keeps it), then reads `legacy.json`, deleting it once expired.
    fn load_legacy(token_file: &Path, legacy_file: &Path) -> io::Result<Option<Legacy>> {
        if let Some(token) = read_nonempty(token_file) {
            if !legacy_file.exists() {
                let until = to_ms(SystemTime::now() + LEGACY_FOR);
                let json =
                    serde_json::to_vec(&Legacy { token, until }).map_err(io::Error::other)?;
                write_owner_only(legacy_file, &json)?;
            }
        }
        match std::fs::remove_file(token_file) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let Ok(bytes) = std::fs::read(legacy_file) else {
            return Ok(None);
        };
        make_owner_only(legacy_file);
        match serde_json::from_slice::<Legacy>(&bytes) {
            Ok(l) if l.until > to_ms(SystemTime::now()) && !l.token.is_empty() => Ok(Some(l)),
            parsed => {
                if let Err(e) = parsed {
                    eprintln!("could not read {}: {e}", legacy_file.display());
                }
                let _ = std::fs::remove_file(legacy_file);
                Ok(None)
            }
        }
    }

    /// The secret a QR code carries (after `#p=`).
    pub fn secret(&self) -> String {
        self.inner.lock().unwrap().secret.clone()
    }

    /// Constant-time comparison against the pairing secret (tests only: `/api/*` takes per-phone
    /// keys, and pairing checks a proof instead).
    #[cfg(test)]
    pub fn secret_matches(&self, candidate: &str) -> bool {
        let inner = self.inner.lock().unwrap();
        inner.secret.as_bytes().ct_eq(candidate.as_bytes()).into()
    }

    /// The old shared token, while it may still move a phone over (constant-time). Once its
    /// year is over it is forgotten and `legacy.json` deleted.
    pub fn legacy_ok(&self, token: &str) -> bool {
        let mut inner = self.inner.lock().unwrap();
        self.live_legacy(&mut inner)
            .is_some_and(|legacy| legacy.as_bytes().ct_eq(token.as_bytes()).into())
    }

    /// Whether the old token is still accepted (it exists and its year isn't over), so Settings
    /// offers Unpair all even before any phone has moved over. Never exposes the token.
    pub fn legacy_live(&self) -> bool {
        let mut inner = self.inner.lock().unwrap();
        self.live_legacy(&mut inner).is_some()
    }

    /// Whether `proof` is `HMAC(old token, phone_pub)` while the old token may still move a
    /// phone over (constant-time).
    pub fn legacy_proof_ok(&self, phone_pub: &[u8; 32], proof: &[u8]) -> bool {
        let mut inner = self.inner.lock().unwrap();
        self.live_legacy(&mut inner)
            .is_some_and(|legacy| proof_ok(legacy.as_bytes(), phone_pub, proof))
    }

    /// The key a phone proving `HMAC(secret, phone_pub)` agrees with the computer's key pair
    /// `mac`: the pairing secret is tried first, then the old token while it may still move a
    /// phone over; the one that matched is the salt. Returns the key and whether it moved over
    /// (matched the old token); None when the proof matches neither, or `phone_pub` is a
    /// low-order point. The secrets never leave this registry.
    pub fn key_by_proof(
        &self,
        phone_pub: &[u8; 32],
        proof: &[u8],
        mac: &KeyPair,
    ) -> Option<([u8; 32], bool)> {
        let mut inner = self.inner.lock().unwrap();
        let derive =
            |salt: &[u8]| derive_phone_key(&mac.secret, phone_pub, salt, phone_pub, &mac.public);
        if proof_ok(inner.secret.as_bytes(), phone_pub, proof) {
            return derive(inner.secret.as_bytes()).map(|key| (key, false));
        }
        let legacy = self.live_legacy(&mut inner)?;
        if proof_ok(legacy.as_bytes(), phone_pub, proof) {
            return derive(legacy.as_bytes()).map(|key| (key, true));
        }
        None
    }

    /// The old token while it may still move a phone over; once its year is over it is
    /// forgotten and `legacy.json` deleted.
    fn live_legacy<'a>(&self, inner: &'a mut Inner) -> Option<&'a str> {
        if inner
            .legacy
            .as_ref()
            .is_some_and(|l| l.until <= to_ms(SystemTime::now()))
        {
            inner.legacy = None;
            let _ = std::fs::remove_file(&self.legacy_file);
        }
        inner.legacy.as_ref().map(|l| l.token.as_str())
    }

    /// Adds a phone with its agreed key. `moved_over`: it paired with the old token.
    pub fn add(&self, key: [u8; 32], label: String, moved_over: bool) -> io::Result<PhoneEntry> {
        self.add_phone(key, label, None, moved_over)
    }

    /// Like [`Phones::add`], for a phone described by neutral codes: its label follows the
    /// owner's language. Stored `label` is the current rendering, for older versions.
    pub fn add_device(
        &self,
        key: [u8; 32],
        device: Device,
        moved_over: bool,
    ) -> io::Result<PhoneEntry> {
        let label = device.label_in(&crate::i18n::current());
        self.add_phone(key, label, Some(device), moved_over)
    }

    fn add_phone(
        &self,
        key: [u8; 32],
        label: String,
        device: Option<Device>,
        moved_over: bool,
    ) -> io::Result<PhoneEntry> {
        let now = SystemTime::now();
        let entry = PhoneEntry {
            id: random_b64(12),
            key,
            label,
            device,
            paired_at: now,
            moved_over: moved_over.then_some(now),
            last_seen: None,
        };
        let mut inner = self.inner.lock().unwrap();
        inner.phones.push(entry.clone());
        if let Err(e) = self.write_phones(&mut inner) {
            inner.phones.pop();
            return Err(e);
        }
        Ok(entry)
    }

    pub fn get(&self, id: &str) -> Option<PhoneEntry> {
        let inner = self.inner.lock().unwrap();
        inner.phones.iter().find(|p| p.id == id).cloned()
    }

    /// The phones in the order they paired.
    pub fn list(&self) -> Vec<PhoneView> {
        self.list_in(&crate::i18n::current())
    }

    /// [`Phones::list`] with labels in language `tag`.
    pub fn list_in(&self, tag: &str) -> Vec<PhoneView> {
        let inner = self.inner.lock().unwrap();
        inner
            .phones
            .iter()
            .map(|p| PhoneView {
                id: p.id.clone(),
                label: p.label_in(tag),
                paired_at_ms: to_ms(p.paired_at),
                moved_over_ms: p.moved_over.map(to_ms),
                last_seen_ms: p.last_seen.map(to_ms),
            })
            .collect()
    }

    /// Removes one phone and makes a new pairing secret, so the removed phone's saved link
    /// can't pair it again. A phone that moved over also takes the old token with it (its saved
    /// `?t=` link would pair it again); phones paired otherwise leave it for phones not yet moved
    /// over. Other phones keep their keys. False when `id` isn't paired.
    pub fn remove(&self, id: &str) -> io::Result<bool> {
        let inner = self.inner.lock().unwrap();
        let Some(at) = inner.phones.iter().position(|p| p.id == id) else {
            return Ok(false);
        };
        let mut phones = inner.phones.clone();
        let gone = phones.remove(at);
        let mut removed = inner.removed.clone();
        removed.insert(gone.id);
        self.save_removal(inner, phones, removed, gone.moved_over.is_some())?;
        Ok(true)
    }

    /// Unpair all: a new pairing secret, no phones, and the old token forgotten.
    pub fn unpair_all(&self) -> io::Result<()> {
        let inner = self.inner.lock().unwrap();
        let mut removed = inner.removed.clone();
        removed.extend(inner.phones.iter().map(|p| p.id.clone()));
        self.save_removal(inner, Vec::new(), removed, true)
    }

    /// Writes the phones left after a removal first, then forgets the old token (when
    /// `forget_legacy`), then makes a new secret: a phone is gone from `phones.json` before
    /// anything else changes, so a failure in between never brings it back after a restart.
    /// Memory follows what reached disk, except that the old token stops working at once even
    /// if `legacy.json` can't be deleted; open streams end once a phone is gone.
    fn save_removal(
        &self,
        mut inner: std::sync::MutexGuard<'_, Inner>,
        phones: Vec<PhoneEntry>,
        removed: BTreeSet<String>,
        forget_legacy: bool,
    ) -> io::Result<()> {
        self.write_stored(&mut inner.written, &phones, &removed)?;
        inner.phones = phones;
        inner.removed = removed;
        let forgotten = if forget_legacy {
            inner.legacy = None;
            match std::fs::remove_file(&self.legacy_file) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        } else {
            Ok(())
        };
        let rotated = self.rotate_secret(&mut inner);
        drop(inner);
        self.revocations.send_modify(|n| *n += 1);
        forgotten.and(rotated)
    }

    /// Notes that a phone was just seen. Kept in memory; `phones.json` is written at most once a
    /// minute for it.
    pub fn touch(&self, id: &str) {
        let mut inner = self.inner.lock().unwrap();
        let Some(phone) = inner.phones.iter_mut().find(|p| p.id == id) else {
            return;
        };
        phone.last_seen = Some(SystemTime::now());
        if inner
            .written
            .is_some_and(|w| w.elapsed() < TOUCH_WRITE_EVERY)
        {
            return;
        }
        if let Err(e) = self.write_phones(&mut inner) {
            eprintln!("could not save when a phone was last seen: {e}");
        }
    }

    /// Changes on every `remove` and `unpair_all`; a stream holding one ends when it changes.
    pub fn revocations(&self) -> tokio::sync::watch::Receiver<u64> {
        self.revocations.subscribe()
    }

    /// Whether `id` was paired here and then removed (one by one or by Unpair all).
    pub fn removed(&self, id: &str) -> bool {
        self.inner.lock().unwrap().removed.contains(id)
    }

    /// The old secret stops working as soon as this returns; on a write error nothing changes.
    fn rotate_secret(&self, inner: &mut Inner) -> io::Result<()> {
        let fresh = random_b64(32);
        write_owner_only(&self.secret_file, fresh.as_bytes())?;
        inner.secret = fresh;
        Ok(())
    }

    fn write_phones(&self, inner: &mut Inner) -> io::Result<()> {
        self.write_stored(&mut inner.written, &inner.phones, &inner.removed)
    }

    /// Writes `phones.json`; `written` records when, for `touch`.
    fn write_stored(
        &self,
        written: &mut Option<Instant>,
        phones: &[PhoneEntry],
        removed: &BTreeSet<String>,
    ) -> io::Result<()> {
        let stored = Stored {
            phones: phones.iter().map(StoredPhone::from).collect(),
            removed: removed.clone(),
        };
        let json = serde_json::to_vec_pretty(&stored).map_err(io::Error::other)?;
        write_owner_only(&self.phones_file, &json)?;
        *written = Some(Instant::now());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phone_crypto::proof;

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    fn ms(t: SystemTime) -> u64 {
        t.duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64
    }

    #[test]
    fn first_run_after_update_keeps_the_old_token_for_a_year() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("pairing-token"), "old\n").unwrap();
        let p = Phones::load_or_create(dir.path()).unwrap();
        assert!(p.legacy_ok("old"));
        assert!(!p.legacy_ok("olf"));
        assert!(!p.legacy_ok(""));
        assert_ne!(p.secret(), "old");
        assert!(
            !p.secret_matches("old"),
            "the old token is not the pairing secret"
        );
        assert!(!dir.path().join("pairing-token").exists());
        let legacy: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.path().join("legacy.json")).unwrap())
                .unwrap();
        assert_eq!(legacy["token"], "old");
        let until = legacy["until"].as_u64().unwrap();
        let year = ms(SystemTime::now() + 365 * DAY);
        assert!(until.abs_diff(year) < 60_000, "{until} vs {year}");
        // The year runs from the first run, not from every start.
        drop(p);
        let p = Phones::load_or_create(dir.path()).unwrap();
        assert!(p.legacy_ok("old"));
        let again: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.path().join("legacy.json")).unwrap())
                .unwrap();
        assert_eq!(again["until"].as_u64().unwrap(), until);
    }

    #[test]
    fn legacy_proof_checks_the_old_token() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("pairing-token"), "old").unwrap();
        let p = Phones::load_or_create(dir.path()).unwrap();
        let phone = [9; 32];
        assert!(p.legacy_proof_ok(&phone, &proof(b"old", &phone)));
        assert!(!p.legacy_proof_ok(&phone, &proof(b"olf", &phone)));
        assert!(!p.legacy_proof_ok(&[8; 32], &proof(b"old", &phone)));
        let secret = p.secret();
        assert!(!p.legacy_proof_ok(&phone, &proof(secret.as_bytes(), &phone)));
    }

    #[test]
    fn unpair_all_forgets_the_old_token() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("pairing-token"), "old").unwrap();
        let p = Phones::load_or_create(dir.path()).unwrap();
        p.unpair_all().unwrap();
        assert!(!p.legacy_ok("old"));
        assert!(!dir.path().join("legacy.json").exists());
        drop(p);
        let p = Phones::load_or_create(dir.path()).unwrap();
        assert!(!p.legacy_ok("old"), "not back after a restart");
    }

    #[test]
    fn removing_a_moved_over_phone_forgets_the_old_token() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("pairing-token"), "old").unwrap();
        let p = Phones::load_or_create(dir.path()).unwrap();
        let qr = p.add([1; 32], "iPhone · Safari".into(), false).unwrap();
        let moved = p.add([2; 32], "iPhone · Safari".into(), true).unwrap();
        assert!(p.remove(&qr.id).unwrap());
        assert!(p.legacy_ok("old"), "a phone paired by QR leaves it alone");
        assert!(p.remove(&moved.id).unwrap());
        assert!(!p.legacy_ok("old"));
        assert!(!dir.path().join("legacy.json").exists());
    }

    #[test]
    fn a_fresh_install_has_no_old_token() {
        let dir = tempfile::tempdir().unwrap();
        let p = Phones::load_or_create(dir.path()).unwrap();
        assert!(!p.legacy_ok(""));
        assert!(!dir.path().join("legacy.json").exists());
        assert!(p.list().is_empty());
        assert_eq!(URL_SAFE_NO_PAD.decode(p.secret()).unwrap().len(), 32);
        assert!(p.secret_matches(&p.secret()));
    }

    #[test]
    fn legacy_token_expires() {
        let dir = tempfile::tempdir().unwrap();
        let past = ms(SystemTime::now() - DAY);
        std::fs::write(
            dir.path().join("legacy.json"),
            format!(r#"{{"token":"old","until":{past}}}"#),
        )
        .unwrap();
        let p = Phones::load_or_create(dir.path()).unwrap();
        assert!(!p.legacy_ok("old"));
        assert!(
            !dir.path().join("legacy.json").exists(),
            "deleted once expired"
        );
    }

    #[test]
    fn remove_makes_a_new_secret_and_bumps_revocations() {
        let dir = tempfile::tempdir().unwrap();
        let p = Phones::load_or_create(dir.path()).unwrap();
        let a = p.add([1; 32], "iPhone · Safari".into(), false).unwrap();
        let b = p.add([2; 32], "Android · Chrome".into(), true).unwrap();
        assert_ne!(a.id, b.id);
        let old = p.secret();
        let rx = p.revocations();
        assert!(!p.remove("nope").unwrap());
        assert_eq!(p.secret(), old, "removing nobody changes nothing");
        assert!(!rx.has_changed().unwrap());
        assert!(p.remove(&a.id).unwrap());
        assert_ne!(p.secret(), old);
        assert!(!p.secret_matches(&old));
        assert!(rx.has_changed().unwrap());
        assert!(p.get(&a.id).is_none());
        assert!(p.removed(&a.id));
        assert_eq!(
            p.get(&b.id).unwrap().key,
            [2; 32],
            "other phones keep working"
        );
        assert!(!p.removed(&b.id));
        assert!(!p.removed("never-paired"));
        // The new secret and the removal outlive a restart.
        let secret = p.secret();
        drop(p);
        let p = Phones::load_or_create(dir.path()).unwrap();
        assert_eq!(p.secret(), secret);
        assert!(p.removed(&a.id));
        assert_eq!(p.list().len(), 1);
    }

    #[test]
    fn unpair_all_empties_and_rotates() {
        let dir = tempfile::tempdir().unwrap();
        let p = Phones::load_or_create(dir.path()).unwrap();
        let a = p.add([1; 32], "iPhone · Safari".into(), false).unwrap();
        let old = p.secret();
        let rx = p.revocations();
        p.unpair_all().unwrap();
        assert!(rx.has_changed().unwrap());
        assert_ne!(p.secret(), old);
        assert!(p.list().is_empty());
        assert!(p.get(&a.id).is_none());
        assert!(p.removed(&a.id));
        drop(p);
        let p = Phones::load_or_create(dir.path()).unwrap();
        assert!(p.list().is_empty());
        assert!(!p.secret_matches(&old));
    }

    #[cfg(unix)]
    #[test]
    fn files_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("pairing-token"), "old").unwrap();
        let p = Phones::load_or_create(dir.path()).unwrap();
        p.add([1; 32], "iPhone · Safari".into(), false).unwrap();
        let mode = |name: &str| {
            std::fs::metadata(dir.path().join(name))
                .unwrap()
                .permissions()
                .mode()
                & 0o777
        };
        for name in ["pairing-secret", "legacy.json", "phones.json"] {
            assert_eq!(mode(name), 0o600, "{name}");
        }
        p.unpair_all().unwrap();
        for name in ["pairing-secret", "phones.json"] {
            assert_eq!(mode(name), 0o600, "{name}");
        }
        // A file restored from a backup may be readable by others: tightened on load.
        let until = ms(SystemTime::now() + DAY);
        std::fs::write(
            dir.path().join("legacy.json"),
            format!(r#"{{"token":"old","until":{until}}}"#),
        )
        .unwrap();
        let loose = std::fs::Permissions::from_mode(0o644);
        for name in ["pairing-secret", "legacy.json", "phones.json"] {
            std::fs::set_permissions(dir.path().join(name), loose.clone()).unwrap();
        }
        drop(p);
        Phones::load_or_create(dir.path()).unwrap();
        for name in ["pairing-secret", "legacy.json", "phones.json"] {
            assert_eq!(mode(name), 0o600, "{name}");
        }
    }

    #[test]
    fn phones_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let p = Phones::load_or_create(dir.path()).unwrap();
        let a = p.add([7; 32], "iPhone · Safari".into(), false).unwrap();
        // Saved with the next write (`touch` alone waits a minute after the last one).
        p.touch(&a.id);
        let b = p.add([9; 32], "Android · Chrome".into(), true).unwrap();
        assert!(a.moved_over.is_none() && a.last_seen.is_none());
        assert!(b.moved_over.is_some());
        let secret = p.secret();
        let listed = p.list();
        drop(p);
        let p = Phones::load_or_create(dir.path()).unwrap();
        assert_eq!(p.secret(), secret);
        assert_eq!(p.list(), listed);
        let got = p.get(&b.id).unwrap();
        assert_eq!(got.key, [9; 32]);
        assert_eq!(got.label, "Android · Chrome");
        assert_eq!(ms(got.paired_at), ms(b.paired_at));
        assert_eq!(got.moved_over.map(ms), b.moved_over.map(ms));
        assert_eq!(listed[0].id, a.id);
        assert!(listed[0].last_seen_ms.is_some());
        assert_eq!(listed[1].moved_over_ms, b.moved_over.map(ms));
    }

    #[test]
    fn touch_writes_at_most_once_a_minute() {
        let dir = tempfile::tempdir().unwrap();
        let p = Phones::load_or_create(dir.path()).unwrap();
        let a = p.add([1; 32], "iPhone · Safari".into(), false).unwrap();
        let file = dir.path().join("phones.json");
        p.touch(&a.id);
        let first = p.list()[0].last_seen_ms.unwrap();
        let written = std::fs::read(&file).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        p.touch(&a.id);
        assert!(p.list()[0].last_seen_ms.unwrap() > first, "kept in memory");
        assert_eq!(std::fs::read(&file).unwrap(), written, "not written again");
        p.touch("unknown");
        assert_eq!(p.list().len(), 1);
    }

    #[test]
    fn a_corrupt_phones_file_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("phones.json");
        std::fs::write(&file, "{not json").unwrap();
        let p = Phones::load_or_create(dir.path()).unwrap();
        assert!(p.list().is_empty());
        let bad = dir.path().join("phones.json.bad");
        assert_eq!(std::fs::read_to_string(&bad).unwrap(), "{not json");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&bad).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "{mode:o}");
        }
        // Later writes leave the kept copy alone.
        let a = p.add([1; 32], "iPhone · Safari".into(), false).unwrap();
        p.touch(&a.id);
        assert_eq!(std::fs::read_to_string(&bad).unwrap(), "{not json");
        assert_eq!(p.list().len(), 1);
    }

    /// A directory where `pairing-secret` was makes every later secret write fail.
    fn break_secret_file(dir: &Path) {
        let f = dir.join("pairing-secret");
        std::fs::remove_file(&f).unwrap();
        std::fs::create_dir(&f).unwrap();
        std::fs::write(f.join("x"), "").unwrap();
    }

    fn on_disk(dir: &Path) -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(dir.join("phones.json")).unwrap()).unwrap()
    }

    #[test]
    fn a_removal_reaches_disk_before_the_secret_changes() {
        let dir = tempfile::tempdir().unwrap();
        let p = Phones::load_or_create(dir.path()).unwrap();
        let a = p.add([1; 32], "iPhone · Safari".into(), false).unwrap();
        let b = p.add([2; 32], "Android · Chrome".into(), false).unwrap();
        let secret = p.secret();
        let rx = p.revocations();
        break_secret_file(dir.path());
        assert!(
            p.remove(&a.id).is_err(),
            "the failed secret write is reported"
        );
        // The removal stands, in memory and on disk; the phone's streams end.
        assert!(p.get(&a.id).is_none());
        assert!(p.removed(&a.id));
        assert!(rx.has_changed().unwrap());
        let stored = on_disk(dir.path());
        assert_eq!(stored["phones"].as_array().unwrap().len(), 1);
        assert_eq!(stored["phones"][0]["id"], b.id.as_str());
        assert!(stored["removed"]
            .as_array()
            .unwrap()
            .contains(&a.id.as_str().into()));
        // The secret on record is the one still in use.
        assert_eq!(p.secret(), secret);

        assert!(p.unpair_all().is_err());
        assert!(p.list().is_empty());
        assert!(p.removed(&b.id));
        assert_eq!(on_disk(dir.path())["phones"].as_array().unwrap().len(), 0);
        assert_eq!(p.secret(), secret);
    }

    #[test]
    fn stored_keys_are_not_printed() {
        let dir = tempfile::tempdir().unwrap();
        let p = Phones::load_or_create(dir.path()).unwrap();
        let a = p.add([0xAB; 32], "iPhone · Safari".into(), false).unwrap();
        let printed = format!("{a:?}");
        assert!(printed.contains("iPhone · Safari"));
        // `[171, 171, …]` is how a derived Debug would print the key.
        assert!(!printed.contains("171, 171"), "{printed}");
    }

    const UA: &str = "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Mobile/15E148 Safari/537.36";

    #[test]
    fn a_phones_label_follows_the_language_and_no_user_agent_is_stored() {
        let dir = tempfile::tempdir().unwrap();
        let p = Phones::load_or_create(dir.path()).unwrap();
        p.add_device([3; 32], Device::from_request(UA, None), false)
            .unwrap();
        assert_eq!(p.list_in("en")[0].label, "Android phone \u{b7} Chrome");
        assert_eq!(p.list_in("sv")[0].label, "Android-telefon \u{b7} Chrome");
        let raw = std::fs::read_to_string(dir.path().join("phones.json")).unwrap();
        assert!(
            !raw.contains("Mobile/15E148") && !raw.contains("Pixel"),
            "{raw}"
        );
        drop(p);
        let p = Phones::load_or_create(dir.path()).unwrap();
        assert_eq!(p.list_in("sv")[0].label, "Android-telefon \u{b7} Chrome");
    }

    #[test]
    fn a_phone_stored_without_a_device_keeps_its_label() {
        let dir = tempfile::tempdir().unwrap();
        let p = Phones::load_or_create(dir.path()).unwrap();
        let a = p.add([4; 32], "Old Label".into(), false).unwrap();
        drop(p);
        // The previous version's file: no `device` field at all.
        let mut json = on_disk(dir.path());
        assert!(json["phones"][0].get("device").is_none());
        json["phones"][0]["label"] = "Android phone \u{b7} Chrome".into();
        std::fs::write(dir.path().join("phones.json"), json.to_string()).unwrap();
        let p = Phones::load_or_create(dir.path()).unwrap();
        assert_eq!(p.get(&a.id).unwrap().device, None);
        assert_eq!(p.list_in("sv")[0].label, "Android phone \u{b7} Chrome");
    }

    #[test]
    fn legacy_live_ends_at_until() {
        let dir = tempfile::tempdir().unwrap();
        let write = |until: SystemTime| {
            std::fs::write(
                dir.path().join("legacy.json"),
                format!(r#"{{"token":"old","until":{}}}"#, ms(until)),
            )
            .unwrap();
        };
        write(SystemTime::now() + DAY);
        let p = Phones::load_or_create(dir.path()).unwrap();
        assert!(p.legacy_live());
        // Time passes: the stored end is now behind us.
        p.inner.lock().unwrap().legacy.as_mut().unwrap().until = ms(SystemTime::now() - DAY);
        assert!(!p.legacy_live());
        assert!(!dir.path().join("legacy.json").exists());
    }
}
