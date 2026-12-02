import { useId, useState, type ReactNode } from "react";
import { getDelivery, putDelivery } from "./api";
import { CursorIcon, FolderIcon } from "./icons";
import type { DeliveryMode, DeliverySettings } from "./errors";

function messageOf(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

const KIND_LABEL = { photo: "Photo", video: "Video" } as const;
const OTHER_KINDS = { photo: "Video and files", video: "Photos and files" } as const;

/**
 * "Goes to": Paste or the Mac's save folder, switched with one tap. While an agent's request
 * is open, the shutter it asked for answers the agent, so a plain line says so instead.
 */
export function DestinationPicker({
  delivery,
  onDelivery,
  disabled,
  askedFor,
}: {
  /** The Mac's current delivery settings (null until the first `delivery` event). */
  delivery: DeliverySettings | null;
  onDelivery: (d: DeliverySettings) => void;
  disabled: boolean;
  /** The kind an open agent request asks for; null when none is open. */
  askedFor: "photo" | "video" | null;
}) {
  const [pickedMode, setPickedMode] = useState<DeliveryMode | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const group = useId();

  const mode = pickedMode ?? delivery?.mode ?? "paste";
  // No custom folder means the Mac saves to Downloads.
  const folder = delivery?.folder_name ?? "Downloads";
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

  if (askedFor) {
    return (
      <p className="flex h-[38px] max-w-full items-center gap-1.5 rounded-full bg-haze px-4 text-sm">
        <span className="shrink-0 whitespace-nowrap">
          <b className="font-semibold">{KIND_LABEL[askedFor]}</b> goes to the agent
        </span>
        <span className="min-w-0 truncate text-muted">
          · {OTHER_KINDS[askedFor]}: {mode === "paste" ? "Paste" : folder}
        </span>
      </p>
    );
  }

  const option = (value: DeliveryMode, icon: ReactNode, label: string) => (
    <label
      className={`flex min-w-0 flex-1 cursor-pointer items-center justify-center gap-1.5 rounded-full px-3 text-sm text-muted transition-colors has-[:checked]:bg-white has-[:checked]:font-semibold has-[:checked]:text-ink has-[:checked]:shadow-[0_0_0_0.5px_var(--color-line),0_1px_2px_rgba(0,0,0,.06)] has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-cursor ${off ? "cursor-default" : ""}`}
    >
      <input
        type="radio"
        name={group}
        value={value}
        checked={mode === value}
        disabled={off}
        onChange={() => change(value)}
        className="sr-only"
      />
      <span className="shrink-0">{icon}</span>
      <span className="truncate">{label}</span>
    </label>
  );

  return (
    <div className="flex w-full flex-col items-center gap-1.5">
      {error && (
        <p role="alert" className="text-center text-sm text-danger">
          {error}
        </p>
      )}
      <div
        role="radiogroup"
        aria-label="Goes to"
        className={`flex h-[38px] w-full max-w-[300px] rounded-full bg-haze p-[3px] ${off ? "opacity-40" : ""}`}
      >
        {option("paste", <CursorIcon />, "Paste")}
        {option("folder", <FolderIcon />, folder)}
      </div>
      <p className="text-center text-xs text-muted">
        {mode === "paste" ? "Into the app your Mac's cursor is in" : `Saved to ${folder} on your Mac`}
      </p>
    </div>
  );
}
