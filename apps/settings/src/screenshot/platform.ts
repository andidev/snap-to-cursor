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

/** The key that, held when the pick is let go, skips the editor: the one standing for ⌘ in the
 *  screenshot shortcut (⌘⇧2 on the Mac, Alt+Shift+2 on a PC), so it can stay down from the
 *  shortcut through the pick. As an accelerator modifier, for `shortcutSymbols`. */
export function skipKey(pc = isPc()): "Cmd" | "Alt" {
  return pc ? "Alt" : "Cmd";
}

/** Whether an event has the skip-editor key (see `skipKey`) down. */
export function skipHeld(e: { altKey: boolean; metaKey: boolean }, pc = isPc()): boolean {
  return pc ? e.altKey : e.metaKey;
}
