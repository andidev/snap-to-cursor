// Sending a file to the computer in sealed pieces, so a dropped Wi-Fi or a locked screen resends
// only what the computer is missing. The wire format is the computer's: "Uploads in pieces" in
// the doc comment at the top of apps/desktop/src-tauri/src/phone_auth.rs.
import { ApiError } from "./errors";
import { sealedFetch, sealedPiece, type SealedResponse } from "./session";

/** Plaintext bytes per piece, the last one shorter. Fixed by the computer (`phone_uploads.rs`). */
export const PIECE_BYTES = 4_194_304;
/** Pieces sent at once: enough to keep sealing the next piece hidden behind the network. */
export const IN_FLIGHT = 2;
/** Waits before retrying a failed call, then every RETRY_EVERY_MS. */
export const RETRY_MS = [1000, 2000, 5000];
export const RETRY_EVERY_MS = 5000;
/** The computer drops an upload untouched this long; the phone gives up after as long without
 * hearing from it. */
export const GIVE_UP_MS = 10 * 60_000;

export interface UploadHooks {
  /** Percent of the file the computer confirmed, piece by piece. */
  onProgress: (pct: number) => void;
  /** True while a call failed and waits to be retried, false once the computer answers again. */
  onWaiting?: (waiting: boolean) => void;
  /** Cancels: in-flight work stops and the computer is asked to drop the upload. */
  signal?: AbortSignal;
}

/**
 * Sends `file` (answering `requestId`, if given) and finishes it. Resolves with the finish
 * answer, or null when the answer to finish was lost and the computer no longer knows the
 * upload: it took it (an upload can only be swept after GIVE_UP_MS without a word, and this
 * gives up first). Rejects with `ApiError({expired: true})` after GIVE_UP_MS without hearing
 * from the computer or when it dropped the upload, `ApiError({status: 401})` when this phone isn't
 * paired, another `ApiError` for other refusals, and an `AbortError` when cancelled.
 */
export function sendInPieces(file: File, requestId: string | undefined, hooks: UploadHooks): Promise<SealedResponse | null> {
  return new Upload(file, requestId, hooks).run();
}

const cancelled = () => new DOMException("Upload cancelled", "AbortError");
const expired = () => new ApiError({ expired: true });
const isNetwork = (e: unknown) => e instanceof ApiError && e.failure.network === true;

class Upload {
  /** Stops every call in flight when the upload fails, expires or is cancelled. */
  private readonly inner = new AbortController();
  private failure: unknown = null;
  private id = "";
  private readonly count: number;
  private confirmed = new Set<number>();
  private readonly inFlight = new Set<number>();
  private sendingPieces = false;
  private waiting = false;
  private percent = 0;
  private watchdog: ReturnType<typeof setTimeout> | undefined;
  /** Retries waiting for their time; woken early when the page is shown again. */
  private readonly sleepers = new Set<() => void>();
  /** The page was shown again while waiting: ask the computer what it has before going on. */
  private resync = false;
  private syncing: Promise<void> | null = null;

  constructor(
    private readonly file: File,
    private readonly requestId: string | undefined,
    private readonly hooks: UploadHooks,
  ) {
    this.count = Math.ceil(file.size / PIECE_BYTES);
  }

  async run(): Promise<SealedResponse | null> {
    const { signal } = this.hooks;
    if (signal?.aborted) throw cancelled();
    const onAbort = () => this.fail(cancelled());
    signal?.addEventListener("abort", onAbort, { once: true });
    // Back from a locked screen or another app: don't wait out the retry.
    const onVisible = () => {
      if (document.visibilityState !== "visible" || !this.waiting) return;
      this.resync = true;
      for (const wake of [...this.sleepers]) wake();
    };
    document.addEventListener("visibilitychange", onVisible);
    this.heard();
    try {
      this.id = await this.create();
      for (;;) {
        await this.pieces();
        const answer = await this.finish();
        if (answer !== "missing") return answer;
      }
    } catch (e) {
      throw this.failure ?? e;
    } finally {
      clearTimeout(this.watchdog);
      signal?.removeEventListener("abort", onAbort);
      document.removeEventListener("visibilitychange", onVisible);
      // Best effort: an upload the computer never hears about again is swept anyway.
      if (signal?.aborted && this.id) {
        sealedFetch("DELETE", this.path(), undefined, { retry: false }).catch(() => {});
      }
    }
  }

