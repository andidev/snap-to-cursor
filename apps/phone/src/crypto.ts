// Phone keys and encrypted phone traffic: the phone page's side. It agrees byte for byte with the
// computer's `phone_crypto.rs`; `apps/desktop/src-tauri/tests/fixtures/phone-crypto-vectors.json`
// keeps the two in step. The page runs on plain HTTP, so there is no crypto.subtle: @noble only,
// with randomness from crypto.getRandomValues.
import { xchacha20poly1305 } from "@noble/ciphers/chacha.js";
import { x25519 } from "@noble/curves/ed25519.js";
import { hkdf } from "@noble/hashes/hkdf.js";
import { hmac } from "@noble/hashes/hmac.js";
import { sha256 } from "@noble/hashes/sha2.js";

const KEY_INFO = new TextEncoder().encode("snaptocursor phone key v1");
const NONCE_LEN = 24;
const TAG_LEN = 16;
const ENVELOPE_VERSION = 1;

/** A sealed JSON body: version, nonce and ciphertext with its tag, base64url without padding. */
export interface Envelope {
  v: number;
  n: string;
  c: string;
}

export interface KeyPair {
  secret: Uint8Array;
  public: Uint8Array;
}

function randomBytes(n: number): Uint8Array {
  return crypto.getRandomValues(new Uint8Array(n));
}

export function generateKeyPair(): KeyPair {
  const secret = randomBytes(32);
  return { secret, public: x25519.getPublicKey(secret) };
}

/**
 * The phone key both sides derive: HKDF-SHA256 over the X25519 shared secret, with the pairing
 * secret (or old token, or nothing for Ask to pair) as salt, bound to both public keys.
 * Null when `theirPub` is a low-order point (the shared secret would be all zeros).
 */
export function derivePhoneKey(
  own: Uint8Array,
  theirPub: Uint8Array,
  salt: Uint8Array,
  phonePub: Uint8Array,
  macPub: Uint8Array,
): Uint8Array | null {
  let shared: Uint8Array;
  try {
    shared = x25519.getSharedSecret(own, theirPub);
  } catch {
    return null;
  }
  if (shared.every((b) => b === 0)) return null;
  const info = new Uint8Array(KEY_INFO.length + phonePub.length + macPub.length);
  info.set(KEY_INFO, 0);
  info.set(phonePub, KEY_INFO.length);
  info.set(macPub, KEY_INFO.length + phonePub.length);
  // An empty salt is HKDF's default: HashLen zero bytes.
  return hkdf(sha256, shared, salt.length ? salt : undefined, info, 32);
}

/** Proof that a phone knows the pairing secret: HMAC-SHA256(secret, phonePub). */
export function proof(secret: Uint8Array, phonePub: Uint8Array): Uint8Array {
  return hmac(sha256, secret, phonePub);
}

/** HMAC-SHA256 under a phone key. */
export function mac(key: Uint8Array, msg: Uint8Array): Uint8Array {
  return hmac(sha256, key, msg);
}

/** The authenticated data of a request or reply: its parts joined with `\n`. */
export function aad(parts: string[]): Uint8Array {
  return new TextEncoder().encode(parts.join("\n"));
}

export function b64u(bytes: Uint8Array): string {
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) {
    s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  }
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

/** Decodes base64url without padding; throws on anything else. */
export function unb64u(s: string): Uint8Array {
  if (!/^[A-Za-z0-9_-]*$/.test(s) || s.length % 4 === 1) throw new Error("bad base64url");
  const bin = atob(s.replace(/-/g, "+").replace(/_/g, "/"));
  return Uint8Array.from(bin, (c) => c.charCodeAt(0));
}

/** Seals with a random nonce: nonce ‖ ciphertext ‖ tag (the form upload pieces travel in). */
export function sealRaw(key: Uint8Array, aadBytes: Uint8Array, plain: Uint8Array): Uint8Array {
  return _sealWithNonce(key, randomBytes(NONCE_LEN), aadBytes, plain);
}

/** Test-only: seals with a given nonce, to reproduce the shared vectors. Never call with a reused nonce. */
export function _sealWithNonce(
  key: Uint8Array,
  nonce: Uint8Array,
  aadBytes: Uint8Array,
  plain: Uint8Array,
): Uint8Array {
  const ciphertext = xchacha20poly1305(key, nonce, aadBytes).encrypt(plain);
  const out = new Uint8Array(NONCE_LEN + ciphertext.length);
  out.set(nonce, 0);
  out.set(ciphertext, NONCE_LEN);
  return out;
}

/** Opens nonce ‖ ciphertext ‖ tag; null if it is too short or anything was changed. */
export function openRaw(key: Uint8Array, aadBytes: Uint8Array, bytes: Uint8Array): Uint8Array | null {
  if (bytes.length < NONCE_LEN + TAG_LEN) return null;
  try {
    return xchacha20poly1305(key, bytes.slice(0, NONCE_LEN), aadBytes).decrypt(bytes.slice(NONCE_LEN));
  } catch {
    return null;
  }
}

export function seal(key: Uint8Array, aadBytes: Uint8Array, plain: Uint8Array): Envelope {
  const sealed = sealRaw(key, aadBytes, plain);
  return {
    v: ENVELOPE_VERSION,
    n: b64u(sealed.subarray(0, NONCE_LEN)),
    c: b64u(sealed.subarray(NONCE_LEN)),
  };
}

export function open(key: Uint8Array, aadBytes: Uint8Array, env: Envelope): Uint8Array | null {
  if (env.v !== ENVELOPE_VERSION) return null;
  try {
    const nonce = unb64u(env.n);
    if (nonce.length !== NONCE_LEN) return null;
    const ciphertext = unb64u(env.c);
    const raw = new Uint8Array(nonce.length + ciphertext.length);
    raw.set(nonce, 0);
    raw.set(ciphertext, nonce.length);
    return openRaw(key, aadBytes, raw);
  } catch {
    return null;
  }
}
