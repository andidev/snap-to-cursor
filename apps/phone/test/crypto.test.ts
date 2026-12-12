import { describe, expect, it } from "vitest";
import vectors from "../../desktop/src-tauri/tests/fixtures/phone-crypto-vectors.json";
import {
  _sealWithNonce,
  aad,
  b64u,
  derivePhoneKey,
  generateKeyPair,
  mac,
  open,
  openRaw,
  proof,
  seal,
  sealRaw,
  unb64u,
} from "../src/crypto";

const hex = (s: string) => Uint8Array.from(s.match(/../g) ?? [], (b) => parseInt(b, 16));
const toHex = (b: Uint8Array) => Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");
const utf8 = (s: string) => new TextEncoder().encode(s);

describe("matches the Rust vectors", () => {
  for (const v of vectors.vectors) {
    it(v.name, () => {
      const { inputs: i, outputs: o } = v;
      const phoneSecret = hex(i.phone_secret);
      const macSecret = hex(i.mac_secret);
      const phonePub = hex(i.phone_pub);
      const macPub = hex(i.mac_pub);
      const salt = hex(i.salt);

      // Both sides derive the same key.
      const key = derivePhoneKey(phoneSecret, macPub, salt, phonePub, macPub);
      expect(key && toHex(key)).toBe(o.key);
      const other = derivePhoneKey(macSecret, phonePub, salt, phonePub, macPub);
      expect(other && toHex(other)).toBe(o.key);

      expect(toHex(proof(salt, phonePub))).toBe(o.proof);
      const plain = hex(i.plaintext);
      expect(toHex(mac(key!, plain))).toBe(o.mac_of_plaintext);
      const a = aad(i.aad_parts);
      expect(toHex(a)).toBe(o.aad);

      const sealed = _sealWithNonce(key!, hex(i.nonce), a, plain);
      expect(toHex(sealed)).toBe(o.sealed);
      expect(toHex(openRaw(key!, a, hex(o.sealed))!)).toBe(i.plaintext);

      const env = open(key!, a, o.envelope);
      expect(env && toHex(env)).toBe(i.plaintext);
      expect(b64u(sealed.slice(0, 24))).toBe(o.envelope.n);
      expect(b64u(sealed.slice(24))).toBe(o.envelope.c);
    });
  }
});

describe("crypto round trips and refusals", () => {
  const key = new Uint8Array(32).fill(7);
  const a = aad(["GET", "/api/delivery"]);

  it("generates key pairs that agree", () => {
    const p = generateKeyPair();
    const m = generateKeyPair();
    expect(p.secret).toHaveLength(32);
    expect(p.public).toHaveLength(32);
    const k1 = derivePhoneKey(p.secret, m.public, new Uint8Array(), p.public, m.public);
    const k2 = derivePhoneKey(m.secret, p.public, new Uint8Array(), p.public, m.public);
    expect(k1).not.toBeNull();
    expect(toHex(k1!)).toBe(toHex(k2!));
  });

  it("seals and opens, envelope and raw", () => {
    const env = seal(key, a, utf8("hello"));
    expect(env.v).toBe(1);
    expect(toHex(open(key, a, env)!)).toBe(toHex(utf8("hello")));
    const raw = sealRaw(key, a, utf8("piece"));
    expect(raw).toHaveLength(24 + 5 + 16);
    expect(toHex(openRaw(key, a, raw)!)).toBe(toHex(utf8("piece")));
  });

  it("open returns null for other aad", () => {
    const env = seal(key, a, utf8("x"));
    expect(open(key, aad(["PUT", "/api/delivery"]), env)).toBeNull();
    expect(openRaw(key, aad(["PUT"]), sealRaw(key, a, utf8("x")))).toBeNull();
  });

  it("refuses an all-zero public key", () => {
    const p = generateKeyPair();
    expect(derivePhoneKey(p.secret, new Uint8Array(32), new Uint8Array(), p.public, p.public)).toBeNull();
  });

  it("refuses a sealed message with the last byte flipped", () => {
    const raw = sealRaw(key, a, utf8("hello"));
    raw[raw.length - 1] ^= 1;
    expect(openRaw(key, a, raw)).toBeNull();
  });

  it("refuses short input, wrong version, bad base64 and wrong nonce length without throwing", () => {
    expect(openRaw(key, a, new Uint8Array(39))).toBeNull();
    const env = seal(key, a, utf8("x"));
    expect(open(key, a, { ...env, v: 2 })).toBeNull();
    expect(open(key, a, { ...env, n: "!!!" })).toBeNull();
    expect(open(key, a, { ...env, c: "a*b" })).toBeNull();
    expect(open(key, a, { ...env, n: b64u(new Uint8Array(23)) })).toBeNull();
    expect(open(key, a, { ...env, c: "" })).toBeNull();
  });

  it("base64url has no padding and round trips", () => {
    expect(b64u(new Uint8Array([251, 255]))).toBe("-_8");
    expect(toHex(unb64u("-_8"))).toBe("fbff");
    expect(() => unb64u("a")).toThrow();
  });
});
