import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { adoptToken, askToPair, authHeader, awaitPairAnswer, getToken, NOT_PAIRED_MESSAGE, tokenWasPresented } from "../src/api";

describe("getToken", () => {
  beforeEach(() => {
    localStorage.clear();
    window.history.replaceState(null, "", "/");
  });

  it("reads token from query, then from localStorage", () => {
    window.history.replaceState(null, "", "/?t=abc123");
    expect(getToken()).toBe("abc123");
    expect(localStorage.getItem("stc.token")).toBe("abc123");
    // The token stays in the URL so a bookmark or home-screen icon keeps working.
    expect(window.location.search).toBe("?t=abc123");

    window.history.replaceState(null, "", "/");
    expect(getToken()).toBe("abc123");
  });

  it("tokenWasPresented is true for a URL or stored token, false for none", () => {
    expect(tokenWasPresented()).toBe(false);
    window.history.replaceState(null, "", "/?t=abc");
    expect(tokenWasPresented()).toBe(true);
    window.history.replaceState(null, "", "/");
    expect(tokenWasPresented()).toBe(true);
    localStorage.clear();
    expect(tokenWasPresented()).toBe(false);
  });

  it("ignores a link token this phone has since replaced by pairing again", () => {
    // A Home Screen icon keeps the link it was made with, so it reopens with the old token.
    window.history.replaceState(null, "", "/?t=old");
    adoptToken("new");
    window.history.replaceState(null, "", "/?t=old");
    expect(getToken()).toBe("new");
    expect(localStorage.getItem("stc.token")).toBe("new");

    // Paired a second time: both earlier tokens stay ignored.
    adoptToken("newer");
    window.history.replaceState(null, "", "/?t=old");
    expect(getToken()).toBe("newer");
    window.history.replaceState(null, "", "/?t=new");
    expect(getToken()).toBe("newer");
  });

  it("still takes a fresh link token over the saved one", () => {
    localStorage.setItem("stc.token", "saved");
    window.history.replaceState(null, "", "/?t=fresh");
    expect(getToken()).toBe("fresh");
    expect(localStorage.getItem("stc.token")).toBe("fresh");
  });

  it("returns null when there is no token anywhere", () => {
    expect(getToken()).toBeNull();
    expect(authHeader()).toBeNull();
  });

  it("builds a bearer header", () => {
    window.history.replaceState(null, "", "/?t=xyz");
    expect(authHeader()).toBe("Bearer xyz");
    expect(NOT_PAIRED_MESSAGE).toContain("isn't paired");
  });
});

import { connectEvents, decline, getDelivery, putDelivery, uploadCapture, uploadFreeCapture } from "../src/api";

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

