import { useEffect, useRef, useState } from "react";
import { askToPair, awaitPairAnswer, type PairTicket } from "./session";
import { ApiError, describePairFailure } from "./errors";
import { useT } from "./i18n";
import { computerKind } from "./platform";
import { rich } from "@snaptocursor/i18n";

type Step =
  | { kind: "idle" }
  | { kind: "asking" }
  | { kind: "waiting"; ticket: PairTicket }
  | { kind: "paired" }
  | { kind: "denied" }
  | { kind: "expired" }
  | { kind: "failed"; message: string };

const button = "h-[42px] rounded-full bg-ink px-6 text-[15px] font-semibold text-paper disabled:opacity-40";
const quiet = "text-[15px] text-muted underline underline-offset-2";

/**
 * Shown when the Mac rejects this phone: one tap asks the Mac to pair it, the owner allows it in
 * Settings, and `onPaired` runs with the agreed key saved.
 */
export function PairPanel({ revoked, onPaired }: { revoked: boolean; onPaired: () => void }) {
  const t = useT();
  const computer = computerKind();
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
      setStep({ kind: "failed", message: e instanceof ApiError ? describePairFailure(e.failure, t) : t("phone-something-went-wrong") });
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
          {rich(t("phone-pair-confirm", { computer }), { b: (c) => <b className="font-semibold">{c}</b> })}
        </p>
        <p aria-label={t("phone-pairing-code")} className="font-mono text-[34px] font-semibold tracking-[0.3em]">
          {step.ticket.code}
        </p>
        <button type="button" className={quiet} onClick={cancel}>
          {t("phone-cancel")}
        </button>
      </div>
    );
  }
  if (step.kind === "paired") {
    return (
      <p role="status" className="text-center text-[15px] font-semibold text-ok">
        {t("phone-paired")}
      </p>
    );
  }

  const lead = {
    idle: revoked ? t("phone-unpaired-anymore") : t("phone-unpaired-yet"),
    asking: revoked ? t("phone-unpaired-anymore") : t("phone-unpaired-yet"),
    denied: t("phone-pair-denied", { computer }),
    expired: t("phone-pair-expired", { computer }),
    failed: step.kind === "failed" ? step.message : "",
  }[step.kind];
  const again = step.kind === "denied" || step.kind === "expired" || step.kind === "failed";

  return (
    <div className="mx-auto flex max-w-[18rem] flex-col items-center gap-4 text-center">
      <p role="alert" className="text-[15px] leading-[1.45]">
        {lead}
      </p>
      <button type="button" className={button} disabled={step.kind === "asking"} onClick={() => void ask()}>
        {again ? t("phone-ask-again") : t("phone-ask-to-pair", { computer })}
      </button>
      <p className="text-[13px] leading-[1.4] text-muted">
        {t("phone-or-scan", { computer })}
      </p>
    </div>
  );
}
