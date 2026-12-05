/** The video editor's trim arithmetic: the same rules as Rust's session, for the page to show. */

export type Format = "mp4" | "gif";

/** The shortest kept range, in ms. */
export const MIN_KEPT_MS = 1000;
/** GIFs are kept under this, in ms. */
export const MAX_GIF_MS = 30_000;
/** The MP4 export's bitrate, for the estimate. */
const MP4_BITS_PER_S = 6_000_000;
/** The GIF export's frame rate and average bytes per pixel per frame, for the estimate. */
const GIF_FPS = 15;
const GIF_BYTES_PER_PX = 0.12;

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

/** About how big the export will be, in bytes. */
export function estimateBytes(format: Format, keptMs: number, w: number, h: number): number {
  const secs = Math.max(0, keptMs) / 1000;
  if (format === "mp4") return (MP4_BITS_PER_S / 8) * secs;
  return GIF_FPS * secs * (w * h * GIF_BYTES_PER_PX);
}

/** "≈ 4.2 MB". */
export function formatEstimate(bytes: number): string {
  const mb = bytes / 1_000_000;
  return `≈ ${mb >= 100 ? Math.round(mb) : mb.toFixed(1)} MB`;
}

/** Whole tenths of a second in `ms`, cut like Rust's `fmt_time`. */
function tenthsOf(ms: number): number {
  return Math.floor(Math.max(0, ms) / 100);
}

/** `m:ss.s`, cut to tenths, like Rust's `fmt_time`: 2400 → "0:02.4". */
export function fmtTenths(ms: number): string {
  const tenths = tenthsOf(ms);
  const m = Math.floor(tenths / 600);
  const s = Math.floor(tenths / 10) % 60;
  return `${m}:${String(s).padStart(2, "0")}.${tenths % 10}`;
}

/**
 * The filmstrip's label: `"0:03.1 – 0:18.6 · 15.5 s"` and `"of 0:21.4"`. The length is the
 * difference of the two times as shown, so the three always agree.
 */
export function formatRange(start: number, end: number, total: number): { range: string; of: string } {
  const kept = Math.max(0, tenthsOf(end) - tenthsOf(start));
  return {
    range: `${fmtTenths(start)} – ${fmtTenths(end)} · ${(kept / 10).toFixed(1)} s`,
    of: `of ${fmtTenths(total)}`,
  };
}
