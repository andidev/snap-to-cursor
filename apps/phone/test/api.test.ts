import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { connectEvents, decline, getDelivery, notPairedMessage, putDelivery, uploadCapture, uploadFreeCapture } from "../src/api";
import { computerTime, pairFromUrl, wasRevoked } from "../src/session";
import { FakeComputer } from "./fakeComputer";

let computer: FakeComputer;
let phoneId: string;

/** A phone paired by scanning, talking to `computer`. */
async function paired() {
  localStorage.clear();
  computer = new FakeComputer();
  vi.stubGlobal("fetch", vi.fn(computer.fetch));
  window.history.replaceState(null, "", "/#p=pairing-secret");
  await pairFromUrl();
  phoneId = [...computer.phones.keys()][0];
  computer.seen = [];
}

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

const last = () => FakeEventSource.instances.at(-1)!;

describe("connectEvents", () => {
  beforeEach(async () => {
    await paired();
    vi.useFakeTimers();
    FakeEventSource.instances = [];
    vi.stubGlobal("EventSource", FakeEventSource);
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  /** Connects and lets the pairing step settle, so the first stream is open. */
  async function connect(...args: Parameters<typeof connectEvents>) {
    const stop = connectEvents(...args);
    await vi.advanceTimersByTimeAsync(0);
    return stop;
  }
  const offline = () => vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("offline")));

  it("opens a URL the computer accepts, for this phone", async () => {
    await connect(vi.fn(), vi.fn());
    expect(computer.openEvents(last().url)).toBe(phoneId);
    // Only the phone id, time, nonce and MAC: no token or secret in the URL.
    expect([...new URL(last().url, "http://x").searchParams.keys()]).toEqual(["phone", "time", "nonce", "mac"]);
  });

  it("events_are_opened_and_bad_ones_ignored", async () => {
    const onPending = vi.fn();
    const onState = vi.fn();
    const onDelivery = vi.fn();
    const onBuild = vi.fn();
    await connect(onPending, onState, onDelivery, onBuild);
    const es = last();
    es.onopen?.();
    computer.clockOffset = 7_200_000;
    es.listeners.time({ data: computer.event(phoneId, "time", { time_ms: computer.now() }) });
    expect(Math.abs(computerTime() - computer.now())).toBeLessThan(1000);
    es.listeners.build({ data: computer.event(phoneId, "build", "0123abcd") });
    es.listeners.pending({ data: computer.event(phoneId, "pending", [{ id: "a" }]) });
    es.listeners.delivery({ data: computer.event(phoneId, "delivery", { mode: "folder", folder_name: "Shots" }) });
    expect(onState).toHaveBeenLastCalledWith("connected");
    expect(onBuild).toHaveBeenCalledWith("0123abcd");
    expect(onPending).toHaveBeenCalledWith([{ id: "a" }]);
    expect(onDelivery).toHaveBeenCalledWith({ mode: "folder", folder_name: "Shots" });

    // In clear, garbage, sealed for another event, or under another key: all ignored.
    es.listeners.pending({ data: '[{"id":"forged"}]' });
    es.listeners.pending({ data: "not json" });
    es.listeners.pending({ data: computer.event(phoneId, "delivery", [{ id: "moved" }]) });
    es.listeners.build({ data: '"forged"' });
    computer.phones.set(phoneId, new Uint8Array(32));
    es.listeners.delivery({ data: computer.event(phoneId, "delivery", { mode: "paste", folder_name: null }) });
    expect(onPending).toHaveBeenCalledTimes(1);
    expect(onBuild).toHaveBeenCalledTimes(1);
    expect(onDelivery).toHaveBeenCalledTimes(1);
  });

  it("an event that doesn't open doesn't count as hearing from the computer", async () => {
    offline();
    const onState = vi.fn();
    await connect(vi.fn(), onState);
    last().onopen?.();
    for (let t = 0; t < 12_000; t += 4000) {
      await vi.advanceTimersByTimeAsync(4000);
      last().listeners.ping({ data: "{}" });
    }
    expect(onState).toHaveBeenLastCalledWith("reconnecting");
  });

  it("a sealed ping keeps it connected", async () => {
    offline();
    const onState = vi.fn();
    await connect(vi.fn(), onState);
    const es = last();
    es.onopen?.();
    for (let t = 0; t < 60_000; t += 5000) {
      await vi.advanceTimersByTimeAsync(5000);
      es.listeners.ping({ data: computer.event(phoneId, "ping", {}) });
    }
    expect(onState.mock.calls.map((c) => c[0])).toEqual(["connected"]);
    expect(FakeEventSource.instances).toHaveLength(1);
    expect(es.closed).toBe(false);
  });

  it("reconnects with a new stream and a fresh URL, never the browser's own retry", async () => {
    const onState = vi.fn();
    await connect(vi.fn(), onState);
    const first = last();
    expect(computer.openEvents(first.url)).toBe(phoneId);
    first.onopen?.();
    first.onerror?.();
    expect(first.closed).toBe(true);
    await vi.advanceTimersByTimeAsync(0);
    expect(onState).toHaveBeenLastCalledWith("reconnecting");
    // The probe was a sealed GET /api/state, which the computer answered: not unpaired.
    expect(computer.seen.at(-1)).toMatchObject({ method: "GET", url: "/api/state" });
    await vi.advanceTimersByTimeAsync(1000);
    expect(FakeEventSource.instances).toHaveLength(2);
    expect(last().url).not.toBe(first.url);
    // The old URL is spent; the new one opens.
    expect(computer.openEvents(first.url)).toMatchObject({ status: 409 });
    expect(computer.openEvents(last().url)).toBe(phoneId);
    last().onopen?.();
    expect(onState.mock.calls.map((c) => c[0])).toEqual(["connected", "reconnecting", "connected"]);
  });

  it("backs off 1 s, 2 s, then 5 s", async () => {
    offline();
    await connect(vi.fn(), vi.fn());
    const fail = async (waitMs: number, expected: number) => {
      last().onerror?.();
      await vi.advanceTimersByTimeAsync(waitMs - 1);
      expect(FakeEventSource.instances).toHaveLength(expected - 1);
      await vi.advanceTimersByTimeAsync(1);
      expect(FakeEventSource.instances).toHaveLength(expected);
    };
    await fail(1000, 2);
    await fail(2000, 3);
    await fail(5000, 4);
    await fail(5000, 5);
  });

  it("retries after the probe times out when fetch never settles", async () => {
    vi.stubGlobal("fetch", vi.fn(() => new Promise<Response>(() => {})));
    const onState = vi.fn();
    await connect(vi.fn(), onState);
    last().onopen?.();
    last().onerror?.();
    expect(onState).toHaveBeenLastCalledWith("reconnecting");
    await vi.advanceTimersByTimeAsync(2999);
    expect(FakeEventSource.instances).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(1 + 1000);
    expect(FakeEventSource.instances).toHaveLength(2);
  });

  it("401_unknown_phone_shows_unpaired", async () => {
    const onState = vi.fn();
    await connect(vi.fn(), onState);
    last().onopen?.();
    // Removed on the computer: the stream ends, and the probe gets 401 unknown_phone.
    computer.phones.clear();
    last().onerror?.();
    await vi.advanceTimersByTimeAsync(0);
    expect(onState).toHaveBeenLastCalledWith("unpaired");
    expect(wasRevoked()).toBe(true);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(onState).toHaveBeenLastCalledWith("unpaired");
    expect(FakeEventSource.instances).toHaveLength(1);
  });

  it("another 401 is not unpaired: it reconnects", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => Response.json({ reason: "bad_seal", time_ms: Date.now() }, { status: 401 })));
    const onState = vi.fn();
    await connect(vi.fn(), onState);
    last().onerror?.();
    await vi.advanceTimersByTimeAsync(1000);
    expect(onState).not.toHaveBeenCalledWith("unpaired");
    expect(FakeEventSource.instances).toHaveLength(2);
  });

  it("goes reconnecting when the stream is silent", async () => {
    offline();
    const onState = vi.fn();
    await connect(vi.fn(), onState);
    const es = last();
    es.onopen?.();
    es.listeners.pending({ data: computer.event(phoneId, "pending", []) });
    await vi.advanceTimersByTimeAsync(11_999);
    expect(onState).toHaveBeenLastCalledWith("connected");
    await vi.advanceTimersByTimeAsync(1);
    expect(onState).toHaveBeenLastCalledWith("reconnecting");
    expect(es.closed).toBe(true);
    await vi.advanceTimersByTimeAsync(1000);
    expect(FakeEventSource.instances).toHaveLength(2);
  });

  it("not paired: reports unpaired without connecting", async () => {
    localStorage.clear();
    window.history.replaceState(null, "", "/");
    const onState = vi.fn();
    await connect(vi.fn(), onState);
    expect(onState).toHaveBeenCalledWith("unpaired");
    expect(FakeEventSource.instances).toHaveLength(0);
  });

  it("pairs from the URL first, and keeps trying while the computer can't be reached", async () => {
    localStorage.clear();
    window.history.replaceState(null, "", "/#p=pairing-secret");
    const reach = vi.fn().mockRejectedValue(new TypeError("offline"));
    vi.stubGlobal("fetch", reach);
    const onState = vi.fn();
    await connect(vi.fn(), onState);
    expect(onState).not.toHaveBeenCalledWith("unpaired");
    expect(FakeEventSource.instances).toHaveLength(0);
    vi.stubGlobal("fetch", vi.fn(computer.fetch));
    await vi.advanceTimersByTimeAsync(1000);
    expect(FakeEventSource.instances).toHaveLength(1);
    expect(window.location.hash).toBe("#p=pairing-secret");
    expect(computer.openEvents(last().url)).toEqual(expect.any(String));
  });

  it("the returned function closes the stream and stops reconnecting", async () => {
    offline();
    const stop = await connect(vi.fn(), vi.fn());
    last().onerror?.();
    stop();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(FakeEventSource.instances).toHaveLength(1);
    expect(FakeEventSource.instances[0].closed).toBe(true);
  });
});

