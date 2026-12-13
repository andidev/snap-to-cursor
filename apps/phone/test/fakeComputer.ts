// A stand-in for the computer's phone server, built from crypto.ts and following the wire format
// in apps/desktop/src-tauri/src/phone_auth.rs: pairing, sealed requests and answers, refusals,
// and the event stream's URL and sealed events. No network: `fetch` is a function tests stub in.
import { aad, b64u, derivePhoneKey, generateKeyPair, mac, openRaw, proof, seal, unb64u } from "../src/crypto";

const WINDOW_MS = 120_000;
const utf8 = (s: string) => new TextEncoder().encode(s);
const json = (status: number, body: unknown) =>
  new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } });

export interface Seen {
  method: string;
  url: string;
  headers: Record<string, string>;
  body: Uint8Array | string | undefined;
}

type Route = (body: unknown) => { status: number; body?: unknown };

/** As in phone_uploads.rs: pieces of 4 MiB of plaintext, the last one shorter. */
export const PIECE_BYTES = 4_194_304;

interface FakeUpload {
  phone: string;
  name: string;
  type: string;
  size: number;
  requestId?: string;
  pieces: Map<number, Uint8Array>;
}

export class FakeComputer {
  secret = "pairing-secret";
  oldToken: string | null = "old-token";
  /** The computer's clock runs this far ahead of the phone's. */
  clockOffset = 0;
  phones = new Map<string, Uint8Array>();
  labels = new Map<string, string | undefined>();
  /** Everything the phone sent, to check that no secret travels in clear. */
  seen: Seen[] = [];
  /** Whether the owner allows an Ask to pair request when it is polled. */
  allowAsk = true;
  routes: Record<string, Route> = {
    "GET /api/state": () => ({ status: 200, body: { pending: [] } }),
    "GET /api/delivery": () => ({ status: 200, body: { mode: "paste", folder_name: null } }),
    "PUT /api/delivery": (b) => ({ status: 200, body: { mode: (b as { mode: string }).mode, folder_name: null } }),
  };
  /** Open uploads, by id, with the pieces received (opened). */
  uploads = new Map<string, FakeUpload>();
  /** Every upload finished, put together. */
  finished: { name: string; type: string; requestId?: string; bytes: Uint8Array }[] = [];
  /** What finishing each upload answered, by id, as the computer keeps it for 30 minutes.
   * Tests clear it to stand for those 30 minutes passing, or a restart. */
  finishedAnswers = new Map<string, { phone: string; status: number; body: unknown }>();
  /** Finished uploads whose delivery hasn't ended yet: the status route says "finishing". */
  finishing = new Set<string>();
  /** Where a finished free capture went, as the computer answers it. */
  delivery: unknown = { mode: "paste", result: "pasted", app: "Cursor" };
  private nonces = new Set<string>();
  private nextId = 1;
  private asked: { phone_pub: string; label?: string } | null = null;

  now() {
    return Date.now() + this.clockOffset;
  }

  private addPhone(phonePub: Uint8Array, salt: Uint8Array, label: string | undefined) {
    const own = generateKeyPair();
    const key = derivePhoneKey(own.secret, phonePub, salt, phonePub, own.public)!;
    const id = `phone-${this.nextId++}`;
    this.phones.set(id, key);
    this.labels.set(id, label);
    return { phone_id: id, mac_pub: b64u(own.public), time_ms: this.now() };
  }

  fetch = async (input: string, init: RequestInit = {}): Promise<Response> => {
    const method = (init.method ?? "GET").toUpperCase();
    const headers = { ...((init.headers as Record<string, string> | undefined) ?? {}) };
    const body = init.body as Uint8Array | string | undefined;
    this.seen.push({ method, url: input, headers, body });
    const path = input.split("?")[0];

    if (method === "POST" && path === "/pair/key") {
      const b = JSON.parse(body as string) as { phone_pub: string; proof: string; label?: string };
      const phonePub = unb64u(b.phone_pub);
      const given = b64u(unb64u(b.proof));
      for (const s of [this.secret, this.oldToken]) {
        if (s && b64u(proof(utf8(s), phonePub)) === given) return json(200, this.addPhone(phonePub, utf8(s), b.label));
      }
      return json(401, { time_ms: this.now() });
    }
    if (method === "POST" && path === "/pair") {
      this.asked = JSON.parse(body as string) as { phone_pub: string; label?: string };
      return json(200, { id: "ticket", code: "4712" });
    }
    if (method === "GET" && path === "/pair/ticket") {
      if (!this.asked) return json(404, { status: "gone" });
      if (!this.allowAsk) {
        this.asked = null;
        return json(200, { status: "denied" });
      }
      const answer = this.addPhone(unb64u(this.asked.phone_pub), new Uint8Array(), this.asked.label);
      this.asked = null;
      return json(200, { status: "allowed", ...answer });
    }
    if (method === "PUT" && /^\/api\/uploads\/[^/]+\/\d+$/.test(path)) return this.piece(path, headers, body);
    if (path.startsWith("/api/")) return this.api(method, path, headers, body);
    return new Response("Not found", { status: 404 });
  };

