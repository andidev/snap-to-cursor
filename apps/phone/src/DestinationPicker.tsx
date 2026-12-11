import { useState } from "react";
import { getDelivery, putDelivery } from "./api";
import { CursorIcon } from "./icons";
import type { DeliveryMode, DeliverySettings } from "./errors";
import { useT } from "./i18n";
import { computerKind } from "./platform";

function messageOf(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

/**
 * "Paste at cursor": on, a capture is also pasted where the computer's cursor is; off, it is
 * only saved and copied (it is always both). While an agent's request
 * is open, every button answers the agent, so a plain line says so instead.
 */
export function DestinationPicker({
  delivery,
  onDelivery,
  disabled,
  agentAsking,
}: {
  /** The Mac's current delivery settings (null until the first `delivery` event). */
  delivery: DeliverySettings | null;
  onDelivery: (d: DeliverySettings) => void;
  disabled: boolean;
  /** An agent's request is open: whatever is sent answers it. */
  agentAsking: boolean;
}) {
  const [pickedMode, setPickedMode] = useState<DeliveryMode | null>(null);
  const t = useT();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const mode = pickedMode ?? delivery?.mode ?? "paste";
  // No custom folder means the Mac saves to Downloads.
  const folder = delivery?.folder_name ?? t("phone-downloads");
  const off = disabled || saving;

  const change = (next: DeliveryMode) => {
    if (next === mode) return;
    setPickedMode(next);
    setSaving(true);
    setError(null);
    putDelivery(next)
      .then((d) => {
        onDelivery(d);
        setPickedMode(null);
      })
      .catch((err: unknown) => {
        setError(messageOf(err));
        setPickedMode(null);
        // Show what the Mac actually has, in case the stream is behind.
        getDelivery().then(onDelivery, () => {});
      })
      .finally(() => setSaving(false));
  };

  if (agentAsking) {
    return (
      <p className="flex h-[38px] max-w-full items-center rounded-full bg-haze px-4 text-sm">
        {t("phone-sends-to-agent")}
      </p>
    );
  }

  const pasteOn = mode === "paste";
  return (
    <div className="flex w-full flex-col items-center gap-1.5">
      {error && (
        <p role="alert" className="text-center text-sm text-danger">
          {error}
        </p>
      )}
      <button
        type="button"
        role="switch"
        aria-checked={pasteOn}
        aria-label={t("phone-paste-at-cursor")}
        disabled={off}
        onClick={() => change(pasteOn ? "folder" : "paste")}
        className={`flex h-[38px] max-w-[300px] items-center gap-2.5 rounded-full bg-haze pr-1.5 pl-4 text-sm focus-visible:outline-2 focus-visible:outline-cursor ${off ? "opacity-40" : ""}`}
      >
        <span className="shrink-0 text-muted">
          <CursorIcon />
        </span>
        <span className="font-medium">{t("phone-paste-at-cursor")}</span>
        <span
          aria-hidden="true"
          className={`relative h-[26px] w-[44px] shrink-0 rounded-full transition-colors ${pasteOn ? "bg-[#34c759]" : "bg-switch-off"}`}
        >
          <span
            className={`absolute top-[2px] size-[22px] rounded-full bg-white shadow-[0_1px_2px_rgba(0,0,0,.2)] transition-[left] ${pasteOn ? "left-[20px]" : "left-[2px]"}`}
          />
        </span>
      </button>
      <p className="text-center text-xs text-muted">
        {pasteOn
          ? t("phone-paste-on-hint", { computer: computerKind(), folder })
          : t("phone-paste-off-hint", { computer: computerKind(), folder })}
      </p>
    </div>
  );
}