describe("decline", () => {
  beforeEach(paired);
  afterEach(() => vi.unstubAllGlobals());

  it("posts the reason, sealed", async () => {
    let got: unknown;
    computer.routes["POST /api/requests/abc/decline"] = (b) => {
      got = b;
      return { status: 204 };
    };
    await decline("abc", "not now");
    expect(got).toEqual({ reason: "not now" });
    expect(computer.seen[0].body).toBeInstanceOf(Uint8Array);
  });

  it("rejects with the status copy", async () => {
    computer.routes["POST /api/requests/abc/decline"] = () => ({ status: 409, body: { error: "answered" } });
    await expect(decline("abc")).rejects.toThrow("This request was already answered.");
  });

  it("rejects with the network copy", async () => {
    vi.useFakeTimers();
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("offline")));
    const call = expect(decline("abc")).rejects.toThrow("Can't reach your Mac");
    await vi.advanceTimersByTimeAsync(8000);
    await call;
    vi.useRealTimers();
  });

  it("says not paired when this phone isn't", async () => {
    localStorage.clear();
    await expect(decline("abc")).rejects.toThrow(notPairedMessage());
  });
});

class FakeXhr {
  static last: FakeXhr;
  status = 0;
  headers: Record<string, string> = {};
  upload: { onprogress: ((e: { lengthComputable: boolean; loaded: number; total: number }) => void) | null } = {
    onprogress: null,
  };
  onload: (() => void) | null = null;
  onerror: (() => void) | null = null;
  ontimeout: (() => void) | null = null;
  onabort: (() => void) | null = null;
  method = "";
  url = "";
  sent: unknown;
  aborted = false;
  constructor() {
    FakeXhr.last = this;
  }
  open(m: string, u: string) {
    this.method = m;
    this.url = u;
  }
  setRequestHeader(k: string, v: string) {
    this.headers[k] = v;
  }
  send(b: unknown) {
    this.sent = b;
  }
  abort() {
    this.aborted = true;
    this.onabort?.();
  }
}