  private refuse(status: number, reason: string) {
    return json(status, { reason, time_ms: this.now() });
  }

  /** Checks the phone, time and nonce as the computer does; a refusal, or the phone's key. */
  private check(id: string | undefined | null, time: string | undefined | null, nonce: string | undefined | null) {
    const key = id ? this.phones.get(id) : undefined;
    if (!key) return this.refuse(401, "unknown_phone");
    if (!time || Math.abs(Number(time) - this.now()) > WINDOW_MS) return this.refuse(400, "stale_time");
    if (!nonce || unb64u(nonce).length !== 16) return this.refuse(401, "bad_seal");
    if (this.nonces.has(`${id} ${nonce}`)) return this.refuse(409, "replayed");
    this.nonces.add(`${id} ${nonce}`);
    return key;
  }

  private api(method: string, path: string, h: Record<string, string>, body: Uint8Array | string | undefined) {
    const key = this.check(h["X-Phone"], h["X-Time"], h["X-Nonce"]);
    if (key instanceof Response) return key;
    // The documented layout, built here from the headers as sent.
    const reqAad = aad(["req", method, path, h["X-Time"], h["X-Nonce"]]);
    let plain: Uint8Array | null;
    if (body !== undefined) {
      if (h["Content-Type"] !== "application/octet-stream" || h["X-Seal"]) return this.refuse(401, "bad_seal");
      plain = openRaw(key, reqAad, body as Uint8Array);
    } else {
      plain = h["X-Seal"] ? openRaw(key, reqAad, unb64u(h["X-Seal"])) : null;
      if (plain && plain.length) plain = null;
    }
    if (!plain) return this.refuse(401, "bad_seal");
    const phone = h["X-Phone"];
    const route =
      this.routes[`${method} ${path}`] ?? (path.startsWith("/api/uploads") ? (b: unknown) => this.uploadRoute(phone, method, path, b) : null);
    if (!route) return new Response("Not found", { status: 404 });
    const out = route(plain.length ? JSON.parse(new TextDecoder().decode(plain)) : undefined);
    if (out.body === undefined) return new Response(null, { status: out.status });
    const env = seal(key, aad(["resp", method, path, h["X-Nonce"]]), utf8(JSON.stringify(out.body)));
    return json(out.status, env);
  }

  /** `PUT /api/uploads/{id}/{n}`: headers checked as for any request, no `X-Seal`, the body
   * sealed on its own with the piece's documented associated data. Answers are never sealed. */
  private piece(path: string, h: Record<string, string>, body: Uint8Array | string | undefined): Response {
    const [, , , id, nText] = path.split("/");
    const key = this.check(h["X-Phone"], h["X-Time"], h["X-Nonce"]);
    if (key instanceof Response) return key;
    const upload = this.uploads.get(id);
    if (!upload || upload.phone !== h["X-Phone"]) return new Response("This upload is gone", { status: 404 });
    const n = Number(nText);
    const count = Math.ceil(upload.size / PIECE_BYTES);
    if (!(n < count)) return new Response("Past the end", { status: 400 });
    const last = n === count - 1 ? "1" : "0";
    // Like the real route, an `X-Seal` header on a piece is not looked at.
    if (!(body instanceof Uint8Array)) return json(400, { reason: "bad_piece" });
    const plain = openRaw(key, aad(["piece", id, String(n), last, h["X-Time"], h["X-Nonce"]]), body);
    if (!plain) return json(400, { reason: "bad_piece" });
    if (plain.length !== Math.min(PIECE_BYTES, upload.size - n * PIECE_BYTES)) {
      return new Response("Wrong length", { status: 400 });
    }
    upload.pieces.set(n, plain);
    return new Response(null, { status: 204 });
  }

