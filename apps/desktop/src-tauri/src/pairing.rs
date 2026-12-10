//! Pairing token: persisted, revocable, and the pairing URLs shown to the user.

use std::io;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::Rng;
use subtle::ConstantTimeEq;

pub struct Pairing {
    file: PathBuf,
    token: Mutex<String>,
    /// Bumped on every revoke so open streams authorised by the old token can end.
    revocations: tokio::sync::watch::Sender<u64>,
}

fn generate() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Write the token atomically, with mode 0600 on macOS (never briefly world-readable).
fn persist(file: &Path, token: &str) -> io::Result<()> {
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
    f.write_all(token.as_bytes())?;
    f.sync_all()?;
    std::fs::rename(&tmp, file)
}

impl Pairing {
    pub fn load_or_create(token_file: &Path) -> io::Result<Pairing> {
        let existing = std::fs::read_to_string(token_file)
            .ok()
            .map(|s| s.trim().to_string());
        let token = match existing {
            Some(t) if !t.is_empty() => {
                // `persist` writes 0600, but a file restored from a backup or left by an older
                // build may be readable by other users: tighten it on every load.
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let owner_only = std::fs::Permissions::from_mode(0o600);
                    if let Err(e) = std::fs::set_permissions(token_file, owner_only) {
                        eprintln!("could not make {} owner-only: {e}", token_file.display());
                    }
                }
                t
            }
            _ => {
                let t = generate();
                persist(token_file, &t)?;
                t
            }
        };
        Ok(Pairing {
            file: token_file.to_path_buf(),
            token: Mutex::new(token),
            revocations: tokio::sync::watch::Sender::new(0),
        })
    }

    pub fn token(&self) -> String {
        self.token.lock().unwrap().clone()
    }

    /// Replace the token; the old one stops working immediately and open streams are told to end.
    pub fn revoke(&self) -> io::Result<String> {
        let mut guard = self.token.lock().unwrap();
        let fresh = generate();
        persist(&self.file, &fresh)?;
        *guard = fresh.clone();
        drop(guard);
        self.revocations.send_modify(|n| *n += 1);
        Ok(fresh)
    }

    /// Changes on every revoke; a stream holding one ends when it changes.
    pub fn revocations(&self) -> tokio::sync::watch::Receiver<u64> {
        self.revocations.subscribe()
    }

    /// Constant-time comparison against the current token.
    pub fn matches(&self, candidate: &str) -> bool {
        let current = self.token.lock().unwrap();
        current.as_bytes().ct_eq(candidate.as_bytes()).into()
    }
}

/// `.local` URL first, then the IP URL.
pub fn pairing_urls(
    host_local: Option<&str>,
    ip: Option<IpAddr>,
    port: u16,
    token: &str,
) -> Vec<String> {
    let mut urls = Vec::new();
    if let Some(h) = host_local {
        urls.push(format!("http://{h}.local:{port}/?t={token}"));
    }
    if let Some(ip) = ip {
        urls.push(format!("http://{ip}:{port}/?t={token}"));
    }
    urls
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn token_persists_across_loads() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("sub/pairing-token");
        let a = Pairing::load_or_create(&f).unwrap().token();
        let b = Pairing::load_or_create(&f).unwrap().token();
        assert_eq!(a, b);
        assert_eq!(URL_SAFE_NO_PAD.decode(&a).unwrap().len(), 32);
    }

    #[cfg(unix)]
    #[test]
    fn existing_token_file_is_made_owner_only() {
        // A file restored from a backup or written by an older build may be world-readable.
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("pairing-token");
        std::fs::write(&f, "abc").unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
        let p = Pairing::load_or_create(&f).unwrap();
        assert_eq!(p.token(), "abc");
        let mode = std::fs::metadata(&f).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{mode:o}");
    }

    #[test]
    fn revoke_changes_token_and_persists() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("pairing-token");
        let p = Pairing::load_or_create(&f).unwrap();
        let old = p.token();
        let new = p.revoke().unwrap();
        assert_ne!(old, new);
        assert_eq!(p.token(), new);
        assert!(!p.matches(&old));
        assert!(p.matches(&new));
        assert_eq!(Pairing::load_or_create(&f).unwrap().token(), new);
    }

    #[test]
    fn revoke_notifies_subscribers() {
        let dir = tempfile::tempdir().unwrap();
        let p = Pairing::load_or_create(&dir.path().join("pairing-token")).unwrap();
        let rx = p.revocations();
        assert!(!rx.has_changed().unwrap());
        p.revoke().unwrap();
        assert!(rx.has_changed().unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn token_file_is_0600() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("pairing-token");
        let p = Pairing::load_or_create(&f).unwrap();
        assert_eq!(
            std::fs::metadata(&f).unwrap().permissions().mode() & 0o777,
            0o600
        );
        p.revoke().unwrap();
        assert_eq!(
            std::fs::metadata(&f).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn pairing_urls_prefers_local_then_ip() {
        let urls = pairing_urls(
            Some("Mac"),
            Some("192.168.1.5".parse().unwrap()),
            47800,
            "abc",
        );
        assert_eq!(
            urls,
            vec![
                "http://Mac.local:47800/?t=abc",
                "http://192.168.1.5:47800/?t=abc"
            ]
        );
        assert!(pairing_urls(None, None, 1, "x").is_empty());
    }
}
