import { ApiError, describeFailure, type DeliveryMode, type DeliveryResult, type DeliverySettings } from "./errors";

const STORAGE_KEY = "stc.token";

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
/** The Mac pings every 5 s; this long without any event means the stream is dead. */
const STALE_AFTER_MS = 12000;

const REPLACED_KEY = "stc.replaced";
/** How many replaced tokens are remembered; a phone is rarely paired again more often. */
const REPLACED_MAX = 10;

function replacedTokens(): string[] {
  try {
    const list: unknown = JSON.parse(localStorage.getItem(REPLACED_KEY) ?? "[]");
    return Array.isArray(list) ? list.filter((t): t is string => typeof t === "string") : [];
  } catch {
    return [];
  }
}

/**
 * Token from `?t=` (saved for next time), else the saved one. The URL is left untouched.
 * A `?t=` token this phone has since replaced by pairing again is skipped: a Home Screen icon
 * keeps the link it was made with, so it reopens with the old token every time.
 */
export function getToken(): string | null {
  const fromUrl = new URLSearchParams(window.location.search).get("t");
  if (fromUrl && !replacedTokens().includes(fromUrl)) {
    try {
      localStorage.setItem(STORAGE_KEY, fromUrl);
    } catch {
      // Storage can be unavailable (private mode); the URL token still works.
    }
    return fromUrl;
  }
  try {
    return localStorage.getItem(STORAGE_KEY) ?? fromUrl;
  } catch {
    return fromUrl;
  }
}

/** True when this phone has a token at all (URL or saved), so a 401 means it was revoked. */
export function tokenWasPresented(): boolean {
  return getToken() !== null;
}

export interface FreeCaptureResponse {
  id: string;
  kind: "photo" | "video" | "file";
  delivery: DeliveryResult;
}

export function authHeader(): string | null {
  const token = getToken();
  return token ? `Bearer ${token}` : null;
}

