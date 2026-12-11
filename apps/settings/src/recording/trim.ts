import type { TFn } from "@snaptocursor/i18n";
import { english } from "../i18n";

const englishT: TFn = (id, args) => english.t(id, args);
/** The video editor's trim arithmetic: the same rules as Rust's session, for the page to show. */

export type Format = "mp4" | "gif";

/** The shortest kept range, in ms. */
export const MIN_KEPT_MS = 1000;
/** GIFs are kept under this, in ms. */
export const MAX_GIF_MS = 30_000;
/**
 * The MP4 estimate's bitrate when the take's size is unknown. A rough figure: the real rate
 * depends on how much moves (a mostly still page came out near 0.35 Mbit/s).
 */
const MP4_FALLBACK_BITS_PER_S = 2_000_000;
/** The GIF export's frame rate and its frames' longest edge (Rust's `gif.rs` and `tap.rs`). */
const GIF_FPS = 15;
const GIF_MAX_EDGE = 960;
/**
 * The GIF's average bytes per output pixel per frame. Measured on Mac exports: 0.31 for a busy
 * whole screen (960 × 600, 140 frames, 25 MB), 0.12 for a page area (960 × 672, 78 frames,
 * 6.2 MB); 0.2 sits between them, within 2× of both.
 */
const GIF_BYTES_PER_PX = 0.2;

/**
 * Within the take, start before end, at least 1 s kept: Rust's `RecSession::set_trim`. When
 * the end is too near, it moves out (to the take's end at most) and the start follows it.
 */
export function clampTrim(start: number, end: number, total: number): { start: number; end: number } {
  const t = Math.max(0, total);
  let s = Math.min(Math.max(0, start), t);
  let e = Math.min(Math.max(0, end), t);
  if (e < s + MIN_KEPT_MS) {
    e = Math.min(s + MIN_KEPT_MS, t);
    s = Math.max(0, e - MIN_KEPT_MS);
  }
  return { start: s, end: e };
}

/** What the size estimate goes by: the kept range, the take, and its size in px and bytes. */
export interface EstimateInput {
  keptMs: number;
  totalMs: number;
  /** take.mov's size on disk; 0 when unknown. */
  takeBytes: number;
  /** The take's pixels. */
  width: number;
  height: number;
}

/** The GIF's frame size: the take scaled so its longest edge is at most 960 px, like `tap.rs`. */
export function gifSize(width: number, height: number): { w: number; h: number } {
  const scale = Math.min(1, GIF_MAX_EDGE / Math.max(1, width, height));
  return { w: Math.max(1, Math.round(width * scale)), h: Math.max(1, Math.round(height * scale)) };
}

/**
 * About how big the export will be, in bytes. MP4 is a passthrough of the kept range, so it is
 * the take's own size times the kept fraction. GIF is its frames (15 fps, as `gif.rs` counts
 * them) × its real frame size × an average bytes per pixel.
 */
export function estimateBytes(format: Format, e: EstimateInput): number {
  const kept = Math.max(0, e.keptMs);
  if (format === "mp4") {
    if (e.takeBytes > 0 && e.totalMs > 0) return e.takeBytes * Math.min(1, kept / e.totalMs);
    return (MP4_FALLBACK_BITS_PER_S / 8) * (kept / 1000);
  }
  const frames = Math.max(1, Math.ceil((kept * GIF_FPS) / 1000));
  const { w, h } = gifSize(e.width, e.height);
  return frames * w * h * GIF_BYTES_PER_PX;
}

/** "≈ 4.2 MB"; under 1 MB in KB ("≈ 170 KB"), as a still screen's take is often tiny; from
 * 1 GB on in GB ("≈ 1.2 GB"). */
export function formatEstimate(bytes: number, t: TFn = englishT): string {
  const mb = bytes / 1_000_000;
  if (mb >= 999.5) return t("rec-estimate-gb", { gb: Math.round(mb / 100) / 10 });
  if (mb < 0.95) return t("rec-estimate-kb", { kb: Math.max(1, Math.round(bytes / 1000)) });
  return mb >= 100 ? t("rec-estimate-mb-whole", { mb: Math.round(mb) }) : t("rec-estimate-mb", { mb: Math.round(mb * 10) / 10 });
}

/** Whole tenths of a second in `ms`, cut like Rust's `fmt_time`. */
function tenthsOf(ms: number): number {
  return Math.floor(Math.max(0, ms) / 100);
}

/** `m:ss.s`, cut to tenths, like Rust's `fmt_time`: 2400 → "0:02.4". From an hour on,
 * `h:mm:ss.s`. */
export function fmtTenths(ms: number): string {
  const tenths = tenthsOf(ms);
  const h = Math.floor(tenths / 36_000);
  const m = Math.floor(tenths / 600) % 60;
  const s = Math.floor(tenths / 10) % 60;
  const ss = `${String(s).padStart(2, "0")}.${tenths % 10}`;
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

/** A length of `tenths` tenths of a second: "15.5 s", "1 min 23.5 s", "1 h 23 min 1.3 s". */
function keptLength(tenths: number, t: TFn): string {
  const seconds = (tenths % 600) / 10;
  const minutes = Math.floor(tenths / 600) % 60;
  const hours = Math.floor(tenths / 36_000);
  if (hours > 0) return t("rec-kept-hours", { hours, minutes, seconds });
  if (minutes > 0) return t("rec-kept-minutes", { minutes, seconds });
  return t("rec-kept-seconds", { seconds });
}

/**
 * The filmstrip's label: `"0:03.1 – 0:18.6 · 15.5 s"` and `"of 0:21.4"`. The length is the
 * difference of the two times as shown, so the three always agree.
 */
export function formatRange(start: number, end: number, total: number, t: TFn = englishT): { range: string; of: string } {
  const kept = Math.max(0, tenthsOf(end) - tenthsOf(start));
  // The times are clock times, the same in every language; " · " splits them from the length.
  return {
    range: `${fmtTenths(start)} – ${fmtTenths(end)} · ${keptLength(kept, t)}`,
    of: t("rec-of-total", { total: fmtTenths(total) }),
  };
}
