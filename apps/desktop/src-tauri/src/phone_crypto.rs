//! Phone keys and encrypted phone traffic: the computer-side primitives.
//!
//! Each phone agrees a key with the computer over X25519, derived with HKDF-SHA256; requests,
//! replies and upload pieces are sealed with XChaCha20-Poly1305 under it. The phone page
//! (`crypto.ts`) does the same with @noble; `tests/fixtures/phone-crypto-vectors.json` keeps the
//! two byte for byte in step.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use rand::Rng;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use x25519_dalek::{PublicKey, StaticSecret};

type HmacSha256 = Hmac<Sha256>;

const KEY_INFO: &[u8] = b"snaptocursor phone key v1";
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;
const ENVELOPE_VERSION: u8 = 1;

/// An X25519 key pair. The secret is the raw 32 bytes, so it can be stored.
#[derive(Clone)]
pub struct KeyPair {
    pub secret: [u8; 32],
    pub public: [u8; 32],
}

impl KeyPair {
    pub fn generate() -> KeyPair {
        let mut secret = [0u8; 32];
        rand::rng().fill_bytes(&mut secret);
        KeyPair::from_secret(secret)
    }

    /// The key pair of a stored secret.
    pub fn from_secret(secret: [u8; 32]) -> KeyPair {
        let public = PublicKey::from(&StaticSecret::from(secret)).to_bytes();
        KeyPair { secret, public }
    }
}

/// The phone key both sides derive: HKDF-SHA256 over the X25519 shared secret, with the
/// pairing secret (or old token, or nothing for Ask to pair) as salt, bound to both public keys.
/// None when `their_pub` is a low-order point (the shared secret would be all zeros).
pub fn derive_phone_key(
    own: &[u8; 32],
    their_pub: &[u8; 32],
    salt: &[u8],
    phone_pub: &[u8; 32],
    mac_pub: &[u8; 32],
) -> Option<[u8; 32]> {
    let shared = StaticSecret::from(*own).diffie_hellman(&PublicKey::from(*their_pub));
    if !shared.was_contributory() {
        return None;
    }
    // An empty salt is HKDF's default: HashLen zero bytes.
    let salt = (!salt.is_empty()).then_some(salt);
    let mut key = [0u8; 32];
    Hkdf::<Sha256>::new(salt, shared.as_bytes())
        .expand_multi_info(&[KEY_INFO, phone_pub, mac_pub], &mut key)
        .expect("32 bytes is a valid HKDF-SHA256 length");
    Some(key)
}

fn hmac(key: &[u8], msg: &[u8]) -> HmacSha256 {
    let mut m = <HmacSha256 as Mac>::new_from_slice(key).expect("HMAC takes a key of any length");
    m.update(msg);
    m
}

/// Proof that a phone knows the pairing secret: HMAC-SHA256(secret, phone_pub).
pub fn proof(secret: &[u8], phone_pub: &[u8; 32]) -> [u8; 32] {
    hmac(secret, phone_pub).finalize().into_bytes().into()
}

/// Checks a proof in constant time.
pub fn proof_ok(secret: &[u8], phone_pub: &[u8; 32], proof: &[u8]) -> bool {
    hmac(secret, phone_pub).verify_slice(proof).is_ok()
}

/// HMAC-SHA256 under a phone key.
pub fn mac(key: &[u8; 32], msg: &[u8]) -> [u8; 32] {
    hmac(key, msg).finalize().into_bytes().into()
}

/// The authenticated data of a request or reply: its parts joined with `\n`.
pub fn aad(parts: &[&str]) -> Vec<u8> {
    parts.join("\n").into_bytes()
}

/// A sealed JSON body: version, nonce and ciphertext with its tag, base64url without padding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope {
    pub v: u8,
    pub n: String,
    pub c: String,
}

impl Envelope {
    fn from_raw(sealed: &[u8]) -> Envelope {
        let (nonce, ciphertext) = sealed.split_at(NONCE_LEN);
        Envelope {
            v: ENVELOPE_VERSION,
            n: URL_SAFE_NO_PAD.encode(nonce),
            c: URL_SAFE_NO_PAD.encode(ciphertext),
        }
    }
}

pub fn seal(key: &[u8; 32], aad: &[u8], plain: &[u8]) -> Envelope {
    Envelope::from_raw(&seal_raw(key, aad, plain))
}

pub fn open(key: &[u8; 32], aad: &[u8], env: &Envelope) -> Option<Vec<u8>> {
    if env.v != ENVELOPE_VERSION {
        return None;
    }
    let nonce = URL_SAFE_NO_PAD.decode(&env.n).ok()?;
    if nonce.len() != NONCE_LEN {
        return None;
    }
    let mut raw = nonce;
    raw.extend(URL_SAFE_NO_PAD.decode(&env.c).ok()?);
    open_raw(key, aad, &raw)
}

