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
    const route = this.routes[`${method} ${path}`];
    if (!route) return new Response("Not found", { status: 404 });
    const out = route(plain.length ? JSON.parse(new TextDecoder().decode(plain)) : undefined);
    if (out.body === undefined) return new Response(null, { status: out.status });
    const env = seal(key, aad(["resp", method, path, h["X-Nonce"]]), utf8(JSON.stringify(out.body)));
    return json(out.status, env);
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
