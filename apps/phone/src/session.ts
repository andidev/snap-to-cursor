// This copy of the page's pairing with the computer: its key pair and phone key in local
// storage, pairing (by the QR code's `#p=` secret, Ask to pair, or moving over from an old
// `?t=` token), the computer's clock, and sealed calls. The wire format is the computer's:
// see the doc comment at the top of apps/desktop/src-tauri/src/phone_auth.rs.
import { ApiError } from "./errors";
import {
  aad,
  b64u,
  derivePhoneKey,
  generateKeyPair,
  mac,
  open,
  proof,
  sealRaw,
  unb64u,
  type Envelope,
  type KeyPair,
} from "./crypto";

/** `{id, key, secretKey, publicKey}`, base64url. Each copy of the page (Safari, its Home Screen
 * copy) has its own storage, so each pairs as its own phone. */
export const SESSION_KEY = "snaptocursor.phone";
/** The shared token of the version before phone keys, and the tokens it replaced. */
const OLD_TOKEN_KEY = "stc.token";
const OLD_REPLACED_KEY = "stc.replaced";
/** The `label` a Home Screen copy pairs with, so the computer lists it as "· Home Screen". */
const HOME_SCREEN = "home-screen";
const NETWORK_RETRY_MS = [1000, 2000, 5000];

interface Stored {
  id?: string;
  key?: string;
  secretKey?: string;
  publicKey?: string;
  /** The computer forgot this phone (or its old token): it says "not paired anymore". */
  revoked?: boolean;
}

interface Session {
  id: string;
  key: Uint8Array;
}

/** Where the record lives when storage can't be used (some private modes). */
let memory: Stored = {};

function read(): Stored {
  try {
    const raw = localStorage.getItem(SESSION_KEY);
    return raw ? (JSON.parse(raw) as Stored) : {};
  } catch {
    return memory;
  }
}

function write(s: Stored): void {
  memory = s;
  try {
    localStorage.setItem(SESSION_KEY, JSON.stringify(s));
  } catch {
    // Storage unavailable: this page load keeps it in memory.
  }
}

function current(): Session | null {
  const s = read();
  if (!s.id || !s.key) return null;
  try {
    return { id: s.id, key: unb64u(s.key) };
  } catch {
    return null;
  }
}

/** This copy's key pair, made and saved on first use, so a pairing retried after a lost answer
 * uses the same public key (and the computer answers with the same phone). */
function keyPair(): KeyPair {
  const s = read();
  if (s.secretKey && s.publicKey) return { secret: unb64u(s.secretKey), public: unb64u(s.publicKey) };
  const kp = generateKeyPair();
  write({ ...s, secretKey: b64u(kp.secret), publicKey: b64u(kp.public) });
  return kp;
}

/** The computer doesn't know this phone: drop its key, and the key pair with it. */
function forget(): void {
  write({ revoked: true });
}

/** Whether this copy was paired and the computer has since forgotten it. */
export function wasRevoked(): boolean {
  return read().revoked === true;
}

// The computer's clock, as far as the phone knows it: the offset from the last `time_ms` it sent.
let offsetMs = 0;

function noteTime(timeMs: unknown): void {
  if (typeof timeMs === "number" && Number.isFinite(timeMs)) offsetMs = timeMs - Date.now();
}

/** The computer's time now, in milliseconds since 1970. */
export function computerTime(): number {
  return Math.round(Date.now() + offsetMs);
}

function isHomeScreen(): boolean {
  const standalone = (navigator as Navigator & { standalone?: boolean }).standalone === true;
  return standalone || (typeof matchMedia === "function" && matchMedia("(display-mode: standalone)").matches);
}

const utf8 = (s: string) => new TextEncoder().encode(s);
const randomNonce = () => b64u(crypto.getRandomValues(new Uint8Array(16)));

/** The body of `/pair/key` and `/pair`: the public key, the proof if any, and the label. */
function pairBody(kp: KeyPair, extra: { proof?: string }): string {
  return JSON.stringify({ phone_pub: b64u(kp.public), ...extra, ...(isHomeScreen() ? { label: HOME_SCREEN } : {}) });
}

