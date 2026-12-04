/** Whether this page runs on Windows (WebView2), where shortcuts are written `Ctrl+Shift+2` and
 *  Ctrl stands where the Mac has ⌘. */
export function isWindows(): boolean {
  return typeof navigator !== "undefined" && /Windows NT/.test(navigator.userAgent);
}

/** The primary modifier as this OS writes it before a key: `⌘` or `Ctrl+`. */
export function modPrefix(windows = isWindows()): string {
  return windows ? "Ctrl+" : "⌘";
}

/** Shift as this OS writes it before a key: `⇧` or `Shift+`. */
export function shiftPrefix(windows = isWindows()): string {
  return windows ? "Shift+" : "⇧";
}