  private path() {
    return `/api/uploads/${encodeURIComponent(this.id)}`;
  }

  private opts() {
    return { retry: false, signal: this.inner.signal };
  }

  /** The first failure wins; it stops everything else. */
  private fail(e: unknown) {
    if (this.failure) return;
    this.failure = e;
    this.inner.abort();
    for (const wake of [...this.sleepers]) wake();
  }

  private check() {
    if (this.failure) throw this.failure;
  }

  /** The computer answered: it keeps the upload another GIVE_UP_MS, and so does the phone. */
  private heard() {
    clearTimeout(this.watchdog);
    this.watchdog = setTimeout(() => this.fail(expired()), GIVE_UP_MS);
    this.setWaiting(false);
  }

  private setWaiting(waiting: boolean) {
    if (this.waiting === waiting) return;
    this.waiting = waiting;
    this.hooks.onWaiting?.(waiting);
  }

  private progress() {
    let bytes = 0;
    for (const n of this.confirmed) bytes += Math.min(PIECE_BYTES, this.file.size - n * PIECE_BYTES);
    const percent = Math.round((bytes / this.file.size) * 100);
    if (percent === this.percent) return;
    this.percent = percent;
    this.hooks.onProgress(percent);
  }

  /** Waits before retry `attempt + 1` of a failed call: 1 s, 2 s, 5 s, then every 5 s. */
  private async pause(attempt: number) {
    this.check();
    this.setWaiting(true);
    await new Promise<void>((resolve) => {
      const wake = () => {
        clearTimeout(timer);
        this.sleepers.delete(wake);
        resolve();
      };
      const timer = setTimeout(wake, RETRY_MS[attempt] ?? RETRY_EVERY_MS);
      this.sleepers.add(wake);
    });
    this.check();
    if (this.sendingPieces && (this.resync || this.syncing)) await this.sync();
  }

  /** Asks which pieces the computer has, so only the missing ones are sent. */
  private sync(): Promise<void> {
    this.resync = false;
    this.syncing ??= (async () => {
      try {
        const res = await sealedFetch("GET", this.path(), undefined, this.opts());
        this.refusedPhone(res);
        if (res.status === 404) throw expired();
        if (!res.ok) return;
        const { received } = (await res.json()) as { received?: unknown };
        if (!Array.isArray(received)) return;
        for (const n of received) if (typeof n === "number") this.confirmed.add(n);
        this.heard();
        this.progress();
      } catch (e) {
        // Still out of reach, or an answer that didn't open: the retries go on.
        if (e instanceof ApiError && (e.failure.expired || e.failure.status === 401)) this.fail(e);
      } finally {
        this.syncing = null;
      }
    })();
    return this.syncing.then(() => this.check());
  }

  private refusedPhone(res: SealedResponse) {
    if (res.reason === "unknown_phone") throw new ApiError({ status: 401 });
  }

  /** `POST /api/uploads`. Retried only after a network error, when no upload id came back; an
   * upload whose answer was lost is swept by the computer. */
  private async create(): Promise<string> {
    const body = {
      name: this.file.name,
      type: this.file.type,
      size: this.file.size,
      ...(this.requestId ? { request_id: this.requestId } : {}),
    };
    for (let attempt = 0; ; attempt++) {
      let res: SealedResponse;
      try {
        res = await sealedFetch("POST", "/api/uploads", body, this.opts());
      } catch (e) {
        this.check();
        if (!isNetwork(e)) throw e;
        await this.pause(attempt);
        continue;
      }
      this.refusedPhone(res);
      if (!res.ok) throw new ApiError({ status: res.status });
      const { upload_id } = (await res.json()) as { upload_id?: unknown };
      if (typeof upload_id !== "string") throw new ApiError({ status: res.status });
      this.heard();
      return upload_id;
    }
  }

