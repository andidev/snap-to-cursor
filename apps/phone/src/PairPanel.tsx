import { useEffect, useRef, useState } from "react";
import { askToPair, awaitPairAnswer, type PairTicket } from "./api";
import { ApiError, describePairFailure } from "./errors";
import { computer } from "./platform";

type Step =
  | { kind: "idle" }
  | { kind: "asking" }
  | { kind: "waiting"; ticket: PairTicket }
  | { kind: "paired" }
  | { kind: "denied" }
  | { kind: "expired" }
  | { kind: "failed"; message: string };

const button = "h-[42px] rounded-full bg-ink px-6 text-[15px] font-semibold text-white disabled:opacity-40";
const quiet = "text-[15px] text-muted underline underline-offset-2";

/**
 * Shown when the Mac rejects this phone: one tap asks the Mac to pair it, the owner allows it in
 * Settings, and `onPaired` runs with the new token saved.
 */
export function PairPanel({ revoked, onPaired }: { revoked: boolean; onPaired: () => void }) {
  const [step, setStep] = useState<Step>({ kind: "idle" });
  const abort = useRef<AbortController | null>(null);
  useEffect(() => () => abort.current?.abort(), []);

  const ask = async () => {
    abort.current?.abort();
    const controller = new AbortController();
    abort.current = controller;
    setStep({ kind: "asking" });
    try {
      const ticket = await askToPair();
      if (controller.signal.aborted) return;
      setStep({ kind: "waiting", ticket });
      const answer = await awaitPairAnswer(ticket, controller.signal);
      if (controller.signal.aborted) return;
      if (answer === "allowed") {
        setStep({ kind: "paired" });
        onPaired();
      } else {
        setStep({ kind: answer === "denied" ? "denied" : "expired" });
      }
    } catch (e) {
      if (controller.signal.aborted) return;
      setStep({ kind: "failed", message: e instanceof ApiError ? describePairFailure(e.failure) : "Something went wrong. Try again." });
    }
  };
  const cancel = () => {
    abort.current?.abort();
    setStep({ kind: "idle" });
  };

  if (step.kind === "waiting") {
    return (
      <div role="status" className="mx-auto flex max-w-[18rem] flex-col items-center gap-3 text-center">
        <p className="text-[15px] leading-[1.45]">
          On your {computer()}, click <b className="font-semibold">Allow</b> if SnapToCursor shows this code:
        </p>
        <p aria-label="Pairing code" className="font-mono text-[34px] font-semibold tracking-[0.3em]">
          {step.ticket.code}
        </p>
        <button type="button" className={quiet} onClick={cancel}>
          Cancel
        </button>
      </div>
    );
  }
  if (step.kind === "paired") {
    return (
      <p role="status" className="text-center text-[15px] font-semibold text-ok">
        Paired
      </p>
    );
  }

  const lead = {
    idle: revoked ? "This phone isn't paired anymore." : "This phone isn't paired yet.",
    asking: revoked ? "This phone isn't paired anymore." : "This phone isn't paired yet.",
    denied: `Your ${computer()} didn't allow this phone.`,
    expired: `Nobody answered on your ${computer()} in time.`,
    failed: step.kind === "failed" ? step.message : "",
  }[step.kind];
  const again = step.kind === "denied" || step.kind === "expired" || step.kind === "failed";

  return (
    <div className="mx-auto flex max-w-[18rem] flex-col items-center gap-4 text-center">
      <p role="alert" className="text-[15px] leading-[1.45]">
        {lead}
      </p>
      <button type="button" className={button} disabled={step.kind === "asking"} onClick={() => void ask()}>
        {again ? "Ask again" : `Ask your ${computer()} to pair`}
      </button>
      <p className="text-[13px] leading-[1.4] text-muted">
        Or scan the QR code in SnapToCursor's Settings on your {computer()}.
      </p>
    </div>
  );
}
