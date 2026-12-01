import { useEffect, useRef, useState } from "react";
import { getDelivery, putDelivery, uploadFreeCapture, type ConnectionState } from "./api";
import {
  describeDelivery,
  describeFreeFailure,
  type DeliveryMode,
  type DeliveryResult,
  type DeliverySettings,
} from "./errors";
import { useCaptureUpload } from "./useCaptureUpload";

/** How long the delivery confirmation stays visible. */
const CONFIRMATION_LINGER_MS = 4000;

function messageOf(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

const BUTTON =
  "block w-full cursor-pointer rounded-2xl bg-blue-600 px-6 py-5 text-center text-xl font-semibold text-white active:bg-blue-700 has-[:disabled]:cursor-not-allowed has-[:disabled]:opacity-50";

/** Captures the owner starts from the phone: always visible, with a "Goes to" picker. */
export function SendSection({
  conn,
  delivery,
  onDelivery,
}: {
  conn: ConnectionState;
  /** The Mac's current delivery settings (null until the first `delivery` event). */
  delivery: DeliverySettings | null;
  onDelivery: (d: DeliverySettings) => void;
}) {
  const [confirmation, setConfirmation] = useState<DeliveryResult | null>(null);
  const [pickedMode, setPickedMode] = useState<DeliveryMode | null>(null);
  const [saving, setSaving] = useState(false);
  const [pickerError, setPickerError] = useState<string | null>(null);
  const lingerTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  const { phase, error, previewUrl, pick, retry, cancel, reset } = useCaptureUpload(
    (file, onProgress, signal) => uploadFreeCapture(file, onProgress, signal),
    {
      describe: describeFreeFailure,
      onSent: (res) => {
        setConfirmation(res.delivery);
        clearTimeout(lingerTimer.current);
        lingerTimer.current = setTimeout(() => {
          setConfirmation(null);
          reset();
        }, CONFIRMATION_LINGER_MS);
      },
    },
  );
  useEffect(() => () => clearTimeout(lingerTimer.current), []);

  const disabled = conn !== "connected";
  const busy = phase.kind === "uploading";
  const mode = pickedMode ?? delivery?.mode ?? "paste";
  const folderLabel = `Custom folder (${delivery?.folder_name ?? "not set"})`;
  const isVideo = phase.kind === "uploading" || phase.kind === "failed" ? phase.file.type.startsWith("video/") : false;

  const changeMode = (next: DeliveryMode) => {
    setPickedMode(next);
    setSaving(true);
    setPickerError(null);
    putDelivery(next)
      .then((d) => {
        onDelivery(d);
        setPickedMode(null);
      })
      .catch((err: unknown) => {
        setPickerError(messageOf(err));
        setPickedMode(null);
        // Show what the Mac actually has, in case the stream is behind.
        getDelivery().then(onDelivery, () => {});
      })
      .finally(() => setSaving(false));
  };

  const fileInput = (accept: string) => (
    <input
      type="file"
      accept={accept}
      capture="environment"
      className="sr-only"
      disabled={disabled}
      onChange={(e) => {
        const file = e.target.files?.[0];
        e.target.value = "";
        if (file) pick(file);
      }}
    />
  );

  return (
    <section className="rounded-2xl border border-gray-200 bg-white p-4 shadow-sm">
      <h2 className="text-lg font-semibold">Send to your Mac</h2>

      <label className="mt-3 block text-sm text-gray-600">
        Goes to
        <select
          value={mode}
          disabled={disabled || saving}
          onChange={(e) => changeMode(e.target.value as DeliveryMode)}
          className="mt-1 block w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-base text-black disabled:opacity-50"
        >
          <option value="paste">Paste at cursor</option>
          <option value="downloads">Downloads</option>
          <option value="folder">{folderLabel}</option>
        </select>
      </label>
      {pickerError && (
        <p role="alert" className="mt-2 text-red-600">
          {pickerError}
        </p>
      )}

      {previewUrl && (
        <div className="mt-4">
          {isVideo ? (
            <video src={previewUrl} controls playsInline className="w-full rounded-lg" />
          ) : (
            <img src={previewUrl} alt="Preview of your capture" className="w-full rounded-lg" />
          )}
        </div>
      )}

      {phase.kind === "idle" && (
        <div className="mt-4 flex flex-col gap-3">
          <label className={BUTTON}>
            Take photo
            {fileInput("image/*")}
          </label>
          <label className={BUTTON}>
            Record video
            {fileInput("video/*")}
          </label>
        </div>
      )}

      {busy && (
        <>
          <p className="mt-3 text-center">Sending… {phase.percent}%</p>
          <button
            type="button"
            onClick={cancel}
            className="mt-3 w-full rounded-2xl bg-gray-200 px-4 py-4 text-lg font-semibold"
          >
            Cancel
          </button>
        </>
      )}

      {phase.kind === "failed" && (
        <div className="mt-4 flex gap-3">
          <button
            type="button"
            onClick={retry}
            disabled={disabled}
            className="flex-1 rounded-2xl bg-blue-600 px-4 py-4 text-lg font-semibold text-white disabled:opacity-50"
          >
            Try again
          </button>
          <button
            type="button"
            onClick={cancel}
            className="flex-1 rounded-2xl bg-gray-200 px-4 py-4 text-lg font-semibold"
          >
            Retake
          </button>
        </div>
      )}

      {phase.kind === "sent" && confirmation && (
        <p
          role="status"
          className={`mt-4 text-lg font-semibold ${confirmation.result === "failed" ? "text-red-600" : "text-green-700"}`}
        >
          {describeDelivery(confirmation)}
        </p>
      )}

      {error && (
        <p role="alert" className="mt-3 text-red-600">
          {error}
        </p>
      )}
    </section>
  );
}
