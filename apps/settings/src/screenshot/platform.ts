/** Whether this page runs on Windows (WebView2). */
export function isWindows(): boolean {
  return typeof navigator !== "undefined" && /Windows NT/.test(navigator.userAgent);
}

/** Whether this page runs on desktop Linux (WebKitGTK says `X11; Linux x86_64`, on Wayland too). */
export function isLinux(): boolean {
  return (
    typeof navigator !== "undefined" &&
    /\bLinux (x86_64|aarch64|arm)/.test(navigator.userAgent) &&
    !/Android/.test(navigator.userAgent)
  );
}

/** Whether this is a PC (Windows or Linux), where shortcuts are written `Ctrl+Shift+1` and Ctrl
 *  stands where the Mac has ⌘. */
export function isPc(): boolean {
  return isWindows() || isLinux();
}

/** The primary modifier as this OS writes it before a key: `⌘` or `Ctrl+`. */
export function modPrefix(pc = isPc()): string {
  return pc ? "Ctrl+" : "⌘";
}

/** Shift as this OS writes it before a key: `⇧` or `Shift+`. */
export function shiftPrefix(pc = isPc()): string {
  return pc ? "Shift+" : "⇧";
}
