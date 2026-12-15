// What the page does when the computer refuses: an upload piece (stale time, unknown phone, a
// piece that doesn't open), a phone removed on the computer with an old `#p=` secret still in
// its URL, and a phone whose clock is far off loading while already paired. Real `api`,
// `session` and `uploads` against the fake computer (the wire format of phone_auth.rs).
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen, act } from "@testing-library/react";
import App from "../src/App";
import { connectEvents, notPairedMessage, uploadFreeCapture } from "../src/api";
import { ApiError } from "../src/errors";
import { computerTime, pairFromUrl, SESSION_KEY, sealedFetch, wasRevoked } from "../src/session";
import { FakeComputer, xhrOver, type XhrInit } from "./fakeComputer";

const HOUR = 3_600_000;
let computer: FakeComputer;
/** "METHOD url" for every request the page made, in order. */
let attempts: string[];
/** Runs before the computer sees a request (a test changes the computer here). */
let before: (method: string, url: string) => void;

class FakeEventSource {
  static instances: FakeEventSource[] = [];
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  listeners: Record<string, (e: { data: string }) => void> = {};
  closed = false;
  constructor(public url: string) {
    FakeEventSource.instances.push(this);
  }
  addEventListener(name: string, fn: (e: { data: string }) => void) {
    this.listeners[name] = fn;
  }
  close() {
    this.closed = true;
  }
}
const lastStream = () => FakeEventSource.instances.at(-1)!;

const stored = () => JSON.parse(localStorage.getItem(SESSION_KEY) ?? "null") as Record<string, unknown> | null;
const pieceCalls = () => attempts.filter((a) => a.startsWith("PUT "));