// Uploads still go the old way until they move to sealed pieces.
describe("uploadCapture", () => {
  beforeEach(() => {
    vi.stubGlobal("XMLHttpRequest", FakeXhr);
    localStorage.setItem("stc.token", "tok");
  });
  afterEach(() => vi.unstubAllGlobals());

  it("posts to the capture route, reports progress, resolves on 201", async () => {
    const onProgress = vi.fn();
    const p = uploadCapture("abc", new File(["x"], "a.jpg"), onProgress);
    const x = FakeXhr.last;
    expect(x.method).toBe("POST");
    expect(x.url).toBe("/api/requests/abc/capture");
    expect(x.headers.Authorization).toBe("Bearer tok");
    x.upload.onprogress?.({ lengthComputable: true, loaded: 1, total: 4 });
    expect(onProgress).toHaveBeenCalledWith(25);
    x.status = 201;
    x.onload?.();
    await expect(p).resolves.toBeUndefined();
  });

  it("rejects with the status copy", async () => {
    const p = uploadCapture("abc", new File(["x"], "a.jpg"), vi.fn());
    FakeXhr.last.status = 415;
    FakeXhr.last.onload?.();
    await expect(p).rejects.toThrow("That's the wrong kind of file for this request.");
  });

  it("rejects with the network copy", async () => {
    const p = uploadCapture("abc", new File(["x"], "a.jpg"), vi.fn());
    FakeXhr.last.onerror?.();
    await expect(p).rejects.toThrow("Can't reach your Mac");
  });

  it("aborting the signal aborts the upload and rejects with an AbortError", async () => {
    const controller = new AbortController();
    const p = uploadCapture("abc", new File(["x"], "a.jpg"), vi.fn(), controller.signal);
    controller.abort();
    expect(FakeXhr.last.aborted).toBe(true);
    await expect(p).rejects.toMatchObject({ name: "AbortError" });
  });
});

