import { useState } from "react";
import { getDelivery, putDelivery } from "./api";
import { ChevronDown } from "./icons";
import type { DeliveryMode, DeliverySettings } from "./errors";

function messageOf(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

/** "Goes to": a pill over a native <select>, so iOS shows its own picker. */
export function DestinationPicker({
  delivery,
  onDelivery,
  disabled,
}: {
  /** The Mac's current delivery settings (null until the first `delivery` event). */
  delivery: DeliverySettings | null;
  onDelivery: (d: DeliverySettings) => void;
  disabled: boolean;
}) {
  const [pickedMode, setPickedMode] = useState<DeliveryMode | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const mode = pickedMode ?? delivery?.mode ?? "paste";
  const labels: Record<DeliveryMode, string> = {
    paste: "Paste at cursor",
    downloads: "Downloads",
    folder: `Custom folder (${delivery?.folder_name ?? "not set"})`,
  };
  const off = disabled || saving;

  const change = (next: DeliveryMode) => {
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

  return (
    <div className="flex flex-col items-center gap-2">
      {error && (
        <p role="alert" className="text-center text-sm text-danger">
          {error}
        </p>
      )}
      <label
        className={`relative inline-flex h-[34px] items-center gap-1.5 rounded-full bg-haze px-3.5 text-sm has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-cursor ${off ? "opacity-40" : ""}`}
      >
        <span className="text-muted" aria-hidden="true">
          Goes to
        </span>
        <b className="font-semibold" aria-hidden="true">
          {labels[mode]}
        </b>
        <ChevronDown />
        <select
          aria-label="Goes to"
          value={mode}
          disabled={off}
          onChange={(e) => change(e.target.value as DeliveryMode)}
          className="absolute inset-0 cursor-pointer appearance-none opacity-0"
        >
          <option value="paste">{labels.paste}</option>
          <option value="downloads">{labels.downloads}</option>
          <option value="folder">{labels.folder}</option>
        </select>
      </label>
    </div>
  );
}
