import { useState } from "react";

const DISMISSED_KEY = "stc.installHint";

type Platform = "ios" | "android";

/** The phone's system, or null on a computer, where installing the page has no point. */
function platform(): Platform | null {
  const ua = navigator.userAgent;
  if (/iPhone|iPad|iPod/.test(ua)) return "ios";
  // iPadOS Safari reports itself as a Mac; only the touch screen gives it away.
  if (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1) return "ios";
  if (/Android/.test(ua)) return "android";
  return null;
}

/** True when the page already runs as a Home Screen app. */
function installed(): boolean {
  const nav = navigator as Navigator & { standalone?: boolean };
  return nav.standalone === true || (window.matchMedia?.("(display-mode: standalone)").matches ?? false);
}

function dismissed(): boolean {
  try {
    return localStorage.getItem(DISMISSED_KEY) === "dismissed";
  } catch {
    return false;
  }
}

/**
 * Suggests adding the page to the Home Screen. A web page can't add itself (iOS has no install
 * prompt for pages), so this says where Safari keeps the command. Hidden once installed or dismissed.
 */
export function InstallHint() {
  const [shown, setShown] = useState(() => platform() !== null && !installed() && !dismissed());
  if (!shown) return null;

  const steps =
    platform() === "ios" ? (
      <>
        Tap <b className="font-semibold">Share</b>, then <b className="font-semibold">Add to Home Screen</b>.
      </>
    ) : (
      <>
        Open the browser menu, then tap <b className="font-semibold">Add to Home screen</b>.
      </>
    );
  const dismiss = () => {
    try {
      localStorage.setItem(DISMISSED_KEY, "dismissed");
    } catch {
      // Storage can be unavailable (private mode); it hides for this visit.
    }
    setShown(false);
  };

  return (
    <aside
      aria-label="Add to Home Screen"
      className="mx-auto flex max-w-[20rem] flex-col gap-2 rounded-[18px] bg-haze px-4 py-3.5 text-[14px] leading-[1.45]"
    >
      <p>
        <b className="font-semibold">Keep this on your Home Screen.</b> It opens full screen and stays
        paired. {steps}
      </p>
      <button type="button" onClick={dismiss} className="self-end text-[14px] text-muted underline underline-offset-2">
        Not now
      </button>
    </aside>
  );
}
