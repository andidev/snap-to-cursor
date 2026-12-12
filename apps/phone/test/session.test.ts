import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { _sealWithNonce, aad, b64u, openRaw, unb64u } from "../src/crypto";
import {
  askToPair,
  awaitPairAnswer,
  computerTime,
  pairFromUrl,
  sealedFetch,
  SESSION_KEY,
  wasRevoked,
} from "../src/session";
import { FakeComputer } from "./fakeComputer";

let computer: FakeComputer;

beforeEach(() => {
  localStorage.clear();
  window.history.replaceState(null, "", "/");
  computer = new FakeComputer();
  vi.stubGlobal("fetch", vi.fn(computer.fetch));
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const stored = () => JSON.parse(localStorage.getItem(SESSION_KEY) ?? "null") as Record<string, unknown> | null;

/** True when `text` was sent in clear anywhere: a URL, a header or a body. */
function sentInClear(text: string) {
  return computer.seen.some(
    (r) =>
      r.url.includes(text) ||
      Object.values(r.headers).some((v) => v.includes(text)) ||
      (typeof r.body === "string" && r.body.includes(text)),
  );
}

describe("pairing from the URL", () => {
  it("scanning_pairs_and_keeps_the_secret_in_the_url", async () => {
    window.history.replaceState(null, "", "/?lang=sv#p=pairing-secret");
    expect(await pairFromUrl()).toBe("paired");

    // The fragment never reaches the computer; it stays so Add to Home Screen carries it.
    expect(window.location.hash).toBe("#p=pairing-secret");
    expect(window.location.search).toBe("?lang=sv");
    const s = stored()!;
    expect(Object.keys(s).sort()).toEqual(["id", "key", "publicKey", "secretKey"]);
    // Both sides derived the same key: a sealed call opens on the computer and its answer here.
    expect(computer.phones.get(s.id as string)).toEqual(unb64u(s.key as string));
    const res = await sealedFetch("GET", "/api/state");
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({ pending: [] });
    expect(sentInClear("pairing-secret")).toBe(false);

    // Reloaded with the same link: the saved key is used, and nothing is asked of the computer.
    computer.seen = [];
    expect(await pairFromUrl()).toBe("paired");
    expect(computer.seen).toEqual([]);
    expect(computer.phones.size).toBe(1);
    expect(window.location.hash).toBe("#p=pairing-secret");
  });

  it("a scan that can't reach the computer keeps #p= for the next try", async () => {
    window.history.replaceState(null, "", "/#p=pairing-secret");
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("offline")));
    await expect(pairFromUrl()).rejects.toMatchObject({ failure: { network: true } });
    expect(window.location.hash).toBe("#p=pairing-secret");

    // The retry uses the same key pair, so a lost answer gets the same phone.
    const first = stored()!.publicKey;
    vi.stubGlobal("fetch", vi.fn(computer.fetch));
    expect(await pairFromUrl()).toBe("paired");
    expect(stored()!.publicKey).toBe(first);
  });

  it("an old link's secret is refused: not paired, and the link is dropped", async () => {
    window.history.replaceState(null, "", "/#p=old-secret");
    expect(await pairFromUrl()).toBe("none");
    expect(window.location.hash).toBe("");
    expect(computer.phones.size).toBe(0);
  });

  it("the Home Screen copy pairs as its own phone and leaves Safari's key alone", async () => {
    window.history.replaceState(null, "", "/#p=pairing-secret");
    await pairFromUrl();
    const safari = localStorage.getItem(SESSION_KEY)!;

    // Add to Home Screen: the installed copy opens the same URL, with its own (empty) storage.
    localStorage.clear();
    vi.stubGlobal("matchMedia", (q: string) => ({ matches: q === "(display-mode: standalone)" }));
    expect(window.location.hash).toBe("#p=pairing-secret");
    expect(await pairFromUrl()).toBe("paired");
    const homeScreen = stored()!;
    expect(homeScreen.id).not.toBe(JSON.parse(safari).id);
    expect(computer.labels.get(homeScreen.id as string)).toBe("home-screen");
    expect(computer.phones.size).toBe(2);

    // Back in Safari: its record is as it was, still works, and its link pairs nothing new.
    localStorage.clear();
    localStorage.setItem(SESSION_KEY, safari);
    vi.unstubAllGlobals();
    vi.stubGlobal("fetch", vi.fn(computer.fetch));
    expect(await pairFromUrl()).toBe("paired");
    expect(localStorage.getItem(SESSION_KEY)).toBe(safari);
    expect((await sealedFetch("GET", "/api/state")).status).toBe(200);
    expect(computer.phones.size).toBe(2);
  });

  it("a copy the computer forgot pairs again from its link", async () => {
    window.history.replaceState(null, "", "/#p=pairing-secret");
    await pairFromUrl();
    computer.phones.clear();
    await sealedFetch("GET", "/api/state");
    expect(await pairFromUrl()).toBe("paired");
    expect(computer.phones.size).toBe(1);
  });

  it("old_token_moves_over_and_is_forgotten", async () => {
    localStorage.setItem("stc.token", "old-token");
    localStorage.setItem("stc.replaced", JSON.stringify(["older"]));
    window.history.replaceState(null, "", "/?t=old-token&lang=de");
    expect(await pairFromUrl()).toBe("paired");

    expect(localStorage.getItem("stc.token")).toBeNull();
    expect(localStorage.getItem("stc.replaced")).toBeNull();
    expect(window.location.search).toBe("?lang=de");
    expect(computer.phones.size).toBe(1);
    expect((await sealedFetch("GET", "/api/state")).status).toBe(200);
    // Only the proof went out: the token never travels, not even to the pairing route.
    expect(computer.seen.filter((r) => r.url !== "/pair/key").every((r) => !r.url.includes("old-token"))).toBe(true);
    expect(sentInClear("old-token")).toBe(false);
  });

  it("a stored old token moves over without one in the URL", async () => {
    localStorage.setItem("stc.token", "old-token");
    expect(await pairFromUrl()).toBe("paired");
    expect(localStorage.getItem("stc.token")).toBeNull();
  });

  it("a refused old token shows unpaired, as a phone that was paired", async () => {
    computer.oldToken = null;
    localStorage.setItem("stc.token", "old-token");
    window.history.replaceState(null, "", "/?t=old-token");
    expect(await pairFromUrl()).toBe("none");
    expect(wasRevoked()).toBe(true);
    expect(localStorage.getItem("stc.token")).toBeNull();
    expect(window.location.search).toBe("");
  });

  it("two_storages_pair_as_two_phones", async () => {
    // Safari and its Home Screen copy: one phone, two storages, the same link.
    window.history.replaceState(null, "", "/#p=pairing-secret");
    await pairFromUrl();
    const safari = stored()!;
    localStorage.clear();
    window.history.replaceState(null, "", "/#p=pairing-secret");
    await pairFromUrl();
    const homeScreen = stored()!;

    expect(homeScreen.id).not.toBe(safari.id);
    expect(homeScreen.key).not.toBe(safari.key);
    expect(homeScreen.publicKey).not.toBe(safari.publicKey);
    expect(computer.phones.size).toBe(2);
  });

  it("nothing in the URL or storage: not paired", async () => {
    expect(await pairFromUrl()).toBe("none");
    expect(computer.seen).toEqual([]);
    expect(wasRevoked()).toBe(false);
  });
});

