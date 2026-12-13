import { useEffect, useRef, useState, type PointerEvent } from "react";
import { useT } from "./i18n";
import { decline, type PendingRequest } from "./api";
import { ApiError, describeFailure } from "./errors";

export type RequestOutcome = "sent" | "declined";

function messageOf(err: unknown): string {
  return err instanceof ApiError || err instanceof Error ? err.message : String(err);
}

/**
 * The agent's ask, shown above the thumb buttons, which answer it. Decline opens a reason
 * field and a confirm button so a stray tap never declines.
 */
export function RequestPrompt({
  request,
  position,
  outcome,
  gone,
  busy,
  onTouched,
  onDeclined,
  onDismiss,
}: {
  request: PendingRequest;
  /** "1 of 2" when more requests wait, else null. */
  position: string | null;
  outcome: RequestOutcome | null;
  /** The Mac no longer lists the request. */
  gone: boolean;
  /** A capture for it is sending. */
  busy: boolean;
  onTouched: () => void;
  onDeclined: () => void;
  onDismiss: () => void;
}) {
  const t = useT();
  const [declining, setDeclining] = useState(false);
  const [reason, setReason] = useState("");
  const [error, setError] = useState<string | null>(null);
  // iOS scrolls only the focused field above the keyboard, leaving Decline and Keep under it (in
  // Chrome, under its keyboard toolbar, whose card button a tap there opens). While the reason has
  // focus, scroll whenever the visible area changes so the buttons sit just above the keyboard.
  const buttonsRow = useRef<HTMLDivElement>(null);
  const unfollow = useRef<(() => void) | null>(null);
  const stopKeepingButtonsInView = () => {
    unfollow.current?.();
    unfollow.current = null;
  };
  const keepButtonsInView = () => {
    const vv = window.visualViewport;
    if (!vv) return;
    stopKeepingButtonsInView();
    const fit = () => {
      const row = buttonsRow.current;
      if (!row) return;
      const over = row.getBoundingClientRect().bottom + 12 - (vv.offsetTop + vv.height);
      if (over > 0) window.scrollBy({ top: over });
    };
    vv.addEventListener("resize", fit);
    vv.addEventListener("scroll", fit);
    unfollow.current = () => {
      vv.removeEventListener("resize", fit);
      vv.removeEventListener("scroll", fit);
    };
    fit();
  };
  useEffect(() => stopKeepingButtonsInView, []);
  const isVideo = request.kind === "video";
  const ask = isVideo
    ? request.max_seconds
      ? t("phone-asks-video-seconds", { seconds: request.max_seconds })
      : t("phone-asks-video")
    : t("phone-asks-photo");

  const send = () => {
    setError(null);
    onTouched();
    decline(request.id, reason.trim() || undefined)
      .then(onDeclined)
      .catch((err: unknown) => setError(messageOf(err)));
  };

  // With the keyboard open, iOS spends a tap on closing it and scrolls the page back, so the
  // click lands elsewhere. A touch acts on lifting the finger, which stays on the button.
  const touched = useRef(false);
  const onTap = (fn: () => void) => ({
    onPointerUp: (e: PointerEvent) => {
      if (e.pointerType === "mouse") return;
      touched.current = true;
      fn();
    },
    onClick: () => {
      if (touched.current) {
        touched.current = false;
        return;
      }
      fn();
    },
  });

  let footer;
  if (outcome === "sent") {
    footer = <p className="mt-4 text-[15px] font-semibold text-ok">{t("phone-sent-to-agent")}</p>;
  } else if (outcome === "declined") {
    footer = <p className="mt-4 text-[15px] font-semibold text-muted">{t("phone-declined")}</p>;
  } else if (gone) {
    footer = (
      <div className="mt-4">
        <p role="alert" className="text-[15px] text-danger">
          {describeFailure({ status: 404 }, t)}
        </p>
        <button type="button" onClick={onDismiss} className="mt-3 h-11 rounded-full bg-haze px-5 text-[15px] font-semibold">
          {t("phone-dismiss")}
        </button>
      </div>
    );
  } else if (declining) {
    footer = (
      <form
        className="mt-4 flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          send();
        }}
      >
        <input
          type="text"
          aria-label={t("phone-reason")}
          placeholder={t("phone-reason")}
          enterKeyHint="send"
          // A free-text reason: no saved addresses or cards.
          autoComplete="off"
          onFocus={keepButtonsInView}
          onBlur={stopKeepingButtonsInView}
          // The computer takes at most 4 KiB for a decline; 500 characters fits with room to spare.
          maxLength={500}
          value={reason}
          onChange={(e) => setReason(e.target.value)}
          className="h-11 rounded-xl border border-line px-3 text-base outline-none focus:border-cursor"
        />
        <div ref={buttonsRow} className="flex gap-2">
          <button type="button" {...onTap(send)} className="h-11 rounded-full bg-ink px-5 text-[15px] font-semibold text-paper">
            {t("phone-decline")}
          </button>
          <button type="button" {...onTap(() => setDeclining(false))} className="h-11 rounded-full bg-haze px-5 text-[15px] font-semibold">
            {t("phone-keep")}
          </button>
        </div>
      </form>
    );
  } else {
    footer = (
      <div className="mt-3.5 flex items-center gap-3.5 text-sm text-muted">
        {position && <span>{position}</span>}
        <button
          type="button"
          disabled={busy}
          onClick={() => {
            onTouched();
            setDeclining(true);
          }}
          className="underline underline-offset-[3px] disabled:opacity-40"
        >
          {t("phone-decline")}
        </button>
      </div>
    );
  }

  return (
    <section className="border-l-2 border-cursor py-0.5 pl-4">
      <p className="mb-2 text-[13px] font-semibold text-cursor">{ask}</p>
      <p className="text-[22px] leading-[1.3] font-semibold tracking-[-0.015em]">{request.prompt}</p>
      {footer}
      {error && (
        <p role="alert" className="mt-3 text-[15px] text-danger">
          {error}
        </p>
      )}
    </section>
  );
}
