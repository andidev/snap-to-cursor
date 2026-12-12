import { ApiError, describeFailure, type DeliveryMode, type DeliveryResult, type DeliverySettings } from "./errors";
import { eventsUrl, openEvent, pairFromUrl, sealedFetch } from "./session";

/** What the page says when this phone isn't paired. */
export const notPairedMessage = () => describeFailure({ status: 401 });

export interface PendingRequest {
  id: string;
  kind: "photo" | "video";
  prompt: string;
  max_seconds: number | null;
  frames: number;
  created_at: string;
}

export type ConnectionState = "connected" | "reconnecting" | "unpaired";

const PROBE_TIMEOUT_MS = 3000;
const BACKOFF_MS = [1000, 2000, 5000];
/** The computer pings every 5 s; this long without any event means the stream is dead. */
const STALE_AFTER_MS = 12000;

export interface FreeCaptureResponse {
  id: string;
  kind: "photo" | "video" | "file";
  delivery: DeliveryResult;
}

/**
 * Pairs from the page URL if it carries a secret or old token, then subscribes to the computer's
 * sealed event stream: its clock (`time`), the build of the page it serves (`onBuild`), the
 * pending requests and the delivery settings. An event that doesn't open under this phone's key
 * is ignored. A stream with no event for STALE_AFTER_MS counts as dead.
 *
 * The computer refuses a stream URL it has seen, so the browser's own reconnect (same URL) never
 * works: every reconnect is a new EventSource with a fresh time, nonce and MAC, after 1 s, 2 s,
 * then every 5 s. Stops for good when the computer no longer knows this phone. Returns a function
 * that closes everything.
 */
export function connectEvents(
  onPending: (p: PendingRequest[]) => void,
  onState: (s: ConnectionState) => void,
  onDelivery?: (d: DeliverySettings) => void,
  onBuild?: (build: string) => void,
): () => void {
  let stopped = false;
  let es: EventSource | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let staleTimer: ReturnType<typeof setTimeout> | undefined;
  let attempt = 0;

  // A short Wi-Fi outage raises no error on the EventSource, so silence is the signal.
  const heardFromMac = () => {
    clearTimeout(staleTimer);
    staleTimer = setTimeout(() => void onError(), STALE_AFTER_MS);
  };

  const retryLater = (then: () => void) => {
    const delay = BACKOFF_MS[Math.min(attempt, BACKOFF_MS.length - 1)];
    attempt += 1;
    timer = setTimeout(then, delay);
  };

  // EventSource hides the HTTP status, so ask the computer directly why the stream failed.
  const onError = async () => {
    clearTimeout(staleTimer);
    es?.close();
    es = null;
    if (stopped) return;
    onState("reconnecting");
    const controller = new AbortController();
    let probeTimer: ReturnType<typeof setTimeout> | undefined;
    // A probe that hangs (computer off the network) counts as unreachable after PROBE_TIMEOUT_MS.
    const timeout = new Promise<null>((resolve) => {
      probeTimer = setTimeout(() => {
        controller.abort();
        resolve(null);
      }, PROBE_TIMEOUT_MS);
    });
    try {
      const probe = sealedFetch("GET", "/api/state", undefined, { retry: false, signal: controller.signal }).catch(
        () => null,
      );
      const res = await Promise.race([probe, timeout]);
      // Only the computer saying it doesn't know this phone means unpaired.
      if (res?.reason === "unknown_phone") {
        if (!stopped) onState("unpaired");
        return;
      }
    } finally {
      clearTimeout(probeTimer);
    }
    if (!stopped) retryLater(open);
  };

  const open = () => {
    if (stopped) return;
    const url = eventsUrl();
    if (!url) {
      onState("unpaired");
      return;
    }
    const source = new EventSource(url);
    es = source;
    heardFromMac();
    source.onopen = () => {
      attempt = 0;
      heardFromMac();
      onState("connected");
    };
    const on = (name: string, handle: (value: unknown) => void) =>
      source.addEventListener(name, (e) => {
        const value = openEvent(name, (e as MessageEvent).data as string);
        if (value === undefined) return;
        heardFromMac();
        handle(value);
      });
    on("time", () => {});
    on("ping", () => {});
    // A malformed list or settings is ignored; the next event carries them whole again.
    on("pending", (v) => {
      if (Array.isArray(v)) onPending(v as PendingRequest[]);
    });
    on("build", (v) => {
      if (typeof v === "string") onBuild?.(v);
    });
    on("delivery", (v) => {
      if (v && typeof v === "object") onDelivery?.(v as DeliverySettings);
    });
    source.onerror = () => void onError();
  };

  // Pair (or move over) first; while the computer can't be reached, keep trying on the same
  // schedule as the stream.
  const start = async () => {
    try {
      await pairFromUrl();
    } catch {
      if (stopped) return;
      onState("reconnecting");
      retryLater(() => void start());
      return;
    }
    open();
  };

  void start();
  return () => {
    stopped = true;
    clearTimeout(timer);
    clearTimeout(staleTimer);
    es?.close();
  };
}