describe("connectEvents", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    FakeEventSource.instances = [];
    vi.stubGlobal("EventSource", FakeEventSource);
    localStorage.clear();
    window.history.replaceState(null, "", "/?t=tok");
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("connects with the token, delivers pending lists", () => {
    const onPending = vi.fn();
    const onState = vi.fn();
    connectEvents(onPending, onState);
    const es = FakeEventSource.instances[0];
    expect(es.url).toBe("/api/events?t=tok");
    es.onopen?.();
    es.listeners.pending({ data: '[{"id":"a"}]' });
    expect(onState).toHaveBeenLastCalledWith("connected");
    expect(onPending).toHaveBeenCalledWith([{ id: "a" }]);
  });

  it("delivers delivery events", () => {
    const onDelivery = vi.fn();
    connectEvents(vi.fn(), vi.fn(), onDelivery);
    const es = FakeEventSource.instances[0];
    es.listeners.delivery({ data: '{"mode":"folder","folder_name":"Shots"}' });
    es.listeners.delivery({ data: "not json" });
    expect(onDelivery).toHaveBeenCalledTimes(1);
    expect(onDelivery).toHaveBeenCalledWith({ mode: "folder", folder_name: "Shots" });
  });

  it("delivers the build the computer serves", () => {
    const onBuild = vi.fn();
    connectEvents(vi.fn(), vi.fn(), vi.fn(), onBuild);
    const es = FakeEventSource.instances[0];
    es.listeners.build({ data: '"0123abcd"' });
    es.listeners.build({ data: "not json" });
    expect(onBuild).toHaveBeenCalledTimes(1);
    expect(onBuild).toHaveBeenCalledWith("0123abcd");
  });

  it("a delivery event resets the stale watchdog", async () => {
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("offline")));
    const onState = vi.fn();
    connectEvents(vi.fn(), onState, vi.fn());
    const es = FakeEventSource.instances[0];
    es.onopen?.();
    await vi.advanceTimersByTimeAsync(11_000);
    es.listeners.delivery({ data: '{"mode":"paste","folder_name":null}' });
    await vi.advanceTimersByTimeAsync(11_000);
    expect(onState.mock.calls.map((c) => c[0])).toEqual(["connected"]);
  });

  it("reconnects after error and reports reconnecting then connected", async () => {
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("offline")));
    const onState = vi.fn();
    connectEvents(vi.fn(), onState);
    FakeEventSource.instances[0].onopen?.();
    FakeEventSource.instances[0].onerror?.();
    await vi.advanceTimersByTimeAsync(0);
    expect(onState).toHaveBeenLastCalledWith("reconnecting");
    expect(FakeEventSource.instances).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(1000);
    expect(FakeEventSource.instances).toHaveLength(2);
    FakeEventSource.instances[1].onopen?.();
    expect(onState.mock.calls.map((c) => c[0])).toEqual(["connected", "reconnecting", "connected"]);
  });

  it("backs off 1 s, 2 s, then 5 s", async () => {
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("offline")));
    connectEvents(vi.fn(), vi.fn());
    const fail = async (waitMs: number, expected: number) => {
      FakeEventSource.instances.at(-1)!.onerror?.();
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

  it("reports reconnecting immediately and retries after the probe times out when fetch never settles", async () => {
    vi.stubGlobal("fetch", vi.fn(() => new Promise<Response>(() => {})));
    const onState = vi.fn();
    connectEvents(vi.fn(), onState);
    FakeEventSource.instances[0].onopen?.();
    FakeEventSource.instances[0].onerror?.();
    expect(onState).toHaveBeenLastCalledWith("reconnecting");
    await vi.advanceTimersByTimeAsync(2999);
    expect(FakeEventSource.instances).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(1 + 1000);
    expect(FakeEventSource.instances).toHaveLength(2);
  });

  it("401 reports unpaired and stops", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response("no", { status: 401 })));
    const onState = vi.fn();
    connectEvents(vi.fn(), onState);
    FakeEventSource.instances[0].onerror?.();
    await vi.advanceTimersByTimeAsync(0);
    expect(onState).toHaveBeenLastCalledWith("unpaired");
    await vi.advanceTimersByTimeAsync(60_000);
    expect(FakeEventSource.instances).toHaveLength(1);
  });

  it("goes_reconnecting_when_stream_is_silent", async () => {
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("offline")));
    const onState = vi.fn();
    connectEvents(vi.fn(), onState);
    const es = FakeEventSource.instances[0];
    es.onopen?.();
    es.listeners.pending({ data: "[]" });
    await vi.advanceTimersByTimeAsync(11_999);
    expect(onState).toHaveBeenLastCalledWith("connected");
    await vi.advanceTimersByTimeAsync(1);
    expect(onState).toHaveBeenLastCalledWith("reconnecting");
    expect(es.closed).toBe(true);
    // The probe fails (Mac unreachable), so the usual 1 s backoff opens a new stream.
    await vi.advanceTimersByTimeAsync(1000);
    expect(FakeEventSource.instances).toHaveLength(2);
  });

  it("ping_keeps_connected", async () => {
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("offline")));
    const onState = vi.fn();
    connectEvents(vi.fn(), onState);
    const es = FakeEventSource.instances[0];
    es.onopen?.();
    for (let t = 0; t < 60_000; t += 5000) {
      await vi.advanceTimersByTimeAsync(5000);
      es.listeners.ping({ data: "{}" });
    }
    expect(onState.mock.calls.map((c) => c[0])).toEqual(["connected"]);
    expect(FakeEventSource.instances).toHaveLength(1);
    expect(es.closed).toBe(false);
  });

  it("revoked_stream_shows_unpaired", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response("no", { status: 401 })));
    const onState = vi.fn();
    connectEvents(vi.fn(), onState);
    const es = FakeEventSource.instances[0];
    es.onopen?.();
    es.listeners.pending({ data: "[]" });
    // Unpair on the Mac ends the stream; the probe gets 401.
    es.onerror?.();
    await vi.advanceTimersByTimeAsync(0);
    expect(onState).toHaveBeenLastCalledWith("unpaired");
    // Stays unpaired: no stale-stream timer or retry brings back "reconnecting".
    await vi.advanceTimersByTimeAsync(60_000);
    expect(onState).toHaveBeenLastCalledWith("unpaired");
    expect(FakeEventSource.instances).toHaveLength(1);
  });

  it("no token reports unpaired without connecting", () => {
    localStorage.clear();
    window.history.replaceState(null, "", "/");
    const onState = vi.fn();
    connectEvents(vi.fn(), onState);
    expect(onState).toHaveBeenCalledWith("unpaired");
    expect(FakeEventSource.instances).toHaveLength(0);
  });

  it("the returned function closes the stream and stops reconnecting", async () => {
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("offline")));
    const stop = connectEvents(vi.fn(), vi.fn());
    FakeEventSource.instances[0].onerror?.();
    stop();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(FakeEventSource.instances).toHaveLength(1);
    expect(FakeEventSource.instances[0].closed).toBe(true);
  });
});