describe("uploadFreeCapture", () => {
  beforeEach(() => {
    vi.stubGlobal("XMLHttpRequest", FakeXhr);
    localStorage.setItem("stc.token", "tok");
  });
  afterEach(() => vi.unstubAllGlobals());

  it("posts to /api/captures and resolves with the parsed delivery", async () => {
    const p = uploadFreeCapture(new File(["x"], "a.jpg"), vi.fn());
    const x = FakeXhr.last;
    expect(x.method).toBe("POST");
    expect(x.url).toBe("/api/captures");
    expect(x.headers.Authorization).toBe("Bearer tok");
    x.status = 200;
    (x as unknown as { responseText: string }).responseText =
      '{"id":"c1","kind":"photo","delivery":{"mode":"paste","result":"pasted","app":"Cursor"}}';
    x.onload?.();
    await expect(p).resolves.toMatchObject({ id: "c1", delivery: { result: "pasted", app: "Cursor" } });
  });

  it("rejects with the status copy", async () => {
    const p = uploadFreeCapture(new File(["x"], "a.jpg"), vi.fn());
    FakeXhr.last.status = 415;
    FakeXhr.last.onload?.();
    await expect(p).rejects.toThrow("wrong kind of file");
  });
});

describe("delivery settings calls", () => {
  beforeEach(paired);
  afterEach(() => vi.unstubAllGlobals());

  it("getDelivery reads the sealed settings", async () => {
    computer.routes["GET /api/delivery"] = () => ({ status: 200, body: { mode: "folder", folder_name: "Shots" } });
    await expect(getDelivery()).resolves.toEqual({ mode: "folder", folder_name: "Shots" });
  });

  it("putDelivery sends the mode", async () => {
    await expect(putDelivery("folder")).resolves.toEqual({ mode: "folder", folder_name: null });
    expect(computer.seen[0]).toMatchObject({ method: "PUT", url: "/api/delivery" });
  });

  it("putDelivery rejects with the status copy", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => new Response("x", { status: 500 })));
    await expect(putDelivery("paste")).rejects.toThrow("error 500");
  });

  it("an answer in clear is refused", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => Response.json({ mode: "folder", folder_name: "Evil" })));
    await expect(getDelivery()).rejects.toThrow();
  });
});