export async function decline(id: string, reason?: string): Promise<void> {
  const res = await sealedFetch("POST", `/api/requests/${encodeURIComponent(id)}/decline`, reason ? { reason } : {});
  if (!res.ok) throw new ApiError({ status: res.status });
}

/** The old shared token, which uploads still send until they move to sealed pieces. */
function oldAuthHeader(): string | null {
  try {
    const token = localStorage.getItem("stc.token");
    return token ? `Bearer ${token}` : null;
  } catch {
    return null;
  }
}

/**
 * POSTs `file` as multipart field `file` with progress. Aborting `signal` aborts the XHR and rejects
 * with an `AbortError` (the Mac discards the partial file).
 */
function upload<T>(
  path: string,
  file: File,
  onProgress: (pct: number) => void,
  signal: AbortSignal | undefined,
  parse: (xhr: XMLHttpRequest) => T,
): Promise<T> {
  return new Promise((resolve, reject) => {
    const auth = oldAuthHeader();
    if (!auth) {
      reject(new ApiError({ status: 401 }));
      return;
    }
    const cancelled = () => new DOMException("Upload cancelled", "AbortError");
    if (signal?.aborted) {
      reject(cancelled());
      return;
    }
    const xhr = new XMLHttpRequest();
    xhr.open("POST", path);
    xhr.setRequestHeader("Authorization", auth);
    xhr.upload.onprogress = (e) => {
      if (e.lengthComputable) onProgress(Math.round((e.loaded / e.total) * 100));
    };
    xhr.onload = () => {
      if (xhr.status < 200 || xhr.status >= 300) {
        reject(new ApiError({ status: xhr.status }));
        return;
      }
      try {
        resolve(parse(xhr));
      } catch {
        reject(new ApiError({ status: xhr.status }));
      }
    };
    const network = () => reject(signal?.aborted ? cancelled() : new ApiError({ network: true }));
    xhr.onerror = network;
    xhr.ontimeout = network;
    xhr.onabort = network;
    signal?.addEventListener("abort", () => xhr.abort(), { once: true });
    const body = new FormData();
    body.append("file", file, file.name);
    xhr.send(body);
  });
}

/** Uploads the answer to a pending request. */
export function uploadCapture(
  id: string,
  file: File,
  onProgress: (pct: number) => void,
  signal?: AbortSignal,
): Promise<void> {
  return upload(`/api/requests/${encodeURIComponent(id)}/capture`, file, onProgress, signal, () => undefined);
}

/** Uploads a capture the owner started; resolves with where the Mac delivered it. */
export function uploadFreeCapture(
  file: File,
  onProgress: (pct: number) => void,
  signal?: AbortSignal,
): Promise<FreeCaptureResponse> {
  return upload("/api/captures", file, onProgress, signal, (xhr) => JSON.parse(xhr.responseText) as FreeCaptureResponse);
}

async function deliveryCall(method: string, body?: { mode: DeliveryMode }): Promise<DeliverySettings> {
  const res = await sealedFetch(method, "/api/delivery", body);
  if (!res.ok) throw new ApiError({ status: res.status });
  return (await res.json()) as DeliverySettings;
}

export function getDelivery(): Promise<DeliverySettings> {
  return deliveryCall("GET");
}

export function putDelivery(mode: DeliveryMode): Promise<DeliverySettings> {
  return deliveryCall("PUT", { mode });
}
