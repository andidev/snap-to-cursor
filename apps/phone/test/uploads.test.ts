// Uploads in pieces, against a fake computer that opens every piece with the documented
// associated data (apps/desktop/src-tauri/src/phone_auth.rs), so a wrong layout fails here.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { uploadCapture, uploadFreeCapture } from "../src/api";
import { ApiError } from "../src/errors";
import { pairFromUrl } from "../src/session";
import { IN_FLIGHT, PIECE_BYTES } from "../src/uploads";
import { FakeComputer, PIECE_BYTES as COMPUTER_PIECE_BYTES, xhrOver, type XhrInit } from "./fakeComputer";

let computer: FakeComputer;
/** Every request the page tried, reached the computer or not: "METHOD url". */
let attempts: string[];
/** The Wi-Fi is off: nothing reaches the computer. */
let down: boolean;
/** Reaches the computer, but its answer is lost on the way back. */
let loseAnswer: (method: string, url: string) => boolean;
/** Pieces wait here until a test lets them go on. */
let holdPieces: boolean;
/** Other calls that wait in `held` too. */
let holdCall: (method: string, url: string) => boolean;
let held: { url: string; go: () => void; drop: () => void; progress: () => void }[];

async function net(url: string, init: XhrInit = {}): Promise<Response> {
  const method = (init.method ?? "GET").toUpperCase();
  attempts.push(`${method} ${url}`);
  const sent = Date.now();
  if ((holdPieces && method === "PUT") || holdCall(method, url)) {
    await new Promise<void>((resolve, reject) => {
      const entry = {
        url,
        go: () => resolve(),
        drop: () => reject(new TypeError("Load failed")),
        // Bytes of the piece went out: only pieces report it.
        progress: () => init.progress?.(),
      };
      held.push(entry);
      init.signal?.addEventListener("abort", () => {
        held = held.filter((h) => h !== entry);
        reject(new DOMException("Aborted", "AbortError"));
      });
    });
  }
  if (down) throw new TypeError("Load failed");
  // The computer checks a piece's time from its headers, as they arrive, not once its body is in.
  const slow = method === "PUT" ? Date.now() - sent : 0;
  computer.clockOffset -= slow;
  let res: Response;
  try {
    res = await computer.fetch(url, init);
  } finally {
    computer.clockOffset += slow;
  }
  if (loseAnswer(method, url)) throw new TypeError("Load failed");
  return res;
}

/** Lets the held piece for `url` (or the first one) go on. */
function release(match?: string) {
  const i = match ? held.findIndex((h) => h.url.endsWith(match)) : 0;
  const [h] = held.splice(i, 1);
  h.go();
}

/** Lets every promise chain that is ready run, without moving the clock. */
async function settle() {
  for (let i = 0; i < 30; i++) await vi.advanceTimersByTimeAsync(0);
}

/** A file whose pieces all differ, so a piece put in the wrong place shows. */
function file(size: number, name = "clip.mov", type = "video/quicktime"): File {
  const bytes = new Uint8Array(size);
  for (let i = 0; i < size; i++) bytes[i] = (i + Math.floor(i / PIECE_BYTES) * 13) & 255;
  return new File([bytes], name, { type });
}

async function bytesOf(f: File) {
  return new Uint8Array(await f.arrayBuffer());
}

const pieceAttempts = (n: number) => attempts.filter((a) => a.startsWith("PUT ") && a.endsWith(`/${n}`)).length;

function setVisibility(state: "visible" | "hidden") {
  Object.defineProperty(document, "visibilityState", { configurable: true, get: () => state });
  document.dispatchEvent(new Event("visibilitychange"));
}