  /** The sealed upload routes: create, status, finish and cancel. */
  private uploadRoute(phone: string, method: string, path: string, body: unknown): { status: number; body?: unknown } {
    const gone = { status: 404, body: "This upload is gone" };
    if (method === "POST" && path === "/api/uploads") {
      const b = body as { name: string; type: string; size: number; request_id?: string };
      if (!b?.size) return { status: 400, body: "size" };
      const id = `upload-${this.nextId++}`;
      this.uploads.set(id, { phone, name: b.name, type: b.type, size: b.size, requestId: b.request_id, pieces: new Map() });
      return { status: 200, body: { upload_id: id, piece_bytes: PIECE_BYTES } };
    }
    const [, , , id, action] = path.split("/");
    const upload = this.uploads.get(id);
    const kept = this.finishedAnswers.get(id);
    if (method === "GET" && action === undefined && !upload && kept?.phone === phone) {
      if (this.finishing.has(id)) return { status: 200, body: { finishing: true } };
      return { status: 200, body: { finished: true, status: kept.status, answer: kept.body } };
    }
    if (!upload || upload.phone !== phone) return gone;
    if (method === "GET" && action === undefined) {
      return { status: 200, body: { received: [...upload.pieces.keys()].sort((a, b) => a - b), size: upload.size } };
    }
    if (method === "DELETE" && action === undefined) {
      this.uploads.delete(id);
      return { status: 204 };
    }
    if (method === "POST" && action === "finish") {
      const count = Math.ceil(upload.size / PIECE_BYTES);
      const missing = [...Array(count).keys()].filter((n) => !upload.pieces.has(n));
      if (missing.length) return { status: 409, body: { missing } };
      this.uploads.delete(id);
      const bytes = new Uint8Array(upload.size);
      for (const [n, piece] of upload.pieces) bytes.set(piece, n * PIECE_BYTES);
      this.finished.push({ name: upload.name, type: upload.type, requestId: upload.requestId, bytes });
      const answer = upload.requestId
        ? { status: 201, body: { ok: true } }
        : { status: 200, body: { id: `capture-${this.finished.length}`, kind: "photo", delivery: this.delivery } };
      this.finishedAnswers.set(id, { phone, ...answer });
      return answer;
    }
    return { status: 404, body: "Not found" };
  }

  /** The phone id an event-stream URL opens, or the refusal it gets. */
  openEvents(url: string): string | Response {
    const q = new URL(url, "http://computer.local").searchParams;
    const id = q.get("phone");
    const key = this.check(id, q.get("time"), q.get("nonce"));
    if (key instanceof Response) return key;
    const want = b64u(mac(key, aad(["events", id!, q.get("time")!, q.get("nonce")!])));
    return q.get("mac") === want ? id! : this.refuse(401, "bad_seal");
  }

  /** An event's `data:` as the computer sends it to `id`. */
  event(id: string, name: string, value: unknown): string {
    return JSON.stringify(seal(this.phones.get(id)!, aad(["event", name]), utf8(JSON.stringify(value))));
  }
}

/** What `xhrOver` hands its `send`: a fetch init, plus `progress` to report bytes sent. */
export type XhrInit = RequestInit & { progress?: () => void };

/**
 * An `XMLHttpRequest` stand-in that sends through `send` (a fetch-like function tests control),
 * for the calls that use XHR to see upload progress. `progress()` fires `upload.onprogress`.
 */
export function xhrOver(send: (url: string, init: XhrInit) => Promise<Response>) {
  return class FakeXhr {
    status = 0;
    responseText = "";
    upload: { onprogress: ((e: ProgressEvent) => void) | null } = { onprogress: null };
    onprogress: ((e: ProgressEvent) => void) | null = null;
    onload: (() => void) | null = null;
    onerror: (() => void) | null = null;
    onabort: (() => void) | null = null;
    ontimeout: (() => void) | null = null;
    private method = "GET";
    private url = "";
    private headers: Record<string, string> = {};
    private readonly controller = new AbortController();

    open(method: string, url: string) {
      this.method = method;
      this.url = url;
    }
    setRequestHeader(name: string, value: string) {
      this.headers[name] = value;
    }
    abort() {
      this.controller.abort();
    }
    send(body?: Uint8Array) {
      const progress = () => this.upload.onprogress?.({ lengthComputable: false, loaded: 0, total: 0 } as ProgressEvent);
      send(this.url, { method: this.method, headers: this.headers, body: body as BodyInit, signal: this.controller.signal, progress }).then(
        async (res) => {
          this.status = res.status;
          this.responseText = await res.text();
          this.onload?.();
        },
        () => (this.controller.signal.aborted ? this.onabort?.() : this.onerror?.()),
      );
    }
  };
}
