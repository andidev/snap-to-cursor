import { useEffect, useId, useState, type ReactNode } from "react";
import type { TFn } from "@snaptocursor/i18n";
import { useT } from "./i18n";
import { AddToPhoneIcon, PlusSquareIcon, ShareIcon, SmallCloseIcon } from "./icons";
import { rich } from "@snaptocursor/i18n";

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

/** A button as the browser draws it, so the step can be matched by shape. */
function Key({ icon, children }: { icon?: ReactNode; children: ReactNode }) {
  return (
    <span className="mx-0.5 inline-flex items-center gap-1 rounded-[7px] border border-line px-1.5 py-px align-[-1px] text-[14px] font-medium whitespace-nowrap">
      {icon}
      {children}
    </span>
  );
}

/** The steps, as the browser names its buttons, and what the person gets once it's added. */
function guide(os: Platform, t: TFn): { steps: ReactNode[]; note: string } {
  const tags = {
    key: (c: string) => <Key>{c}</Key>,
    share: (c: string) => <Key icon={<ShareIcon />}>{c}</Key>,
    add: (c: string) => <Key icon={<PlusSquareIcon />}>{c}</Key>,
  };
  const steps =
    os === "ios"
      ? [t("phone-install-ios-1"), t("phone-install-ios-2"), t("phone-install-ios-3")]
      : // Chrome 158's wording. Over HTTP its Install option is greyed out; Create shortcut works.
        // The last is the launcher's own confirmation (Moto App Launcher asks; not every one does).
        [t("phone-install-android-1"), t("phone-install-android-2"), t("phone-install-android-3"), t("phone-install-android-4")];
  return {
    steps: steps.map((text) => rich(text, tags)),
    // Android's shortcut opens in Chrome, not full screen.
    note: os === "ios" ? t("phone-install-ios-note") : t("phone-install-android-note"),
  };
}

function StepsSheet({ steps, note, onClose }: { steps: ReactNode[]; note: string; onClose: () => void }) {
  const t = useT();
  const title = useId();
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <div className="fixed inset-0 z-50 flex flex-col justify-end">
      <div data-testid="install-backdrop" className="absolute inset-0 animate-fade-in bg-black/40" onClick={onClose} />
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={title}
        className="relative mx-auto w-full max-w-md animate-sheet-up rounded-t-[22px] bg-paper px-5 pt-2.5 pb-[calc(18px+env(safe-area-inset-bottom))]"
      >
        <span className="mx-auto mb-3.5 block h-[5px] w-9 rounded-full bg-line" aria-hidden="true" />
        <h2 id={title} className="mb-1 text-[17px] font-semibold">
          {t("phone-install-title")}
        </h2>
        <p className="mb-4 text-[14px] leading-[1.45] text-muted">{note}</p>
        <ol className="flex flex-col gap-3.5">
          {steps.map((step, i) => (
            <li key={i} className="flex gap-3 text-[15px] leading-[1.6]">
              <span className="mt-[2px] grid h-[22px] w-[22px] shrink-0 place-items-center rounded-full bg-haze text-[12px] font-semibold">
                {i + 1}
              </span>
              <span>{step}</span>
            </li>
          ))}
        </ol>
        <button
          type="button"
          onClick={onClose}
          autoFocus
          className="mt-5 h-[44px] w-full rounded-full bg-ink text-[15px] font-semibold text-paper"
        >
          {t("phone-done")}
        </button>
      </div>
    </div>
  );
}

/**
 * Suggests adding the page to the Home Screen: one small pill, whose How opens the steps. A web
 * page can't add itself (iOS has no install prompt for pages), so the steps say where the browser
 * keeps the command. Hidden once installed or dismissed.
 */
export function InstallHint() {
  const t = useT();
  const [os] = useState(platform);
  const [shown, setShown] = useState(() => os !== null && !installed() && !dismissed());
  const [open, setOpen] = useState(false);
  if (!shown || !os) return null;

  const dismiss = () => {
    try {
      localStorage.setItem(DISMISSED_KEY, "dismissed");
    } catch {
      // Storage can be unavailable (private mode); it hides for this visit.
    }
    setShown(false);
  };

  return (
    <>
      <div className="mx-auto inline-flex items-center rounded-full bg-haze text-[14px]">
        <button
          type="button"
          aria-label={t("phone-install-how-label")}
          onClick={() => setOpen(true)}
          className="inline-flex h-9 items-center gap-2 rounded-full pr-1 pl-3.5 font-medium"
        >
          <AddToPhoneIcon />
          {t("phone-install-title")}
          <span className="rounded-full bg-ink px-2.5 py-[3px] text-[12px] font-semibold text-paper">
            {t("phone-install-how")}
          </span>
        </button>
        <button
          type="button"
          aria-label={t("phone-install-hide")}
          onClick={dismiss}
          className="grid h-9 w-9 place-items-center rounded-full text-muted"
        >
          <SmallCloseIcon />
        </button>
      </div>
      {open && <StepsSheet {...guide(os, t)} onClose={() => setOpen(false)} />}
    </>
  );
}