beforeEach(async () => {
  localStorage.clear();
  computer = new FakeComputer();
  attempts = [];
  down = false;
  loseAnswer = () => false;
  holdPieces = false;
  holdCall = () => false;
  held = [];
  vi.stubGlobal("fetch", vi.fn(computer.fetch));
  window.history.replaceState(null, "", "/#p=pairing-secret");
  await pairFromUrl();
  vi.stubGlobal("fetch", vi.fn(net));
  // Pieces go through XMLHttpRequest; it sends through the stubbed fetch, so a test's fetch
  // stub covers them too.
  vi.stubGlobal("XMLHttpRequest", xhrOver((url, init) => fetch(url, init)));
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  setVisibility("visible");
});

describe("uploads in pieces", () => {
  it("uses the computer's piece size, two at a time", () => {
    expect(PIECE_BYTES).toBe(COMPUTER_PIECE_BYTES);
    expect(IN_FLIGHT).toBe(2);
  });

  // Seals three real 4 MiB pieces: well under 5 s here, sometimes over it on CI runners.
  it("sends_pieces_two_at_a_time_and_finishes", async () => {
    holdPieces = true;
    const f = file(2 * PIECE_BYTES + 1000);
    const p = uploadFreeCapture(f, vi.fn());
    await settle();
    // Created, then two pieces in flight and the third waiting for a free slot.
    expect(attempts[0]).toBe("POST /api/uploads");
    expect(held.map((h) => h.url.split("/").at(-1))).toEqual(["0", "1"]);
    release("/0");
    await settle();
    expect(held.map((h) => h.url.split("/").at(-1))).toEqual(["1", "2"]);
    release("/2");
    release("/1");
    await settle();
    await expect(p).resolves.toEqual({
      id: "capture-1",
      kind: "photo",
      delivery: { mode: "paste", result: "pasted", app: "Cursor" },
    });
    expect(computer.finished).toHaveLength(1);
    expect(computer.finished[0]).toMatchObject({ name: "clip.mov", type: "video/quicktime", requestId: undefined });
    expect(computer.finished[0].bytes).toEqual(await bytesOf(f));
    // Pieces carry no X-Seal and travel sealed, never in clear.
    const puts = computer.seen.filter((s) => s.method === "PUT");
    expect(puts).toHaveLength(3);
    for (const put of puts) {
      expect(put.headers["X-Seal"]).toBeUndefined();
      expect(put.headers["Content-Type"]).toBe("application/octet-stream");
      expect((put.body as Uint8Array).length).toBeGreaterThan(40);
    }
    expect((puts[0].body as Uint8Array).subarray(24, 64)).not.toEqual((await bytesOf(f)).subarray(0, 40));
    expect(computer.uploads.size).toBe(0);
  }, 30_000);

  it("answers an agent's request with its id", async () => {
    const f = file(1000, "a.jpg", "image/jpeg");
    const p = uploadCapture("req-1", f, vi.fn());
    await settle();
    await expect(p).resolves.toBeUndefined();
    expect(computer.finished[0]).toMatchObject({ name: "a.jpg", type: "image/jpeg", requestId: "req-1" });
  });

  it("a request answered or gone meanwhile rejects with its copy", async () => {
    computer.routes["POST /api/uploads"] = () => ({ status: 409, body: "answered" });
    const p = uploadCapture("req-1", file(10), vi.fn());
    const caught = p.catch((e: unknown) => e);
    await settle();
    expect(await caught).toMatchObject({ failure: { status: 409 } });
  });

  it("a_failed_piece_is_retried_after_1_2_5_seconds", async () => {
    const onWaiting = vi.fn();
    // Create goes through; every piece attempt fails until the network is back.
    vi.mocked(fetch).mockImplementation(async (url, init) => {
      if ((init?.method ?? "GET") === "PUT") {
        attempts.push(`PUT ${String(url)}`);
        throw new TypeError("Load failed");
      }
      return net(String(url), init);
    });
    const q = uploadFreeCapture(file(1000), vi.fn(), undefined, onWaiting);
    await settle();
    expect(pieceAttempts(0)).toBe(1);
    expect(onWaiting).toHaveBeenLastCalledWith(true);
    await vi.advanceTimersByTimeAsync(999);
    expect(pieceAttempts(0)).toBe(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(pieceAttempts(0)).toBe(2);
    await vi.advanceTimersByTimeAsync(1999);
    expect(pieceAttempts(0)).toBe(2);
    await vi.advanceTimersByTimeAsync(1);
    expect(pieceAttempts(0)).toBe(3);
    await vi.advanceTimersByTimeAsync(5000);
    expect(pieceAttempts(0)).toBe(4);
    await vi.advanceTimersByTimeAsync(5000);
    expect(pieceAttempts(0)).toBe(5);
    await vi.advanceTimersByTimeAsync(4999);
    expect(pieceAttempts(0)).toBe(5);

    // The network is back: the next retry goes through and the card stops waiting.
    vi.mocked(fetch).mockImplementation(net as typeof fetch);
    await vi.advanceTimersByTimeAsync(1);
    await settle();
    await expect(q).resolves.toBeTruthy();
    expect(onWaiting).toHaveBeenLastCalledWith(false);
    expect(computer.finished).toHaveLength(1);
  });

  // Four minutes of retries each encrypt a real 4 MiB piece: ~3 s here, longer on CI runners.
  it("after_a_drop_it_continues_from_the_missing_pieces", async () => {
    // Review Focus 2: Wi-Fi lost mid-video, then the screen locked; back within 10 minutes it
    // continues from the pieces the computer is missing, not from the start.
    holdPieces = true;
    const onWaiting = vi.fn();
    const onProgress = vi.fn();
    const f = file(3 * PIECE_BYTES);
    const p = uploadFreeCapture(f, onProgress, undefined, onWaiting);
    await settle();
    release("/0");
    await settle();
    expect(onProgress).toHaveBeenLastCalledWith(33);

    // Piece 1 reaches the computer but its answer is lost; piece 2 never gets there.
    loseAnswer = (method, url) => method === "PUT" && url.endsWith("/1");
    release("/1");
    await settle();
    down = true;
    loseAnswer = () => false;
    holdPieces = false;
    release("/2");
    await settle();
    expect(onWaiting).toHaveBeenLastCalledWith(true);
    expect(computer.uploads.values().next().value!.pieces.has(1)).toBe(true);

    // The screen locks for four minutes (iOS pauses the page; retries keep failing meanwhile).
    setVisibility("hidden");
    await vi.advanceTimersByTimeAsync(4 * 60_000);
    down = false;
    const before = attempts.length;
    setVisibility("visible");
    await settle();

    // At once, without waiting for the next retry: it asks what arrived, and sends only piece 2.
    expect(attempts.slice(before)[0]).toMatch(/^GET \/api\/uploads\/upload-\d+$/);
    expect(attempts.slice(before).filter((a) => a.startsWith("PUT "))).toEqual([expect.stringMatching(/\/2$/)]);
    await expect(p).resolves.toBeTruthy();
    expect(pieceAttempts(0)).toBe(1);
    // Piece 1 reached the computer once (its retries while the Wi-Fi was off never got there).
    expect(computer.seen.filter((s) => s.method === "PUT" && s.url.endsWith("/1"))).toHaveLength(1);
    expect(computer.finished[0].bytes).toEqual(await bytesOf(f));
    expect(onWaiting).toHaveBeenLastCalledWith(false);
    expect(onProgress).toHaveBeenLastCalledWith(100);
  }, 30_000);

  it("after_ten_minutes_it_offers_send_again", async () => {
    const onWaiting = vi.fn();
    const p = uploadFreeCapture(file(1000), vi.fn(), undefined, onWaiting);
    const caught = p.catch((e: unknown) => e);
    down = true;
    await settle();
    await vi.advanceTimersByTimeAsync(9 * 60_000 + 59_000);
    expect(onWaiting).toHaveBeenLastCalledWith(true);
    let settled = false;
    void caught.then(() => (settled = true));
    await settle();
    expect(settled).toBe(false);
    await vi.advanceTimersByTimeAsync(1000);
    await settle();
    const err = await caught;
    expect(err).toBeInstanceOf(ApiError);
    expect(err).toMatchObject({ failure: { expired: true }, message: "Couldn't finish sending" });
  });

  it("an upload the computer no longer has is expired, not retried", async () => {
    holdPieces = true;
    const p = uploadFreeCapture(file(2 * PIECE_BYTES), vi.fn());
    const caught = p.catch((e: unknown) => e);
    await settle();
    computer.uploads.clear();
    release("/0");
    await settle();
    expect(await caught).toMatchObject({ failure: { expired: true } });
    expect(held).toEqual([]);
  });

  it("cancel_deletes_the_upload", async () => {
    holdPieces = true;
    const controller = new AbortController();
    const p = uploadFreeCapture(file(3 * PIECE_BYTES), vi.fn(), controller.signal);
    const caught = p.catch((e: unknown) => e);
    await settle();
    expect(held).toHaveLength(2);
    expect(computer.uploads.size).toBe(1);
    controller.abort();
    await settle();
    expect(await caught).toMatchObject({ name: "AbortError" });
    // Both pieces in flight were stopped, nothing else was sent, and the computer dropped it.
    expect(held).toEqual([]);
    expect(attempts.filter((a) => a.startsWith("PUT "))).toHaveLength(2);
    expect(attempts.at(-1)).toMatch(/^DELETE \/api\/uploads\/upload-\d+$/);
    expect(computer.uploads.size).toBe(0);
    expect(computer.finished).toEqual([]);
  });

  it("progress_counts_confirmed_pieces", async () => {
    holdPieces = true;
    const onProgress = vi.fn();
    const p = uploadFreeCapture(file(2 * PIECE_BYTES + PIECE_BYTES / 2), onProgress);
    await settle();
    // Two pieces in flight is not progress.
    expect(onProgress.mock.calls.flat().filter((n) => n > 0)).toEqual([]);
    release("/1");
    await settle();
    expect(onProgress).toHaveBeenLastCalledWith(40);
    release("/0");
    await settle();
    expect(onProgress).toHaveBeenLastCalledWith(80);
    release("/2");
    await settle();
    await p;
    expect(onProgress.mock.calls.flat().filter((n) => n > 0)).toEqual([40, 80, 100]);
  });

  it("a create that can't reach the computer is tried again", async () => {
    down = true;
    const onWaiting = vi.fn();
    const p = uploadFreeCapture(file(1000), vi.fn(), undefined, onWaiting);
    await settle();
    expect(attempts).toEqual(["POST /api/uploads"]);
    expect(onWaiting).toHaveBeenLastCalledWith(true);
    down = false;
    await vi.advanceTimersByTimeAsync(1000);
    await settle();
    await expect(p).resolves.toBeTruthy();
    expect(attempts.filter((a) => a === "POST /api/uploads")).toHaveLength(2);
  });

  it("a_lost_finish_then_finished_status_shows_the_real_answer", async () => {
    loseAnswer = (method, url) => method === "POST" && url.endsWith("/finish");
    const p = uploadFreeCapture(file(1000), vi.fn());
    await settle();
    loseAnswer = () => false;
    await vi.advanceTimersByTimeAsync(1000);
    await settle();
    // The status route kept what finish answered: the real delivery, delivered once.
    await expect(p).resolves.toEqual({
      id: "capture-1",
      kind: "photo",
      delivery: { mode: "paste", result: "pasted", app: "Cursor" },
    });
    expect(attempts.filter((a) => a.endsWith("/finish"))).toHaveLength(1);
    expect(computer.finished).toHaveLength(1);
  });

  it("a_finishing_status_waits_and_then_shows_the_answer", async () => {
    // Finish reached the computer, which is still delivering (making the agent JPEG, pasting)
    // when the phone, its answer lost, asks.
    loseAnswer = (method, url) => {
      if (method !== "POST" || !url.endsWith("/finish")) return false;
      computer.finishing.add(url.split("/")[3]);
      return true;
    };
    const onWaiting = vi.fn();
    const p = uploadFreeCapture(file(1000), vi.fn(), undefined, onWaiting);
    let settled = false;
    void p.then(() => (settled = true));
    await settle();
    loseAnswer = () => false;
    const statusAsks = () => attempts.filter((a) => /^GET \/api\/uploads\/[^/]+$/.test(a)).length;
    await vi.advanceTimersByTimeAsync(1000);
    await settle();
    expect(statusAsks()).toBe(1);
    expect(settled).toBe(false);
    expect(onWaiting).toHaveBeenLastCalledWith(true);
    await vi.advanceTimersByTimeAsync(2000);
    await settle();
    expect(statusAsks()).toBe(2);
    expect(settled).toBe(false);
    // Delivery ended: the next ask gets the real answer; finish was sent once.
    computer.finishing.clear();
    await vi.advanceTimersByTimeAsync(5000);
    await settle();
    await expect(p).resolves.toEqual({
      id: "capture-1",
      kind: "photo",
      delivery: { mode: "paste", result: "pasted", app: "Cursor" },
    });
    expect(statusAsks()).toBe(3);
    expect(attempts.filter((a) => a.endsWith("/finish"))).toHaveLength(1);
  });

  it("finishing counts as hearing from the computer: no give-up while it delivers", async () => {
    loseAnswer = (method, url) => {
      if (method !== "POST" || !url.endsWith("/finish")) return false;
      computer.finishing.add(url.split("/")[3]);
      return true;
    };
    const p = uploadFreeCapture(file(1000), vi.fn());
    const caught = p.catch((e: unknown) => e);
    let settled = false;
    void caught.then(() => (settled = true));
    await settle();
    loseAnswer = () => false;
    await vi.advanceTimersByTimeAsync(12 * 60_000);
    await settle();
    expect(settled).toBe(false);
    computer.finishing.clear();
    await vi.advanceTimersByTimeAsync(5000);
    await settle();
    expect(await caught).toMatchObject({ delivery: { result: "pasted" } });
  });

  it("a lost finish for a request resolves from the kept answer", async () => {
    loseAnswer = (method, url) => method === "POST" && url.endsWith("/finish");
    const p = uploadCapture("req-1", file(1000), vi.fn());
    await settle();
    loseAnswer = () => false;
    await vi.advanceTimersByTimeAsync(1000);
    await settle();
    await expect(p).resolves.toBeUndefined();
    expect(attempts.filter((a) => a.endsWith("/finish"))).toHaveLength(1);
  });

  it("a_lost_finish_then_404_is_expired_not_sent", async () => {
    // Finish lost as the Wi-Fi drops; meanwhile the computer forgot the upload (swept while the
    // phone was locked, or restarted). A 404 never counts as delivered.
    let failFinish = true;
    vi.mocked(fetch).mockImplementation(async (url, init) => {
      if (failFinish && String(url).endsWith("/finish")) {
        failFinish = false;
        attempts.push(`POST ${String(url)}`);
        throw new TypeError("Load failed");
      }
      return net(String(url), init);
    });
    const p = uploadFreeCapture(file(1000), vi.fn());
    const caught = p.catch((e: unknown) => e);
    await settle();
    computer.uploads.clear();
    computer.finishedAnswers.clear();
    await vi.advanceTimersByTimeAsync(1000);
    await settle();
    expect(await caught).toMatchObject({ failure: { expired: true } });
    expect(attempts.filter((a) => a.endsWith("/finish"))).toHaveLength(1);
    expect(computer.finished).toEqual([]);
  });

  it("a_hung_piece_times_out_and_retries", async () => {
    holdPieces = true;
    const onWaiting = vi.fn();
    const p = uploadFreeCapture(file(1000), vi.fn(), undefined, onWaiting);
    await settle();
    expect(held).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(29_999);
    expect(held).toHaveLength(1);
    expect(onWaiting).not.toHaveBeenCalled();
    holdPieces = false;
    await vi.advanceTimersByTimeAsync(1);
    await settle();
    // Nothing sent for 30 s: a network error, retried on the usual schedule.
    expect(held).toEqual([]);
    expect(onWaiting).toHaveBeenLastCalledWith(true);
    expect(pieceAttempts(0)).toBe(1);
    await vi.advanceTimersByTimeAsync(1000);
    await settle();
    await expect(p).resolves.toBeTruthy();
    expect(pieceAttempts(0)).toBe(2);
    expect(onWaiting).toHaveBeenLastCalledWith(false);
  });

  it("a_slow_piece_that_keeps_sending_is_not_cut_off", async () => {
    // A weak link: the piece takes 3 minutes, but bytes keep going out every 10 s.
    holdPieces = true;
    const onWaiting = vi.fn();
    const p = uploadFreeCapture(file(1000), vi.fn(), undefined, onWaiting);
    await settle();
    expect(held).toHaveLength(1);
    for (let i = 0; i < 18; i++) {
      await vi.advanceTimersByTimeAsync(10_000);
      held[0].progress();
    }
    expect(held).toHaveLength(1);
    expect(onWaiting).not.toHaveBeenCalled();
    release();
    await settle();
    await expect(p).resolves.toBeTruthy();
    expect(pieceAttempts(0)).toBe(1);
    expect(computer.finished).toHaveLength(1);
  });

  it("a_piece_that_stops_sending_for_30_s_is_stopped_and_retried", async () => {
    holdPieces = true;
    const onWaiting = vi.fn();
    const p = uploadFreeCapture(file(1000), vi.fn(), undefined, onWaiting);
    await settle();
    await vi.advanceTimersByTimeAsync(20_000);
    held[0].progress();
    // 30 s counts from the last bytes sent, not from the start.
    await vi.advanceTimersByTimeAsync(29_999);
    expect(held).toHaveLength(1);
    holdPieces = false;
    await vi.advanceTimersByTimeAsync(1);
    await settle();
    expect(held).toEqual([]);
    expect(onWaiting).toHaveBeenLastCalledWith(true);
    expect(pieceAttempts(0)).toBe(1);
    await vi.advanceTimersByTimeAsync(1000);
    await settle();
    await expect(p).resolves.toBeTruthy();
    expect(pieceAttempts(0)).toBe(2);
  });

  it("a_hung_status_call_times_out_after_30_s", async () => {
    // Small calls carry little data: a fixed 30 s, whatever happens meanwhile.
    holdCall = (method, url) => method === "POST" && url === "/api/uploads";
    const onWaiting = vi.fn();
    const p = uploadFreeCapture(file(1000), vi.fn(), undefined, onWaiting);
    await settle();
    expect(held).toHaveLength(1);
    held[0].progress();
    await vi.advanceTimersByTimeAsync(29_999);
    expect(held).toHaveLength(1);
    holdCall = () => false;
    await vi.advanceTimersByTimeAsync(1);
    await settle();
    expect(held).toEqual([]);
    expect(onWaiting).toHaveBeenLastCalledWith(true);
    await vi.advanceTimersByTimeAsync(1000);
    await settle();
    await expect(p).resolves.toBeTruthy();
    expect(attempts.filter((a) => a === "POST /api/uploads")).toHaveLength(2);
  });

  it("becoming_visible_aborts_stale_attempts", async () => {
    // A piece in flight when the screen locked may be stuck on a dead connection: on unlock it
    // is dropped and sent again at once, without waiting for its 30 s timeout.
    holdPieces = true;
    const p = uploadFreeCapture(file(1000), vi.fn());
    await settle();
    expect(held).toHaveLength(1);
    setVisibility("hidden");
    await vi.advanceTimersByTimeAsync(10_000);
    holdPieces = false;
    const before = attempts.length;
    setVisibility("visible");
    await settle();
    expect(held).toEqual([]);
    expect(attempts.slice(before)).toEqual([
      expect.stringMatching(/^GET \/api\/uploads\/upload-\d+$/),
      expect.stringMatching(/^PUT \/api\/uploads\/upload-\d+\/0$/),
      expect.stringMatching(/\/finish$/),
    ]);
    await expect(p).resolves.toBeTruthy();
  });

  it("an attempt that started after the page came back is left alone", async () => {
    holdPieces = true;
    setVisibility("hidden");
    setVisibility("visible");
    const p = uploadFreeCapture(file(1000), vi.fn());
    await settle();
    setVisibility("visible");
    await settle();
    expect(held).toHaveLength(1);
    release();
    await settle();
    await expect(p).resolves.toBeTruthy();
    expect(pieceAttempts(0)).toBe(1);
  });

  it("give_up_uses_wall_clock_after_sleep", async () => {
    // iOS stops timers while locked: 11 minutes pass on the wall clock and none on the timers.
    holdPieces = true;
    const p = uploadFreeCapture(file(1000), vi.fn());
    const caught = p.catch((e: unknown) => e);
    await settle();
    setVisibility("hidden");
    vi.setSystemTime(Date.now() + 11 * 60_000);
    const before = attempts.length;
    setVisibility("visible");
    await settle();
    expect(await caught).toMatchObject({ failure: { expired: true } });
    expect(attempts.slice(before)).toEqual([]);
    expect(held).toEqual([]);
  });

  it("a late watchdog checks the wall clock, not its own count", async () => {
    down = true;
    const p = uploadFreeCapture(file(1000), vi.fn());
    const caught = p.catch((e: unknown) => e);
    let settled = false;
    void caught.then(() => (settled = true));
    await settle();
    // The clock went back 2 minutes (a time sync): at the timer's 10 minutes, only 8 passed.
    vi.setSystemTime(Date.now() - 2 * 60_000);
    await vi.advanceTimersByTimeAsync(10 * 60_000);
    await settle();
    expect(settled).toBe(false);
    await vi.advanceTimersByTimeAsync(2 * 60_000);
    await settle();
    expect(await caught).toMatchObject({ failure: { expired: true } });
  });

  it("a finish that never got there is sent again once the upload is still open", async () => {
    let failFinish = true;
    vi.mocked(fetch).mockImplementation(async (url, init) => {
      if (failFinish && String(url).endsWith("/finish")) {
        failFinish = false;
        attempts.push(`POST ${String(url)}`);
        throw new TypeError("Load failed");
      }
      return net(String(url), init);
    });
    const p = uploadFreeCapture(file(1000), vi.fn());
    await settle();
    await vi.advanceTimersByTimeAsync(1000);
    await settle();
    await expect(p).resolves.toMatchObject({ delivery: { result: "pasted", app: "Cursor" } });
    expect(attempts.filter((a) => a.endsWith("/finish"))).toHaveLength(2);
    expect(computer.finished).toHaveLength(1);
  });

  it("a piece the computer lost before finish is sent again", async () => {
    let dropped = false;
    vi.mocked(fetch).mockImplementation(async (url, init) => {
      // Just before the first finish, the computer forgets piece 1 (as if never written).
      if (!dropped && String(url).endsWith("/finish")) {
        dropped = true;
        computer.uploads.values().next().value!.pieces.delete(1);
      }
      return net(String(url), init);
    });
    const f = file(2 * PIECE_BYTES);
    const p = uploadFreeCapture(f, vi.fn());
    await settle();
    await expect(p).resolves.toBeTruthy();
    expect(pieceAttempts(1)).toBe(2);
    expect(computer.finished[0].bytes).toEqual(await bytesOf(f));
  });

  it("a removed phone stops at once: not paired", async () => {
    computer.phones.clear();
    const p = uploadFreeCapture(file(1000), vi.fn());
    const caught = p.catch((e: unknown) => e);
    await settle();
    expect(await caught).toMatchObject({ failure: { status: 401 } });
    expect(attempts).toEqual(["POST /api/uploads"]);
  });
});