/** Saves the key agreed in a pairing answer; false when the answer doesn't make one. */
function adopt(kp: KeyPair, salt: Uint8Array, answer: { phone_id?: unknown; mac_pub?: unknown; time_ms?: unknown }): boolean {
  noteTime(answer.time_ms);
  if (typeof answer.phone_id !== "string" || typeof answer.mac_pub !== "string") return false;
  let macPub: Uint8Array;
  try {
    macPub = unb64u(answer.mac_pub);
  } catch {
    return false;
  }
  const key = derivePhoneKey(kp.secret, macPub, salt, kp.public, macPub);
  if (!key) return false;
  write({ id: answer.phone_id, key: b64u(key), secretKey: b64u(kp.secret), publicKey: b64u(kp.public) });
  return true;
}

async function post(path: string, body: string): Promise<Response> {
  try {
    return await fetch(path, { method: "POST", headers: { "Content-Type": "application/json" }, body });
  } catch {
    throw new ApiError({ network: true });
  }
}

/** `POST /pair/key` with a proof over `secret` (the QR code's, or the old token). */
async function pairWith(kp: KeyPair, secret: string): Promise<"paired" | "refused"> {
  const salt = utf8(secret);
  const res = await post("/pair/key", pairBody(kp, { proof: b64u(proof(salt, kp.public)) }));
  if (res.status >= 500) throw new ApiError({ status: res.status });
  const answer = (await res.json().catch(() => ({}))) as Record<string, unknown>;
  if (!res.ok) {
    noteTime(answer.time_ms);
    return "refused";
  }
  if (!adopt(kp, salt, answer)) throw new ApiError({ status: res.status });
  return "paired";
}

/** The old token: from `?t=` unless this phone replaced it by pairing again (a Home Screen icon
 * keeps the link it was made with), else the saved one. */
function oldToken(): string | null {
  let replaced: unknown = [];
  let saved: string | null = null;
  try {
    replaced = JSON.parse(localStorage.getItem(OLD_REPLACED_KEY) ?? "[]");
    saved = localStorage.getItem(OLD_TOKEN_KEY);
  } catch {
    // Unreadable storage holds no token.
  }
  const fromUrl = new URLSearchParams(window.location.search).get("t");
  if (fromUrl && !(Array.isArray(replaced) && replaced.includes(fromUrl))) return fromUrl;
  return saved;
}

/** Drops the old token from storage and the URL, and with `secret` the `#p=` secret too. */
function dropSecrets(secret: boolean): void {
  try {
    localStorage.removeItem(OLD_TOKEN_KEY);
    localStorage.removeItem(OLD_REPLACED_KEY);
  } catch {
    // Nothing saved to drop.
  }
  const url = new URL(window.location.href);
  const hash = new URLSearchParams(url.hash.slice(1));
  if (!url.searchParams.has("t") && !(secret && hash.has("p"))) return;
  url.searchParams.delete("t");
  if (secret) hash.delete("p");
  url.hash = hash.toString();
  window.history.replaceState(window.history.state, "", url.toString());
}

/**
 * Pairs from the page URL: the QR code's `#p=<secret>`, or moves over from an old token (`?t=` or
 * saved). The old token leaves storage and the URL once this copy is paired. `#p=` stays (a
 * fragment never reaches the computer), so Add to Home Screen carries it and the Home Screen
 * copy, with its own storage, pairs as its own phone; Remove makes a new secret, so a stale link
 * stops working. A secret or token the computer refuses is dropped. A copy that already holds a
 * key ignores `#p=`: "paired" at once, no request. Throws an `ApiError` when the computer can't
 * be reached (the URL is left as it was).
 */
export function pairFromUrl(): Promise<"paired" | "none"> {
  // One at a time: React's strict mode, or a second tab call, waits for the same pairing.
  pairing ??= pairNow().finally(() => {
    pairing = null;
  });
  return pairing;
}