  /** Sends every piece the computer hasn't confirmed, IN_FLIGHT at a time. */
  private async pieces() {
    const next = () => {
      for (let n = 0; n < this.count; n++) if (!this.confirmed.has(n) && !this.inFlight.has(n)) return n;
      return -1;
    };
    const worker = async () => {
      for (let n = next(); n >= 0; n = next()) {
        this.check();
        this.inFlight.add(n);
        try {
          await this.piece(n);
        } finally {
          this.inFlight.delete(n);
        }
      }
    };
    this.sendingPieces = true;
    try {
      await Promise.all(
        Array.from({ length: IN_FLIGHT }, () =>
          worker().catch((e: unknown) => {
            this.fail(e);
            throw e;
          }),
        ),
      );
    } finally {
      this.sendingPieces = false;
    }
  }

  /** Piece `n`, read from the file once and sealed afresh for every attempt. */
  private async piece(n: number) {
    const start = n * PIECE_BYTES;
    const bytes = new Uint8Array(await this.file.slice(start, Math.min(start + PIECE_BYTES, this.file.size)).arrayBuffer());
    for (let attempt = 0; ; attempt++) {
      this.check();
      // A status answer may show it arrived after all.
      if (this.confirmed.has(n)) return;
      let res: SealedResponse;
      try {
        res = await sealedPiece(this.id, n, n === this.count - 1, bytes, this.inner.signal);
      } catch (e) {
        this.check();
        if (!isNetwork(e)) throw e;
        await this.pause(attempt);
        continue;
      }
      this.refusedPhone(res);
      // Swept or cancelled: the pieces it had are gone too.
      if (res.status === 404) throw expired();
      if (!res.ok) throw new ApiError({ status: res.status });
      this.confirmed.add(n);
      this.heard();
      this.progress();
      return;
    }
  }

  /**
   * `POST …/finish`: its answer, "missing" when pieces must be sent first, or null when the
   * answer was lost but the computer took the upload. Never sent again blindly: after a network
   * error the status route says whether the upload is still open (finish again) or gone (taken).
   */
  private async finish(): Promise<SealedResponse | null | "missing"> {
    let lost = false;
    for (let attempt = 0; ; ) {
      if (lost) {
        let status: SealedResponse;
        try {
          status = await sealedFetch("GET", this.path(), undefined, this.opts());
        } catch (e) {
          this.check();
          if (!isNetwork(e)) throw e;
          await this.pause(attempt++);
          continue;
        }
        this.refusedPhone(status);
        if (status.status === 404) return null;
        if (!status.ok) throw new ApiError({ status: status.status });
        this.heard();
        const { received } = (await status.json()) as { received?: unknown };
        const has = new Set(Array.isArray(received) ? received.filter((n): n is number => typeof n === "number") : []);
        if (has.size < this.count) {
          this.confirmed = has;
          this.progress();
          return "missing";
        }
        lost = false;
      }
      let res: SealedResponse;
      try {
        res = await sealedFetch("POST", `${this.path()}/finish`, undefined, this.opts());
      } catch (e) {
        this.check();
        if (!isNetwork(e)) throw e;
        lost = true;
        await this.pause(attempt++);
        continue;
      }
      this.refusedPhone(res);
      this.heard();
      if (res.status === 409) {
        const missing = await res.json().then(
          (b) => (b as { missing?: unknown } | null)?.missing,
          () => undefined,
        );
        if (Array.isArray(missing)) {
          for (const n of missing) this.confirmed.delete(n as number);
          this.progress();
          return "missing";
        }
      }
      // For a free capture the upload is gone; for a request, it may be the request.
      if (res.status === 404 && !this.requestId) throw expired();
      return res;
    }
  }
}
