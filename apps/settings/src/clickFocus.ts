import { useEffect } from "react";

/**
 * A mouse click on a button leaves the keyboard where it was, as WebKit on the Mac already
 * does. Chromium (WebView2 on Windows) and WebKitGTK focus the button instead, and the
 * window's own keys then go to it: Enter clicked it again (muting a lane, then Enter, unmuted
 * it) instead of Done. A button reached with Tab still takes Enter and Space itself.
 */
export function useClickKeepsFocus(): void {
  useEffect(() => {
    const onDown = (e: MouseEvent) => {
      if (e.button === 0 && e.target instanceof Element && e.target.closest("button")) e.preventDefault();
    };
    window.addEventListener("mousedown", onDown, true);
    return () => window.removeEventListener("mousedown", onDown, true);
  }, []);
}