let pairing: Promise<"paired" | "none"> | null = null;

async function pairNow(): Promise<"paired" | "none"> {
  if (current()) {
    dropSecrets(false);
    return "paired";
  }
  const secret = new URLSearchParams(window.location.hash.slice(1)).get("p");
  const token = oldToken();
  if (!secret && !token) return "none";
  const kp = keyPair();
  if (secret && (await pairWith(kp, secret)) === "paired") {
    dropSecrets(false);
    return "paired";
  }
  if (token && (await pairWith(kp, token)) === "paired") {
    // Moved over; any `#p=` here was refused above.
    dropSecrets(true);
    return "paired";
  }
  // Refused: the secret is an old one, or the token's phone was unpaired (or its year is over).
  if (token) write({ ...read(), revoked: true });
  dropSecrets(true);
  return "none";
}

/** An Ask to pair request: its secret id, and the code the computer shows next to it. */
export interface PairTicket {
  id: string;
  code: string;
}

export type PairAnswer = "allowed" | "denied" | "gone";

/** Asks the computer to pair this phone; the owner allows or denies it in Settings. */
export async function askToPair(): Promise<PairTicket> {
  const res = await post("/pair", pairBody(keyPair(), {}));
  if (!res.ok) throw new ApiError({ status: res.status });
  return (await res.json()) as PairTicket;
}

/** Waits for the owner's answer to `ticket` (the computer holds each poll open a while). On
 * "allowed" the agreed key is saved before this resolves. */
export async function awaitPairAnswer(ticket: PairTicket, signal?: AbortSignal): Promise<PairAnswer> {
  for (;;) {
    let res: Response;
    try {
      res = await fetch(`/pair/${encodeURIComponent(ticket.id)}`, { signal, cache: "no-store" });
    } catch (e) {
      if (signal?.aborted) throw e;
      throw new ApiError({ network: true });
    }
    if (res.status === 404) return "gone";
    if (!res.ok) throw new ApiError({ status: res.status });
    const body = (await res.json()) as { status: "pending" | PairAnswer; phone_id?: unknown; mac_pub?: unknown; time_ms?: unknown };
    if (body.status === "pending") continue;
    if (body.status === "allowed" && !adopt(keyPair(), new Uint8Array(), body)) {
      throw new ApiError({ status: res.status });
    }
    return body.status;
  }
}