beforeEach(async () => {
  localStorage.clear();
  computer = new FakeComputer();
  attempts = [];
  before = () => {};
  FakeEventSource.instances = [];
  vi.stubGlobal("fetch", vi.fn(computer.fetch));
  window.history.replaceState(null, "", "/#p=pairing-secret");
  await pairFromUrl();
  const net = async (url: string, init: XhrInit = {}) => {
    const method = (init.method ?? "GET").toUpperCase();
    attempts.push(`${method} ${url}`);
    before(method, url);
    return computer.fetch(url, init);
  };
  vi.stubGlobal("fetch", vi.fn(net));
  vi.stubGlobal("XMLHttpRequest", xhrOver((url, init) => fetch(url, init)));
  vi.stubGlobal("EventSource", FakeEventSource);
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const small = () => new File([new Uint8Array(1000).fill(7)], "a.jpg", { type: "image/jpeg" });

describe("an upload piece the computer refuses", () => {
  it("stale_time: takes the computer's clock from the refusal and sends the piece once more", async () => {
    // The computer's clock jumps after the upload was created: the first piece is refused.
    let jumped = false;
    before = (method) => {
      if (method === "PUT" && !jumped) {
        jumped = true;
        computer.clockOffset = 2 * HOUR;
      }
    };
    const f = small();
    await expect(uploadFreeCapture(f, vi.fn())).resolves.toMatchObject({ kind: "photo" });
    expect(pieceCalls()).toHaveLength(2);
    expect(computer.finished).toHaveLength(1);
    expect(computer.finished[0].bytes).toEqual(new Uint8Array(await f.arrayBuffer()));
    expect(Math.abs(computerTime() - computer.now())).toBeLessThan(5000);
  });

  it("stale_time that the new clock doesn't cure: one retry, then the upload fails", async () => {
    before = (method) => {
      // Whatever time the phone sends, the computer's clock has moved on.
      if (method === "PUT") computer.clockOffset += 3 * HOUR;
    };
    const err = await uploadFreeCapture(small(), vi.fn()).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(ApiError);
    expect(err).toMatchObject({ failure: { status: 400 } });
    expect(pieceCalls()).toHaveLength(2);
    expect(computer.finished).toHaveLength(0);
  });

  it("unknown_phone: not paired, the key is forgotten, the piece is not sent again", async () => {
    before = (method) => {
      if (method === "PUT") computer.phones.clear();
    };
    const err = await uploadFreeCapture(small(), vi.fn()).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(ApiError);
    expect(err).toMatchObject({ failure: { status: 401 }, message: notPairedMessage() });
    expect(pieceCalls()).toHaveLength(1);
    expect(attempts.some((a) => a.endsWith("/finish"))).toBe(false);
    expect(wasRevoked()).toBe(true);
    expect(stored()?.id).toBeUndefined();
    expect(stored()?.key).toBeUndefined();
  });

  it("a piece that doesn't open (forged, or sealed under another key): the upload fails, no loop", async () => {
    before = (method) => {
      // The computer holds another key under this phone's id: nothing the page seals opens.
      if (method === "PUT") computer.phones.set([...computer.phones.keys()][0], new Uint8Array(32).fill(9));
    };
    const err = await uploadFreeCapture(small(), vi.fn()).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(ApiError);
    expect(err).toMatchObject({ failure: { status: 400 } });
    expect(pieceCalls()).toHaveLength(1);
    expect(attempts.some((a) => a.endsWith("/finish"))).toBe(false);
    expect(computer.finished).toHaveLength(0);
    // Not "not paired": the key is kept.
    expect(wasRevoked()).toBe(false);
    expect(stored()?.id).toBeDefined();
  });

  it("the fake computer ignores X-Seal on a piece, as the real one does", async () => {
    const created = await sealedFetch("POST", "/api/uploads", { name: "a", type: "", size: 1000 });
    const { upload_id } = (await created.json()) as { upload_id: string };
    // A piece request carrying a bogus X-Seal: still judged by its sealed body alone (here a
    // body that doesn't open, so bad_piece, not bad_seal).
    const res = await computer.fetch(`/api/uploads/${upload_id}/0`, {
      method: "PUT",
      headers: {
        "X-Phone": [...computer.phones.keys()][0],
        "X-Time": String(computer.now()),
        "X-Nonce": "AAAAAAAAAAAAAAAAAAAAAA",
        "X-Seal": "bogus",
        "Content-Type": "application/octet-stream",
      },
      body: new Uint8Array(1040),
    });
    expect(await res.json()).toEqual({ reason: "bad_piece" });
  });
});

describe("a phone removed on the computer, with its old #p= secret still in the URL", () => {
  it("is not paired anymore; the stale secret is refused once, dropped, and Ask to pair is offered", async () => {
    // Paired by scanning: `#p=` stays in the URL.
    expect(window.location.hash).toBe("#p=pairing-secret");
    // Removed on the computer, which makes a new secret.
    computer.phones.clear();
    computer.secret = "new-secret";
    computer.oldToken = null;

    // The next request is refused: unknown_phone, never retried.
    const res = await sealedFetch("GET", "/api/state");
    expect(res.reason).toBe("unknown_phone");
    expect(attempts.filter((a) => a === "GET /api/state")).toHaveLength(1);
    expect(wasRevoked()).toBe(true);
    expect(stored()?.id).toBeUndefined();

    // The page is opened again with the same URL: the stale secret is tried once, refused and
    // dropped from the URL; nothing else is stored for it.
    expect(await pairFromUrl()).toBe("none");
    expect(attempts.filter((a) => a === "POST /pair/key")).toHaveLength(1);
    expect(window.location.hash).toBe("");
    expect(stored()?.id).toBeUndefined();
    expect(JSON.stringify(localStorage)).not.toContain("pairing-secret");
    expect(computer.phones.size).toBe(0);

    // The page itself says so and offers Ask to pair; nothing retries the stale secret.
    render(<App />);
    await act(async () => {});
    expect(screen.getByText("This phone isn't paired anymore.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Ask your Mac to pair" })).toBeTruthy();
    expect(attempts.filter((a) => a === "POST /pair/key")).toHaveLength(1);
    expect(FakeEventSource.instances).toHaveLength(0);
  });

  it("an open page whose phone was removed shows Ask to pair (the stream's probe gets unknown_phone)", async () => {
    render(<App />);
    await act(async () => {});
    expect(FakeEventSource.instances).toHaveLength(1);
    // Removed on the computer, which makes a new secret: the page's #p= is refused.
    computer.phones.clear();
    computer.secret = "new-secret";
    await act(async () => {
      lastStream().onerror?.();
    });
    expect(await screen.findByRole("button", { name: "Ask your Mac to pair" })).toBeTruthy();
    expect(screen.getByText("This phone isn't paired anymore.")).toBeTruthy();
    expect(FakeEventSource.instances).toHaveLength(1);
  });
});

describe("a paired page loading with a phone clock 2 hours off", () => {
  it("takes the computer's clock from the first refusal and connects its live updates", async () => {
    // Paired earlier (the offset then was 0); now the phone's clock is two hours off.
    computer.clockOffset = 2 * HOUR;
    const states: string[] = [];
    vi.useFakeTimers();
    const stop = connectEvents(vi.fn(), (s) => states.push(s));
    await vi.advanceTimersByTimeAsync(0);
    expect(FakeEventSource.instances).toHaveLength(1);
    // The first stream URL carries the phone's idea of the time: the computer refuses it.
    const refused = computer.openEvents(lastStream().url);
    expect(refused).toBeInstanceOf(Response);
    expect((refused as Response).status).toBe(400);
    expect(await (refused as Response).clone().json()).toMatchObject({ reason: "stale_time" });
    lastStream().onerror?.();
    // The probe is refused for its time too, retried once with the computer's clock, and
    // answered: not unpaired, so the stream is opened again after 1 s with a fresh URL.
    await vi.advanceTimersByTimeAsync(0);
    expect(states).not.toContain("unpaired");
    expect(Math.abs(computerTime() - computer.now())).toBeLessThan(5000);
    await vi.advanceTimersByTimeAsync(1000);
    expect(FakeEventSource.instances).toHaveLength(2);
    expect(computer.openEvents(lastStream().url)).toEqual(expect.any(String));
    lastStream().onopen?.();
    expect(states.at(-1)).toBe("connected");
    stop();
  });
});
