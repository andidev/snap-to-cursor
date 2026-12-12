import { useEffect, useRef, useState } from "react";
import { connectEvents, uploadCapture, uploadFreeCapture, type ConnectionState, type PendingRequest } from "./api";
import { ConnectionBadge } from "./ConnectionBadge";
import { DestinationPicker } from "./DestinationPicker";
import { InstallHint } from "./InstallHint";
import { PairPanel } from "./PairPanel";
import { RequestPrompt, type RequestOutcome } from "./RequestPrompt";
import { Shutter, type ShutterKind } from "./Shutter";
import { CheckIcon, FileIcon, IBeamCaret } from "./icons";
import {
  canPasteAgain,
  describeDelivery,
  describeFailure,
  describeFreeFailure,
  type DeliveryResult,
  type DeliverySettings,
  needsAction,
} from "./errors";
import { useCaptureUpload } from "./useCaptureUpload";
import { useNewestTab } from "./newestTab";
import { computerKind } from "./platform";
import { useT } from "./i18n";
import { wasRevoked } from "./session";
import { needsReload, reloadFor } from "./build";

/** How long an answered request, or a delivered capture, stays on screen. A result that asks
 * the owner to do something stays until they tap OK or send again (`needsAction`). */
const LINGER_MS = 4000;

/** Who a capture goes to: the agent's open request, or the owner's chosen destination. */
type Target = { kind: "request"; request: PendingRequest } | { kind: "free" };
type Outcome = { kind: "request"; id: string } | { kind: "free"; delivery: DeliveryResult };

function Preview({ url, file, sent }: { url: string; file: File; sent?: boolean }) {
  const t = useT();
  return (
    <div className="relative overflow-hidden rounded-[18px] bg-haze">
      {file.type.startsWith("video/") ? (
        <video src={url} playsInline muted className="block max-h-[34dvh] w-full object-cover" />
      ) : file.type.startsWith("image/") ? (
        <img src={url} alt={t("phone-preview-alt")} className="block max-h-[34dvh] w-full object-cover" />
      ) : (
        <div className="flex h-[120px] flex-col items-center justify-center gap-2 px-4">
          <FileIcon />
          <p className="max-w-full truncate text-[15px]">{file.name}</p>
        </div>
      )}
      {sent && (
        <span className="absolute right-3 bottom-3 grid h-[34px] w-[34px] place-items-center rounded-full bg-ok">
          <CheckIcon />
        </span>
      )}
    </div>
  );
}

/** The Mac's name, which the Mac writes into the page it serves (absent in dev and tests). */
export function macNameFromPage(doc: Document = document): string | null {
  const name = doc.querySelector('meta[name="snaptocursor-mac"]')?.getAttribute("content")?.trim();
  return name || null;
}