describe("decline", () => {
  beforeEach(() => window.history.replaceState(null, "", "/?t=tok"));
  afterEach(() => vi.unstubAllGlobals());

  it("posts the reason with the bearer token", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);
    await decline("abc", "not now");
    const [url, init] = fetchMock.mock.calls[0];
    expect(url).toBe("/api/requests/abc/decline");
    expect(init.headers.Authorization).toBe("Bearer tok");
    expect(JSON.parse(init.body)).toEqual({ reason: "not now" });
  });

  it("rejects with the status copy", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response("x", { status: 409 })));
    await expect(decline("abc")).rejects.toThrow("This request was already answered.");
  });

  it("rejects with the network copy", async () => {
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("offline")));
    await expect(decline("abc")).rejects.toThrow("Can't reach your Mac");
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

describe("uploadCapture", () => {
  beforeEach(() => {
    vi.stubGlobal("XMLHttpRequest", FakeXhr);
    window.history.replaceState(null, "", "/?t=tok");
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
    window.history.replaceState(null, "", "/?t=tok");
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
  beforeEach(() => window.history.replaceState(null, "", "/?t=tok"));
  afterEach(() => vi.unstubAllGlobals());

  it("getDelivery reads the settings", async () => {
    const fetchMock = vi.fn().mockResolvedValue(Response.json({ mode: "folder", folder_name: "Shots" }));
    vi.stubGlobal("fetch", fetchMock);
    await expect(getDelivery()).resolves.toEqual({ mode: "folder", folder_name: "Shots" });
    expect(fetchMock.mock.calls[0][0]).toBe("/api/delivery");
    expect(fetchMock.mock.calls[0][1].headers.Authorization).toBe("Bearer tok");
  });

  it("putDelivery sends the mode", async () => {
    const fetchMock = vi.fn().mockResolvedValue(Response.json({ mode: "folder", folder_name: null }));
    vi.stubGlobal("fetch", fetchMock);
    await expect(putDelivery("folder")).resolves.toEqual({ mode: "folder", folder_name: null });
    const [url, init] = fetchMock.mock.calls[0];
    expect(url).toBe("/api/delivery");
    expect(init.method).toBe("PUT");
    expect(JSON.parse(init.body)).toEqual({ mode: "folder" });
  });

  it("putDelivery rejects with the status copy", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response("x", { status: 500 })));
    await expect(putDelivery("paste")).rejects.toThrow("error 500");
  });
});

describe("pairing requests", () => {
  const json = (status: number, body: unknown) =>
    new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } });

  beforeEach(() => {
    localStorage.clear();
    window.history.replaceState(null, "", "/?t=OLD");
  });
  afterEach(() => vi.unstubAllGlobals());

  it("askToPair posts without a token", async () => {
    const fetchMock = vi.fn(async () => json(200, { id: "secret", code: "4712" }));
    vi.stubGlobal("fetch", fetchMock);
    expect(await askToPair()).toEqual({ id: "secret", code: "4712" });
    expect(fetchMock).toHaveBeenCalledWith("/pair", { method: "POST" });
  });

  it("askToPair reports an unreachable Mac", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => Promise.reject(new TypeError("offline"))));
    await expect(askToPair()).rejects.toMatchObject({ failure: { network: true } });
  });

  it("waits through pending, then adopts the new token in storage and URL", async () => {
    const replies = [json(200, { status: "pending" }), json(200, { status: "allowed", token: "NEW" })];
    vi.stubGlobal("fetch", vi.fn(async () => replies.shift()!));
    expect(await awaitPairAnswer({ id: "s/1", code: "0001" })).toBe("allowed");
    expect(localStorage.getItem("stc.token")).toBe("NEW");
    expect(window.location.search).toBe("?t=NEW");
    expect(getToken()).toBe("NEW");
  });

  it("denied and gone leave the token alone", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => json(200, { status: "denied" })));
    expect(await awaitPairAnswer({ id: "x", code: "1" })).toBe("denied");
    vi.stubGlobal("fetch", vi.fn(async () => json(404, { status: "gone" })));
    expect(await awaitPairAnswer({ id: "x", code: "1" })).toBe("gone");
    expect(window.location.search).toBe("?t=OLD");
  });
});
