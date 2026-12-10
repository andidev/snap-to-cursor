import { useEffect, useRef, useState } from "react";
import {
  connectEvents,
  tokenWasPresented,
  uploadCapture,
  uploadFreeCapture,
  type ConnectionState,
  type PendingRequest,
} from "./api";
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
import { computer } from "./platform";
import { needsReload, reloadFor } from "./build";

/** How long an answered request, or a delivered capture, stays on screen. A result that asks
 * the owner to do something stays until they tap OK or send again (`needsAction`). */
const LINGER_MS = 4000;

/** Who a capture goes to: the agent's open request, or the owner's chosen destination. */
type Target = { kind: "request"; request: PendingRequest } | { kind: "free" };
type Outcome = { kind: "request"; id: string } | { kind: "free"; delivery: DeliveryResult };

function Preview({ url, file, sent }: { url: string; file: File; sent?: boolean }) {
  return (
    <div className="relative overflow-hidden rounded-[18px] bg-haze">
      {file.type.startsWith("video/") ? (
        <video src={url} playsInline muted className="block max-h-[34dvh] w-full object-cover" />
      ) : file.type.startsWith("image/") ? (
        <img src={url} alt="Preview of your capture" className="block max-h-[34dvh] w-full object-cover" />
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

  const touch = (req: PendingRequest) =>
    setTouched((t) => (t.some((r) => r.id === req.id) ? t : [...t, req]));
  const drop = (id: string) => setTouched((t) => t.filter((r) => r.id !== id));
  const finish = (id: string, outcome: RequestOutcome) => {
    setOutcomes((o) => ({ ...o, [id]: outcome }));
    setTimeout(() => drop(id), LINGER_MS);
  };

  const upload = useCaptureUpload<Outcome>(
    async (file, onProgress, signal) => {
      const t = target.current;
      if (t.kind === "request") {
        await uploadCapture(t.request.id, file, onProgress, signal);
        return { kind: "request", id: t.request.id };
      }
      const res = await uploadFreeCapture(file, onProgress, signal);
      // The Mac has it, but couldn't paste or save it: show it like a failed send, with
      // Try again, rather than pointing at a folder the owner never sees.
      if (res.delivery.result === "failed") throw new Error(describeDelivery(res.delivery));
      return { kind: "free", delivery: res.delivery };
    },
    {
      describe: (f) => (target.current.kind === "free" ? describeFreeFailure(f) : describeFailure(f)),
      onTouched: () => {
        const t = target.current;
        if (t.kind === "request") touch(t.request);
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
  const t = target.current;
  const failedRequestGone = failed && t.kind === "request" && !pendingIds.has(t.request.id);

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
          SnapToCursor is open in another tab. You can close this one.
        </p>
        <button
          type="button"
          onClick={takeOver}
          className="h-[42px] rounded-full bg-ink px-6 text-[15px] font-semibold text-paper"
        >
          Use this tab
        </button>
      </div>
    );
  } else if (unpaired) {
    // Paired again: start over with the new token, as if the fresh link had been opened.
    stage = <PairPanel revoked={tokenWasPresented()} onPaired={() => window.location.reload()} />;
  } else if (sending) {
    stage = (
      <>
        {t.kind === "request" && answering(t.request, true)}
        <Preview url={phase.url} file={phase.file} />
        <p className="text-center text-[15px]">Sending… {phase.percent}%</p>
      </>
    );
  } else if (failedRequestGone && t.kind === "request") {
    stage = (
      <RequestPrompt
        request={t.request}
        position={null}
        outcome={null}
        gone
        busy={false}
        onTouched={() => {}}
        onDeclined={() => {}}
        onDismiss={() => {
          upload.cancel();
          drop(t.request.id);
        }}
      />
    );
  } else if (failed) {
    stage = (
      <>
        {t.kind === "request" && answering(t.request, false)}
        <Preview url={phase.url} file={phase.file} />
        {upload.error && (
          <p role="alert" className="text-center text-[15px] leading-[1.4] text-danger">
            {upload.error}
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
          {describeDelivery(d)}
        </p>
        {canPasteAgain(d) ? (
          <div className="mx-auto flex gap-3">
            <button
              type="button"
              className="h-[42px] rounded-full bg-ink px-6 text-[15px] font-semibold text-paper disabled:opacity-40"
              onClick={upload.resend}
              disabled={conn !== "connected"}
            >
              Paste again
            </button>
            <button
              type="button"
              className="h-[42px] rounded-full px-6 text-[15px] font-semibold text-ink shadow-[inset_0_0_0_1px_var(--color-line)]"
              onClick={upload.reset}
            >
              OK
            </button>
          </div>
        ) : (
          needsAction(d) && (
            <button
              type="button"
              className="mx-auto h-[42px] rounded-full bg-ink px-6 text-[15px] font-semibold text-paper"
              onClick={upload.reset}
            >
              OK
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
        position={cards.length > 1 ? `1 of ${cards.length}` : null}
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
          Send a photo, video or file to your {computer()}. When an agent asks for one, it shows up
          here.
        </p>
        {conn === "connected" && <InstallHint />}
      </>
    );
  }

  const offline = conn !== "connected";
  const shutter = (kind: ShutterKind) => {
    const asked = !sending && !failed && activeOpen?.kind === kind;
    const mine = busyKind === kind;
    const caption = asked ? "Answer" : failed && mine ? "Retake" : { photo: "Photo", video: "Video", file: "File" }[kind];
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
            <p aria-label={`${computer()}: ${macName}`} className="truncate text-[13px] text-muted">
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
              Try again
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