/** What a sealed call got back. `reason` is set for the computer's plain refusals. */
export interface SealedResponse {
  status: number;
  ok: boolean;
  reason: string | null;
  /** The opened answer; rejects when there is none, or it wasn't sealed for this request. */
  json(): Promise<unknown>;
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

function isEnvelope(v: unknown): v is Envelope {
  const e = v as Envelope | null;
  return !!e && typeof e === "object" && typeof e.v === "number" && typeof e.n === "string" && typeof e.c === "string";
}

/** Sends `body` (sealed by the caller) and reads the answer: the computer's plain refusals, or
 * an answer sealed for this request's `method`, `path` and `nonce`. Throws on a network error. */
async function exchange(
  s: Session,
  method: string,
  path: string,
  nonce: string,
  headers: Record<string, string>,
  body: Uint8Array<ArrayBuffer> | undefined,
  signal: AbortSignal | undefined,
): Promise<SealedResponse> {
  const res = await fetch(path, { method, headers, body, cache: "no-store", signal });
  return answer(s, method, path, nonce, res.status, await res.text());
}

/** An answer as the phone reads it: a refusal's reason (noting the computer's time), or the
 * sealed answer opened for this request. */
function answer(s: Session, method: string, path: string, nonce: string, status: number, text: string): SealedResponse {
  let parsed: unknown = null;
  try {
    parsed = text ? JSON.parse(text) : null;
  } catch {
    // Not JSON: a plain-text error; only the status counts.
  }
  const refusal = parsed as { reason?: unknown; time_ms?: unknown } | null;
  const reason = [400, 401, 409].includes(status) && typeof refusal?.reason === "string" ? refusal.reason : null;
  if (reason) noteTime(refusal!.time_ms);
  const fail = (): Promise<unknown> => Promise.reject(new ApiError({ status }));
  let json = fail;
  if (!reason && isEnvelope(parsed)) {
    const plain = open(s.key, aad(["resp", method, path, nonce]), parsed);
    if (plain) {
      try {
        const value: unknown = JSON.parse(new TextDecoder().decode(plain));
        json = () => Promise.resolve(value);
      } catch {
        // Sealed, but not JSON: no answer.
      }
    }
  }
  return { status, ok: status >= 200 && status < 300, reason, json };
}

/** `PUT` through XMLHttpRequest, which (unlike fetch) reports bytes as they go out: `moved` is
 * called on every upload or download progress event. Rejects on a network error or abort. */
function putWithProgress(
  path: string,
  headers: Record<string, string>,
  body: Uint8Array<ArrayBuffer>,
  signal: AbortSignal | undefined,
  moved: (() => void) | undefined,
): Promise<{ status: number; text: string }> {
  return new Promise((resolve, reject) => {
    if (signal?.aborted) {
      reject(new DOMException("Aborted", "AbortError"));
      return;
    }
    const xhr = new XMLHttpRequest();
    const onAbort = () => xhr.abort();
    const done = () => signal?.removeEventListener("abort", onAbort);
    xhr.open("PUT", path);
    for (const [name, value] of Object.entries(headers)) xhr.setRequestHeader(name, value);
    xhr.upload.onprogress = () => moved?.();
    xhr.onprogress = () => moved?.();
    xhr.onload = () => {
      done();
      resolve({ status: xhr.status, text: xhr.responseText });
    };
    xhr.onerror = xhr.ontimeout = () => {
      done();
      reject(new TypeError("Network error"));
    };
    xhr.onabort = () => {
      done();
      reject(new DOMException("Aborted", "AbortError"));
    };
    signal?.addEventListener("abort", onAbort, { once: true });
    xhr.send(body);
  });
}

/** The headers every sealed call carries, with a fresh time and nonce. */
function freshHeaders(s: Session) {
  const time = String(computerTime());
  const nonce = randomNonce();
  return { time, nonce, headers: { "X-Phone": s.id, "X-Time": time, "X-Nonce": nonce } as Record<string, string> };
}

/** One sealed request, as `phone_auth.rs` documents it. Throws on a network error. */
function sendSealed(
  s: Session,
  method: string,
  path: string,
  body: unknown,
  signal: AbortSignal | undefined,
): Promise<SealedResponse> {
  const { time, nonce, headers } = freshHeaders(s);
  const reqAad = aad(["req", method, path, time, nonce]);
  let sealed: Uint8Array<ArrayBuffer> | undefined;
  if (body === undefined) {
    headers["X-Seal"] = b64u(sealRaw(s.key, reqAad, new Uint8Array()));
  } else {
    sealed = sealRaw(s.key, reqAad, utf8(JSON.stringify(body))) as Uint8Array<ArrayBuffer>;
    headers["Content-Type"] = "application/octet-stream";
  }
  return exchange(s, method, path, nonce, headers, sealed, signal);
}

/** One upload piece: no `X-Seal`, the piece sealed with its own associated data. */
async function sendPiece(
  s: Session,
  uploadId: string,
  n: number,
  last: boolean,
  piece: Uint8Array,
  signal: AbortSignal | undefined,
  moved: (() => void) | undefined,
): Promise<SealedResponse> {
  const { time, nonce, headers } = freshHeaders(s);
  headers["Content-Type"] = "application/octet-stream";
  const pieceAad = aad(["piece", uploadId, String(n), last ? "1" : "0", time, nonce]);
  const sealed = sealRaw(s.key, pieceAad, piece) as Uint8Array<ArrayBuffer>;
  const path = `/api/uploads/${encodeURIComponent(uploadId)}/${n}`;
  const res = await putWithProgress(path, headers, sealed, signal, moved);
  return answer(s, "PUT", path, nonce, res.status, res.text);
}

interface SealedOpts {
  /** False: a network error throws at once, for calls that mustn't be repeated blindly. */
  retry?: boolean;
  signal?: AbortSignal;
}

/** Sends with this phone's key until an answer counts; see `sealedFetch`. */
async function withKey(send: (s: Session) => Promise<SealedResponse>, opts: SealedOpts): Promise<SealedResponse> {
  let networkTries = 0;
  let refusedOnce = false;
  for (;;) {
    const s = current();
    if (!s) throw new ApiError({ status: 401 });
    let res: SealedResponse;
    try {
      res = await send(s);
    } catch {
      if (opts.signal?.aborted || opts.retry === false || networkTries >= NETWORK_RETRY_MS.length) {
        throw new ApiError({ network: true });
      }
      await sleep(NETWORK_RETRY_MS[networkTries++]);
      continue;
    }
    if (res.reason === "unknown_phone") {
      if (current()?.id === s.id) forget();
      return res;
    }
    const retry = (res.status === 400 && res.reason === "stale_time") || (res.status === 401 && res.reason !== null);
    if (retry && !refusedOnce) {
      refusedOnce = true;
      continue;
    }
    return res;
  }
}

/**
 * A sealed `/api` call under this phone's key; `body` is the JSON the route takes. Retried once,
 * freshly sealed, after a refusal for its time (400 `stale_time`) or seal (401 with `time_ms`),
 * now on the computer's clock; never after 401 `unknown_phone`, which forgets the key. After a
 * network error it is tried again after 1, 2 and 5 s (`retry: false`: not at all), then throws
 * `ApiError({network: true})`. Throws `ApiError({status: 401})` when this copy isn't paired.
 */
export function sealedFetch(method: string, path: string, body?: unknown, opts: SealedOpts = {}): Promise<SealedResponse> {
  return withKey((s) => sendSealed(s, method, path, body, opts.signal), opts);
}

/**
 * `PUT /api/uploads/{uploadId}/{n}`: piece `n` of an upload, `last` for the final one, sealed
 * afresh for every attempt. Refusals as for `sealedFetch`; a network error throws at once
 * (`ApiError({network: true})`): the caller retries pieces on its own schedule. The answers
 * are never sealed: only `status` and `reason` count. Sent with XMLHttpRequest so `moved` hears
 * of every progress event while bytes go out.
 */
export function sealedPiece(
  uploadId: string,
  n: number,
  last: boolean,
  piece: Uint8Array,
  signal?: AbortSignal,
  moved?: () => void,
): Promise<SealedResponse> {
  return withKey((s) => sendPiece(s, uploadId, n, last, piece, signal, moved), { retry: false, signal });
}

/** The event stream's URL for this phone, MAC'd with a fresh time and nonce; null if unpaired. */
export function eventsUrl(): string | null {
  const s = current();
  if (!s) return null;
  const time = String(computerTime());
  const nonce = randomNonce();
  const tag = b64u(mac(s.key, aad(["events", s.id, time, nonce])));
  const q = new URLSearchParams({ phone: s.id, time, nonce, mac: tag });
  return `/api/events?${q.toString()}`;
}

/** Opens an event's `data:`; undefined when it wasn't sealed for this phone and event name.
 * The `time` event also sets the computer's clock. */
export function openEvent(name: string, data: string): unknown {
  const s = current();
  if (!s) return undefined;
  try {
    const env: unknown = JSON.parse(data);
    if (!isEnvelope(env)) return undefined;
    const plain = open(s.key, aad(["event", name]), env);
    if (!plain) return undefined;
    const value: unknown = JSON.parse(new TextDecoder().decode(plain));
    if (name === "time") noteTime((value as { time_ms?: unknown } | null)?.time_ms);
    return value;
  } catch {
    return undefined;
  }
}