/// Seals with a random nonce: nonce ‖ ciphertext ‖ tag (the form upload pieces travel in).
pub fn seal_raw(key: &[u8; 32], aad: &[u8], plain: &[u8]) -> Vec<u8> {
    let mut nonce = [0u8; NONCE_LEN];
    rand::rng().fill_bytes(&mut nonce);
    seal_with_nonce(key, &nonce, aad, plain)
}

fn seal_with_nonce(key: &[u8; 32], nonce: &[u8; NONCE_LEN], aad: &[u8], plain: &[u8]) -> Vec<u8> {
    let ciphertext = XChaCha20Poly1305::new(key.into())
        .encrypt(XNonce::from_slice(nonce), Payload { msg: plain, aad })
        .expect("XChaCha20-Poly1305 seals any message under 256 GiB");
    let mut out = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    out.extend_from_slice(nonce);
    out.extend(ciphertext);
    out
}

/// Opens nonce ‖ ciphertext ‖ tag; None if it is too short or anything was changed.
pub fn open_raw(key: &[u8; 32], aad: &[u8], bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() < NONCE_LEN + TAG_LEN {
        return None;
    }
    let (nonce, ciphertext) = bytes.split_at(NONCE_LEN);
    XChaCha20Poly1305::new(key.into())
        .decrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(byte: u8) -> [u8; 32] {
        [byte; 32]
    }

    #[test]
    fn seal_then_open_round_trips() {
        let key = k(7);
        let a = aad(&["PUT", "/api/delivery"]);
        let env = seal(&key, &a, b"hello");
        assert_eq!(env.v, 1);
        assert_eq!(open(&key, &a, &env).as_deref(), Some(&b"hello"[..]));
        let raw = seal_raw(&key, &a, b"piece");
        assert_eq!(raw.len(), 24 + 5 + 16);
        assert_eq!(open_raw(&key, &a, &raw).as_deref(), Some(&b"piece"[..]));
    }

    #[test]
    fn open_refuses_other_aad() {
        let key = k(7);
        let env = seal(&key, &aad(&["GET", "/api/delivery"]), b"x");
        assert_eq!(open(&key, &aad(&["PUT", "/api/delivery"]), &env), None);
        let raw = seal_raw(&key, &aad(&["GET", "/api/delivery"]), b"x");
        assert_eq!(open_raw(&key, &aad(&["PUT", "/api/delivery"]), &raw), None);
    }

    #[test]
    fn open_refuses_another_key() {
        let env = seal(&k(7), b"", b"x");
        assert_eq!(open(&k(8), b"", &env), None);
    }

    #[test]
    fn open_refuses_a_flipped_bit() {
        let key = k(7);
        let mut raw = seal_raw(&key, b"", b"hello");
        for i in [0, 24, raw.len() - 1] {
            raw[i] ^= 1;
            assert_eq!(open_raw(&key, b"", &raw), None, "byte {i}");
            raw[i] ^= 1;
        }
        assert!(open_raw(&key, b"", &raw).is_some());
    }

    #[test]
    fn open_refuses_malformed_input() {
        let key = k(7);
        assert_eq!(open_raw(&key, b"", &[0u8; 39]), None);
        let env = seal(&key, b"", b"x");
        let bad_version = Envelope {
            v: 2,
            ..env.clone()
        };
        assert_eq!(open(&key, b"", &bad_version), None);
        let short_nonce = Envelope {
            n: "AAAA".into(),
            ..env.clone()
        };
        assert_eq!(open(&key, b"", &short_nonce), None);
        let not_base64 = Envelope {
            c: "!!".into(),
            ..env
        };
        assert_eq!(open(&key, b"", &not_base64), None);
    }

    #[test]
    fn envelope_is_base64url_without_padding() {
        let env = seal(&k(7), b"", &[0xfb; 10]);
        let json = serde_json::to_value(&env).unwrap();
        for field in ["n", "c"] {
            let s = json[field].as_str().unwrap();
            assert!(!s.contains(['=', '+', '/']), "{field}: {s}");
        }
        assert_eq!(URL_SAFE_NO_PAD.decode(&env.n).unwrap().len(), 24);
    }

    #[test]
    fn both_sides_derive_the_same_key() {
        let phone = KeyPair::generate();
        let mac = KeyPair::generate();
        assert_ne!(phone.secret, mac.secret);
        let salt = b"pairing secret";
        let on_phone =
            derive_phone_key(&phone.secret, &mac.public, salt, &phone.public, &mac.public);
        let on_mac = derive_phone_key(&mac.secret, &phone.public, salt, &phone.public, &mac.public);
        assert!(on_phone.is_some());
        assert_eq!(on_phone, on_mac);
        let other_salt =
            derive_phone_key(&mac.secret, &phone.public, b"", &phone.public, &mac.public);
        assert_ne!(other_salt, on_mac);
    }

    #[test]
    fn all_zero_public_key_is_refused() {
        let a = KeyPair::generate();
        assert_eq!(
            derive_phone_key(&a.secret, &[0; 32], b"", &a.public, &[0; 32]),
            None
        );
        // A low-order point other than zero (u = 1) is refused too.
        let mut one = [0u8; 32];
        one[0] = 1;
        assert_eq!(
            derive_phone_key(&a.secret, &one, b"", &a.public, &one),
            None
        );
    }

    #[test]
    fn proof_ok_is_false_for_another_key() {
        let phone = KeyPair::generate();
        let p = proof(b"secret", &phone.public);
        assert!(proof_ok(b"secret", &phone.public, &p));
        assert!(!proof_ok(b"other secret", &phone.public, &p));
        assert!(!proof_ok(b"secret", &KeyPair::generate().public, &p));
        assert!(!proof_ok(b"secret", &phone.public, &p[..31]));
    }

    #[test]
    fn aad_joins_parts_with_newlines() {
        assert_eq!(
            aad(&["PUT", "/api/delivery", "123"]),
            b"PUT\n/api/delivery\n123"
        );
        assert_eq!(aad(&[]), b"");
    }

    // ---- Shared test vectors (the phone page's crypto.ts must reproduce these exactly) ----

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn pattern(len: usize, start: u8, step: u8) -> Vec<u8> {
        (0..len)
            .map(|i| start.wrapping_add((i as u8).wrapping_mul(step)))
            .collect()
    }

    fn array(v: Vec<u8>) -> [u8; 32] {
        v.try_into().unwrap()
    }

    fn vector(
        name: &str,
        salt: &[u8],
        aad_parts: &[&str],
        plaintext: &[u8],
        seed: u8,
    ) -> serde_json::Value {
        let phone_secret = array(pattern(32, seed, 3));
        let mac_secret = array(pattern(32, seed.wrapping_add(0x80), 5));
        let phone = KeyPair::from_secret(phone_secret);
        let mac = KeyPair::from_secret(mac_secret);
        let key =
            derive_phone_key(&mac.secret, &phone.public, salt, &phone.public, &mac.public).unwrap();
        let on_phone =
            derive_phone_key(&phone.secret, &mac.public, salt, &phone.public, &mac.public);
        assert_eq!(on_phone, Some(key));
        let a = aad(aad_parts);
        let nonce: [u8; 24] = pattern(24, seed.wrapping_add(0x40), 7).try_into().unwrap();
        let sealed = seal_with_nonce(&key, &nonce, &a, plaintext);
        assert_eq!(open_raw(&key, &a, &sealed).as_deref(), Some(plaintext));
        let envelope = Envelope::from_raw(&sealed);
        serde_json::json!({
            "name": name,
            "inputs": {
                "phone_secret": hex(&phone.secret),
                "phone_pub": hex(&phone.public),
                "mac_secret": hex(&mac.secret),
                "mac_pub": hex(&mac.public),
                "salt": hex(salt),
                "aad_parts": aad_parts,
                "plaintext": hex(plaintext),
                "nonce": hex(&nonce),
            },
            "outputs": {
                "aad": hex(&a),
                "key": hex(&key),
                "proof": hex(&proof(salt, &phone.public)),
                "mac_of_plaintext": hex(&super::mac(&key, plaintext)),
                "sealed": hex(&sealed),
                "envelope": envelope,
            },
        })
    }

    #[test]
    fn vectors_match_the_fixture() {
        let long: Vec<u8> = pattern(1000, 0, 7);
        let vectors = serde_json::json!({
            "about": "SnapToCursor phone crypto test vectors. Byte fields are lowercase hex; \
                envelope n and c are base64url without padding. key = HKDF-SHA256(ikm = \
                X25519(shared), salt, info = \"snaptocursor phone key v1\" || phone_pub || \
                mac_pub), 32 bytes (empty salt = HKDF's default zero salt). proof = \
                HMAC-SHA256(key = salt bytes, msg = phone_pub). mac_of_plaintext = \
                HMAC-SHA256(key, plaintext). aad = aad_parts joined with \"\\n\". sealed = \
                nonce || XChaCha20-Poly1305 ciphertext || tag; envelope = {v: 1, n: nonce, c: \
                ciphertext || tag}. Written by `UPDATE_VECTORS=1 cargo test --lib phone_crypto`.",
            "vectors": [
                vector(
                    "pairing secret salt",
                    &pattern(32, 0xa0, 1),
                    &["PUT", "/api/delivery", "1765500000", "bm9uY2U"],
                    b"{\"text\":\"hello\"}",
                    0x01,
                ),
                vector("ask to pair (empty salt)", b"", &["GET", "/api/delivery"], b"x", 0x31),
                vector(
                    "long plaintext",
                    &pattern(43, 0x50, 9),
                    &["PUT", "/api/uploads/abc/pieces/0"],
                    &long,
                    0x61,
                ),
                vector("empty plaintext and aad", &pattern(32, 0x10, 2), &[], b"", 0x91),
            ],
        });
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/phone-crypto-vectors.json");
        if std::env::var_os("UPDATE_VECTORS").is_some() {
            let text = serde_json::to_string_pretty(&vectors).unwrap() + "\n";
            std::fs::write(&path, text).unwrap();
        }
        let committed: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            committed, vectors,
            "run with UPDATE_VECTORS=1 to rewrite {path:?}"
        );
    }
}
