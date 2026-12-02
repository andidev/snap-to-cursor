import { useEffect, useRef, useState } from "react";

/** Tabs of this page on the same phone browser tell each other they opened. */
export const TAB_CHANNEL = "snaptocursor-tabs";
const OPENED = "opened";

/**
 * Scanning the Mac's QR code again opens another tab, and a page cannot switch to or close an
 * existing one. So the newest tab wins: when another tab of this page opens, this one reports
 * `replaced` (and the page stops listening to the Mac) until the owner taps `takeOver`.
 * A tab that is `busy` (sending a capture) is never replaced mid-send.
 * Where `BroadcastChannel` is missing, a tab is never replaced.
 */
export function useNewestTab(busy: boolean): { replaced: boolean; takeOver: () => void } {
  const [replaced, setReplaced] = useState(false);
  const channel = useRef<BroadcastChannel | null>(null);
  const busyNow = useRef(busy);
  busyNow.current = busy;

  useEffect(() => {
    if (typeof BroadcastChannel === "undefined") return;
    const ch = new BroadcastChannel(TAB_CHANNEL);
    channel.current = ch;
    ch.onmessage = (e: MessageEvent) => {
      if (e.data === OPENED && !busyNow.current) setReplaced(true);
    };
    ch.postMessage(OPENED);
    return () => {
      ch.close();
      channel.current = null;
    };
  }, []);

  const takeOver = () => {
    channel.current?.postMessage(OPENED);
    setReplaced(false);
  };
  return { replaced, takeOver };
}