/**
 * Subscribes to the Mac's pending-request stream, which opens with the build of the page the Mac
 * serves (`onBuild`). A stream with no event (`ping` or `pending`)
 * for STALE_AFTER_MS counts as dead. Reconnects with backoff 1 s, 2 s, 5 s (cap);
 * stops for good when the Mac rejects the token. Returns a function that closes everything.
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

  const retryLater = () => {
    const delay = BACKOFF_MS[Math.min(attempt, BACKOFF_MS.length - 1)];
    attempt += 1;
    timer = setTimeout(open, delay);
  };

  // EventSource hides the HTTP status, so ask the Mac directly why the stream failed.
  const onError = async () => {
    clearTimeout(staleTimer);
    es?.close();
    es = null;
    if (stopped) return;
    onState("reconnecting");
    const auth = authHeader();
    const controller = new AbortController();
    let probeTimer: ReturnType<typeof setTimeout> | undefined;
    // A probe that hangs (Mac off the network) counts as unreachable after PROBE_TIMEOUT_MS.
    const timeout = new Promise<null>((resolve) => {
      probeTimer = setTimeout(() => {
        controller.abort();
        resolve(null);
      }, PROBE_TIMEOUT_MS);
    });
    try {
      const probe = fetch("/api/state", {
        headers: auth ? { Authorization: auth } : {},
        signal: controller.signal,
      }).catch(() => null);
      const res = await Promise.race([probe, timeout]);
      if (res && res.status === 401) {
        if (!stopped) onState("unpaired");
        return;
      }
    } finally {
      clearTimeout(probeTimer);
    }
    if (!stopped) retryLater();
  };

  const open = () => {
    if (stopped) return;
    const token = getToken();
    if (!token) {
      onState("unpaired");
      return;
    }
    const source = new EventSource(`/api/events?t=${encodeURIComponent(token)}`);
    es = source;
    heardFromMac();
    source.onopen = () => {
      attempt = 0;
      heardFromMac();
      onState("connected");
    };
    source.addEventListener("ping", heardFromMac);
    source.addEventListener("pending", (e) => {
      heardFromMac();
      try {
        onPending(JSON.parse((e as MessageEvent).data) as PendingRequest[]);
      } catch {
        // A malformed event is ignored; the next one carries the full list again.
      }
    });
    source.addEventListener("build", (e) => {
      heardFromMac();
      try {
        const build: unknown = JSON.parse((e as MessageEvent).data);
        if (typeof build === "string") onBuild?.(build);
      } catch {
        // Ignored; the next connect announces the build again.
      }
    });
    source.addEventListener("delivery", (e) => {
      heardFromMac();
      try {
        onDelivery?.(JSON.parse((e as MessageEvent).data) as DeliverySettings);
      } catch {
        // Ignored; the next change (or reconnect) sends the settings again.
      }
    });
    source.onerror = () => void onError();
  };

  open();
  return () => {
    stopped = true;
    clearTimeout(timer);
    clearTimeout(staleTimer);
    es?.close();
  };
}

function requireAuth(): string {
  const auth = authHeader();
  if (!auth) throw new ApiError({ status: 401 });
  return auth;
}

export async function decline(id: string, reason?: string): Promise<void> {
  const auth = requireAuth();
  let res: Response;
  try {
    res = await fetch(`/api/requests/${encodeURIComponent(id)}/decline`, {
      method: "POST",
      headers: { Authorization: auth, "Content-Type": "application/json" },
      body: JSON.stringify(reason ? { reason } : {}),
    });
  } catch {
    throw new ApiError({ network: true });
  }
  if (!res.ok) throw new ApiError({ status: res.status });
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
    const auth = authHeader();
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

async function deliveryCall(init: RequestInit): Promise<DeliverySettings> {
  const auth = requireAuth();
  let res: Response;
  try {
    res = await fetch("/api/delivery", {
      ...init,
      headers: { Authorization: auth, ...(init.headers ?? {}) },
    });
  } catch {
    throw new ApiError({ network: true });
  }
  if (!res.ok) throw new ApiError({ status: res.status });
  return (await res.json()) as DeliverySettings;
}

export function getDelivery(): Promise<DeliverySettings> {
  return deliveryCall({});
}

export function putDelivery(mode: DeliveryMode): Promise<DeliverySettings> {
  return deliveryCall({
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ mode }),
  });
}

/** A "pair this phone" request: its secret id, and the code the Mac shows next to it. */
export interface PairTicket {
  id: string;
  code: string;
}

export type PairAnswer = "allowed" | "denied" | "gone";

/** Asks the Mac to pair this phone; the owner allows or denies it in Settings. No token needed. */
export async function askToPair(): Promise<PairTicket> {
  let res: Response;
  try {
    res = await fetch("/pair", { method: "POST" });
  } catch {
    throw new ApiError({ network: true });
  }
  if (!res.ok) throw new ApiError({ status: res.status });
  return (await res.json()) as PairTicket;
}

/**
 * Waits for the owner's answer to `ticket` (the Mac holds each poll open a while). On "allowed"
 * the new token is saved, in storage and in the page URL, before this resolves.
 */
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
    const body = (await res.json()) as { status: "pending" | PairAnswer; token?: string };
    if (body.status === "pending") continue;
    if (body.status === "allowed" && body.token) adoptToken(body.token);
    return body.status;
  }
}

/**
 * Makes `token` this phone's pairing: saved, and put in the page URL so a Home Screen copy made
 * from now on (which has its own storage) carries it.
 */
export function adoptToken(token: string): void {
  const previous = [new URLSearchParams(window.location.search).get("t"), getToken()];
  try {
    const replaced = [...replacedTokens(), ...previous].filter(
      (t, i, all): t is string => !!t && t !== token && all.indexOf(t) === i,
    );
    localStorage.setItem(REPLACED_KEY, JSON.stringify(replaced.slice(-REPLACED_MAX)));
    localStorage.setItem(STORAGE_KEY, token);
  } catch {
    // Storage can be unavailable (private mode); the URL carries it.
  }
  const url = new URL(window.location.href);
  url.searchParams.set("t", token);
  window.history.replaceState(null, "", url.toString());
}