describe("Ask to pair", () => {
  it("sends the public key and keeps the key the answer agrees", async () => {
    const ticket = await askToPair();
    expect(ticket).toEqual({ id: "ticket", code: "4712" });
    expect(Object.keys(JSON.parse(computer.seen[0].body as string))).toEqual(["phone_pub"]);
    expect(await awaitPairAnswer(ticket)).toBe("allowed");
    expect((await sealedFetch("GET", "/api/state")).status).toBe(200);
  });

  it("denied and gone leave the phone unpaired", async () => {
    computer.allowAsk = false;
    expect(await awaitPairAnswer(await askToPair())).toBe("denied");
    expect(await awaitPairAnswer({ id: "ticket", code: "1" })).toBe("gone");
    expect(stored()?.id).toBeUndefined();
  });

  it("reports an unreachable computer", async () => {
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("offline")));
    await expect(askToPair()).rejects.toMatchObject({ failure: { network: true } });
  });
});

describe("sealed calls", () => {
  beforeEach(async () => {
    window.history.replaceState(null, "", "/#p=pairing-secret");
    await pairFromUrl();
    computer.seen = [];
  });

  it("request_seal_opens_with_the_documented_aad", async () => {
    await sealedFetch("PUT", "/api/delivery", { mode: "folder" });
    const { headers, body } = computer.seen[0];
    const key = unb64u(stored()!.key as string);
    const plain = openRaw(key, aad(["req", "PUT", "/api/delivery", headers["X-Time"], headers["X-Nonce"]]), body as Uint8Array);
    expect(new TextDecoder().decode(plain!)).toBe('{"mode":"folder"}');
    expect(headers["X-Phone"]).toBe(stored()!.id);
    expect(unb64u(headers["X-Nonce"])).toHaveLength(16);
    // Any other order of the parts doesn't open: the layout is the contract.
    expect(openRaw(key, aad(["req", "PUT", "/api/delivery", headers["X-Nonce"], headers["X-Time"]]), body as Uint8Array)).toBeNull();
    expect(openRaw(key, aad(["PUT", "/api/delivery", headers["X-Time"], headers["X-Nonce"]]), body as Uint8Array)).toBeNull();

    await sealedFetch("GET", "/api/state");
    const get = computer.seen[1].headers;
    expect(computer.seen[1].body).toBeUndefined();
    expect(openRaw(key, aad(["req", "GET", "/api/state", get["X-Time"], get["X-Nonce"]]), unb64u(get["X-Seal"]))).toEqual(
      new Uint8Array(),
    );
  });

  it("an answer that isn't sealed for this request is refused", async () => {
    const key = unb64u(stored()!.key as string);
    // Sealed under the right key, but for another request's nonce.
    const env = {
      v: 1,
      ...(() => {
        const raw = _sealWithNonce(key, new Uint8Array(24), aad(["resp", "GET", "/api/delivery", "other"]), new TextEncoder().encode("{}"));
        return { n: b64u(raw.subarray(0, 24)), c: b64u(raw.subarray(24)) };
      })(),
    };
    vi.stubGlobal("fetch", vi.fn(async () => Response.json(env)));
    await expect((await sealedFetch("GET", "/api/delivery")).json()).rejects.toThrow();
    vi.stubGlobal("fetch", vi.fn(async () => Response.json({ mode: "folder", folder_name: "x" })));
    await expect((await sealedFetch("GET", "/api/delivery")).json()).rejects.toThrow();
  });

  it("stale_time_retries_once_with_the_computer_time", async () => {
    // The computer's clock is hours off from the phone's (another time zone setting, say).
    computer.clockOffset = 3 * 3600_000;
    const res = await sealedFetch("GET", "/api/delivery");
    expect(res.status).toBe(200);
    expect(computer.seen).toHaveLength(2);
    const [first, second] = computer.seen.map((r) => r.headers);
    expect(second["X-Nonce"]).not.toBe(first["X-Nonce"]);
    expect(Math.abs(Number(second["X-Time"]) - computer.now())).toBeLessThan(1000);
    expect(Math.abs(computerTime() - computer.now())).toBeLessThan(1000);

    // A computer that keeps refusing gets one retry, not more.
    const stale = vi.fn(async () => Response.json({ reason: "stale_time", time_ms: Date.now() }, { status: 400 }));
    vi.stubGlobal("fetch", stale);
    expect((await sealedFetch("GET", "/api/delivery")).status).toBe(400);
    expect(stale).toHaveBeenCalledTimes(2);
  });

  it("a bad seal is tried once more; a replay is not", async () => {
    const replies = [Response.json({ reason: "bad_seal", time_ms: Date.now() }, { status: 401 })];
    vi.stubGlobal("fetch", vi.fn(async (u: string, i: RequestInit) => replies.shift() ?? computer.fetch(u, i)));
    expect((await sealedFetch("GET", "/api/state")).status).toBe(200);
    vi.stubGlobal("fetch", vi.fn(async () => Response.json({ reason: "replayed", time_ms: Date.now() }, { status: 409 })));
    expect((await sealedFetch("GET", "/api/state")).status).toBe(409);
    expect(vi.mocked(fetch)).toHaveBeenCalledTimes(1);
  });

  it("401_unknown_phone is never retried and forgets the key", async () => {
    computer.phones.clear();
    const res = await sealedFetch("GET", "/api/state");
    expect(res.status).toBe(401);
    expect(res.reason).toBe("unknown_phone");
    expect(computer.seen).toHaveLength(1);
    expect(wasRevoked()).toBe(true);
    await expect(sealedFetch("GET", "/api/state")).rejects.toMatchObject({ failure: { status: 401 } });
  });

  it("network errors are retried after 1, 2 and 5 s, each freshly sealed, then reported", async () => {
    vi.useFakeTimers();
    const offline = vi.fn().mockRejectedValue(new TypeError("offline"));
    vi.stubGlobal("fetch", offline);
    const call = sealedFetch("GET", "/api/state");
    const failed = expect(call).rejects.toMatchObject({ failure: { network: true } });
    await vi.advanceTimersByTimeAsync(0);
    expect(offline).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(999);
    expect(offline).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(offline).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(2000);
    expect(offline).toHaveBeenCalledTimes(3);
    await vi.advanceTimersByTimeAsync(5000);
    expect(offline).toHaveBeenCalledTimes(4);
    await failed;
    const nonces = offline.mock.calls.map((c) => (c[1] as RequestInit & { headers: Record<string, string> }).headers["X-Nonce"]);
    expect(new Set(nonces).size).toBe(4);
  });

  it("a phone that isn't paired doesn't call at all", async () => {
    localStorage.clear();
    await expect(sealedFetch("GET", "/api/state")).rejects.toMatchObject({ failure: { status: 401 } });
    expect(computer.seen).toEqual([]);
  });
});