export default function App() {
  const t = useT();
  // Read once: the page is fetched fresh each time the Home Screen app opens.
  const [macName] = useState(macNameFromPage);
  const [pending, setPending] = useState<PendingRequest[]>([]);
  // Requests the user worked on stay on screen whatever the pending list says, so a
  // confirmation or "gone" message is never lost to an early SSE update.
  const [touched, setTouched] = useState<PendingRequest[]>([]);
  const [outcomes, setOutcomes] = useState<Record<string, RequestOutcome>>({});
  const [conn, setConn] = useState<ConnectionState>("reconnecting");
  const [delivery, setDelivery] = useState<DeliverySettings | null>(null);
  // While a reason is typed the keyboard is up; the pinned dock would ride above it and cover
  // the field and its buttons, so it steps aside until the field loses focus.
  const [typing, setTyping] = useState(false);
  /** The button the current capture was picked with: it shows the progress and Cancel. */
  const [picked, setPicked] = useState<ShutterKind>("photo");
  const target = useRef<Target>({ kind: "free" });
  const linger = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  useEffect(() => () => clearTimeout(linger.current), []);
  // A focused field that is removed (its request answered elsewhere, or gone) fires no blur in
  // WebKit, so the capture buttons would stay hidden: let go once the field has left the page.
  useEffect(() => {
    if (typing && !(document.activeElement instanceof HTMLInputElement)) setTyping(false);
  });

  const touch = (req: PendingRequest) =>
    setTouched((t) => (t.some((r) => r.id === req.id) ? t : [...t, req]));
  const drop = (id: string) => setTouched((t) => t.filter((r) => r.id !== id));
  const finish = (id: string, outcome: RequestOutcome) => {
    setOutcomes((o) => ({ ...o, [id]: outcome }));
    setTimeout(() => drop(id), LINGER_MS);
  };

  const upload = useCaptureUpload<Outcome>(
    async (file, onProgress, signal, onWaiting) => {
      const to = target.current;
      if (to.kind === "request") {
        await uploadCapture(to.request.id, file, onProgress, signal, onWaiting);
        return { kind: "request", id: to.request.id };
      }
      const res = await uploadFreeCapture(file, onProgress, signal, onWaiting);
      // The Mac has it, but couldn't paste or save it: show it like a failed send, with
      // Try again, rather than pointing at a folder the owner never sees.
      if (res.delivery.result === "failed") throw new Error(describeDelivery(res.delivery, t));
      return { kind: "free", delivery: res.delivery };
    },
    {
      describe: (f) => (target.current.kind === "free" ? describeFreeFailure(f, t) : describeFailure(f, t)),
      onTouched: () => {
        const to = target.current;
        if (to.kind === "request") touch(to.request);
      },
      onSent: (out) => {
        if (out.kind === "request") {
          finish(out.id, "sent");
          upload.reset();
          return;
        }
        clearTimeout(linger.current);
        if (!needsAction(out.delivery)) linger.current = setTimeout(upload.reset, LINGER_MS);
      },
    },
  );
  const { phase } = upload;
  // Only the newest tab of this page listens to the Mac; an older one waits until tapped.
  const { replaced, takeOver } = useNewestTab(phase.kind === "uploading");
  // A newer page than this one, announced by the Mac after an update.
  const [newBuild, setNewBuild] = useState<string | null>(null);
  useEffect(
    () =>
      replaced
        ? undefined
        : connectEvents(setPending, setConn, setDelivery, (b) => setNewBuild(needsReload(b) ? b : null)),
    [replaced],
  );
  // Reload into it once nothing would be lost: no capture on screen, no reason being typed, no
  // answered request still showing its confirmation.
  const settled = phase.kind === "idle" && !typing && touched.length === 0;
  useEffect(() => {
    if (newBuild && settled) reloadFor(newBuild);
  }, [newBuild, settled]);

  const pendingIds = new Set(pending.map((p) => p.id));
  const extra = touched.filter((t) => !pendingIds.has(t.id));
  const cards = [...pending, ...extra].filter((r) => !(outcomes[r.id] && !touched.some((t) => t.id === r.id)));
  const active = cards[0] ?? null;
  const activeOpen = active && !outcomes[active.id] && pendingIds.has(active.id) ? active : null;

  const pick = (kind: ShutterKind, file: File) => {
    clearTimeout(linger.current);
    setPicked(kind);
    // While an agent waits, every button answers it: a video, or a file made earlier, may be
    // the better answer than the kind it asked for.
    target.current = activeOpen ? { kind: "request", request: activeOpen } : { kind: "free" };
    upload.pick(file);
  };

  const unpaired = conn === "unpaired";
  const sending = phase.kind === "uploading";
  const failed = phase.kind === "failed";
  const busyKind = phase.kind === "idle" ? null : picked;
  const to = target.current;
  const failedRequestGone = failed && to.kind === "request" && !pendingIds.has(to.request.id);

  /** The request a capture is being sent for, above its preview; it can still be declined. */
  const answering = (request: PendingRequest, busy: boolean) => (
    <RequestPrompt
      key={request.id}
      request={request}
      position={null}
      outcome={null}
      gone={false}
      busy={busy}
      onTouched={() => touch(request)}
      onDeclined={() => {
        upload.cancel();
        finish(request.id, "declined");
      }}
      onDismiss={() => {}}
    />
  );

  let stage;
  if (replaced) {
    stage = (
      <div className="flex flex-col items-center gap-3.5 text-center">
        <p className="max-w-[18rem] text-[15px] leading-[1.45] text-muted">
          {t("phone-other-tab")}
        </p>
        <button
          type="button"
          onClick={takeOver}
          className="h-[42px] rounded-full bg-ink px-6 text-[15px] font-semibold text-paper"
        >
          {t("phone-use-this-tab")}
        </button>
      </div>
    );
  } else if (unpaired) {
    // Paired again: start over with the new key, as if the page had just been opened.
    stage = <PairPanel revoked={wasRevoked()} onPaired={() => window.location.reload()} />;
  } else if (sending) {
    stage = (
      <>
        {to.kind === "request" && answering(to.request, true)}
        <Preview url={phase.url} file={phase.file} />
        {phase.waiting ? (
          <div role="status" className="text-center text-[15px] leading-[1.4]">
            <p className="font-semibold">{t("phone-sending-waiting")}</p>
            <p className="text-muted">
              {t("phone-sending-waiting-detail", { pct: phase.percent, computer: computerKind() })}
            </p>
          </div>
        ) : (
          <p className="text-center text-[15px]">{t("phone-sending", { percent: phase.percent })}</p>
        )}
      </>
    );
  } else if (failedRequestGone && to.kind === "request") {
    stage = (
      <RequestPrompt
        request={to.request}
        position={null}
        outcome={null}
        gone
        busy={false}
        onTouched={() => {}}
        onDeclined={() => {}}
        onDismiss={() => {
          upload.cancel();
          drop(to.request.id);
        }}
      />
    );
  } else if (failed) {
    stage = (
      <>
        {to.kind === "request" && answering(to.request, false)}
        <Preview url={phase.url} file={phase.file} />
        {upload.error && (
          <p role="alert" className="text-center text-[15px] leading-[1.4] text-danger">
            {upload.error}
          </p>
        )}
        {phase.expired && (
          <p className="text-center text-[15px] leading-[1.4] text-muted">
            {t("phone-sending-expired-detail", { computer: computerKind() })}
          </p>
        )}
      </>
    );
  } else if (
    phase.kind === "sent" &&
    phase.result.kind === "free" &&
    // A result waiting for OK gives way to an agent's request; it comes back once that's done.
    !(activeOpen && needsAction(phase.result.delivery))
  ) {
    const d = phase.result.delivery;
    stage = (
      <>
        <Preview url={phase.url} file={phase.file} sent />
        <p role="status" className="text-center text-[15px] leading-[1.4] font-semibold text-ok">
          {describeDelivery(d, t)}
        </p>
        {canPasteAgain(d) ? (
          <div className="mx-auto flex gap-3">
            <button
              type="button"
              className="h-[42px] rounded-full bg-ink px-6 text-[15px] font-semibold text-paper disabled:opacity-40"
              onClick={upload.resend}
              disabled={conn !== "connected"}
            >
              {t("phone-paste-again")}
            </button>
            <button
              type="button"
              className="h-[42px] rounded-full px-6 text-[15px] font-semibold text-ink shadow-[inset_0_0_0_1px_var(--color-line)]"
              onClick={upload.reset}
            >
              {t("phone-ok")}
            </button>
          </div>
        ) : (
          needsAction(d) && (
            <button
              type="button"
              className="mx-auto h-[42px] rounded-full bg-ink px-6 text-[15px] font-semibold text-paper"
              onClick={upload.reset}
            >
              {t("phone-ok")}
            </button>
          )
        )}
      </>
    );
  } else if (active) {
    stage = (
      <RequestPrompt
        key={active.id}
        request={active}
        position={cards.length > 1 ? t("phone-request-position", { count: cards.length }) : null}
        outcome={outcomes[active.id] ?? null}
        gone={!pendingIds.has(active.id)}
        busy={false}
        onTouched={() => touch(active)}
        onDeclined={() => finish(active.id, "declined")}
        onDismiss={() => drop(active.id)}
      />
    );
  } else {
    stage = (
      <>
        <p className="mx-auto max-w-[18rem] text-center text-[15px] leading-[1.45] text-muted">
          {t("phone-idle-hint", { computer: computerKind() })}
        </p>
        {conn === "connected" && <InstallHint />}
      </>
    );
  }

  const offline = conn !== "connected";
  const shutter = (kind: ShutterKind) => {
    const asked = !sending && !failed && activeOpen?.kind === kind;
    const mine = busyKind === kind;
    const caption = asked
      ? t("phone-shutter-answer")
      : failed && mine
        ? t("phone-shutter-retake")
        : { photo: t("phone-shutter-photo"), video: t("phone-shutter-video"), file: t("phone-shutter-file") }[kind];
    return (
      <Shutter
        kind={kind}
        caption={caption}
        asked={asked}
        sending={sending && mine ? phase.percent : null}
        dimmed={sending && !mine}
        disabled={offline}
        onPick={(file) => pick(kind, file)}
        onCancel={upload.cancel}
      />
    );
  };

  return (
    <main
      className="mx-auto flex min-h-[100dvh] max-w-md flex-col px-5 pt-3.5"
      onFocus={(e) => setTyping(e.target instanceof HTMLInputElement && e.target.type === "text")}
      onBlur={() => setTyping(false)}
    >
      <header className="flex h-8 shrink-0 items-center justify-between gap-3">
        <div className="flex min-w-0 items-center gap-2">
          <h1 className="flex shrink-0 items-center gap-[3px] text-[15px] font-semibold tracking-[-0.01em]">
            SnapToCursor
            <IBeamCaret height={18} />
          </h1>
          {macName && (
            <p aria-label={t("phone-computer-name-label", { computer: computerKind(), name: macName })} className="truncate text-[13px] text-muted">
              {macName}
            </p>
          )}
        </div>
        {!replaced && <ConnectionBadge state={conn} />}
      </header>

      <section className="flex flex-1 flex-col justify-center gap-3.5 py-6">
        {stage}
        {phase.kind === "idle" && upload.error && (
          <p role="alert" className="text-center text-[15px] text-danger">
            {upload.error}
          </p>
        )}
      </section>

      {/* Pinned to the bottom of the screen, so the buttons stay under the thumb however long the page gets. */}
      {!unpaired && !replaced && !typing && (
        <div className="sticky bottom-0 flex flex-col items-center gap-[18px] bg-paper pt-3 pb-[calc(18px+env(safe-area-inset-bottom))]">
          {failed && !failedRequestGone ? (
            <button
              type="button"
              onClick={upload.retry}
              disabled={offline}
              className="h-[42px] rounded-full bg-ink px-6 text-[15px] font-semibold text-paper disabled:opacity-40"
            >
              {phase.kind === "failed" && phase.expired ? t("phone-send-again") : t("phone-try-again")}
            </button>
          ) : (
            <DestinationPicker
              delivery={delivery}
              onDelivery={setDelivery}
              disabled={offline || sending}
              agentAsking={activeOpen !== null}
            />
          )}
          {/* Photo in the middle, video to its left, as in the iPhone camera. The order never
              changes, so a thumb that knows where Photo is never lands on another button. */}
          <div className="flex w-full justify-center gap-8">
            {shutter("video")}
            {shutter("photo")}
            {shutter("file")}
          </div>
        </div>
      )}
    </main>
  );
}
