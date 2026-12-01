import { useState } from "react";
import { decline, uploadCapture, type PendingRequest } from "./api";
import { ApiError, describeFailure } from "./errors";
import { useCaptureUpload } from "./useCaptureUpload";

function messageOf(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

export function RequestCard({
  request,
  gone = false,
  onTouched,
  onFinished,
  onDismiss,
}: {
  request: PendingRequest;
  /** The Mac no longer lists this request as pending. */
  gone?: boolean;
  /** The user started working on this card (picked a file or tried to decline). */
  onTouched?: () => void;
  onFinished?: () => void;
  onDismiss?: () => void;
}) {
  const [declined, setDeclined] = useState(false);
  const [reason, setReason] = useState("");
  const isVideo = request.kind === "video";
  const { phase, error, setError, previewUrl, pick, retry, cancel } = useCaptureUpload(
    (file, onProgress, signal) => uploadCapture(request.id, file, onProgress, signal),
    { onTouched, onSent: () => onFinished?.() },
  );

  const doDecline = () => {
    setError(null);
    onTouched?.();
    decline(request.id, reason.trim() || undefined)
      .then(() => {
        cancel(); // drops the preview and the retry buttons of a failed upload
        setDeclined(true);
        onFinished?.();
      })
      .catch((err: unknown) => setError(err instanceof ApiError ? err.message : messageOf(err)));
  };

  const busy = phase.kind === "uploading";
  const showGone = gone && phase.kind !== "sent" && !declined && !busy;
  if (showGone) {
    return (
      <section className="rounded-2xl border border-gray-200 bg-white p-4 shadow-sm">
        <p className="text-lg font-medium">{request.prompt}</p>
        <p role="alert" className="mt-3 text-red-600">
          {describeFailure({ status: 404 })}
        </p>
        <button
          type="button"
          onClick={onDismiss}
          className="mt-3 rounded-lg bg-gray-100 px-4 py-2 text-base font-medium"
        >
          Dismiss
        </button>
      </section>
    );
  }
  return (
    <section className="rounded-2xl border border-gray-200 bg-white p-4 shadow-sm">
      <p className="text-lg font-medium">{request.prompt}</p>
      <p className="mt-1 text-sm text-gray-500">
        {isVideo
          ? `Video${request.max_seconds ? `, about ${request.max_seconds} s` : ""}`
          : "Photo"}
      </p>

      {phase.kind === "sent" && <p className="mt-4 text-lg font-semibold text-green-700">Sent to the agent</p>}
      {declined && <p className="mt-4 text-lg font-semibold text-gray-700">Declined</p>}

      {previewUrl && (
        <div className="mt-4">
          {isVideo ? (
            <video src={previewUrl} controls playsInline className="w-full rounded-lg" />
          ) : (
            <img src={previewUrl} alt="Preview of your photo" className="w-full rounded-lg" />
          )}
        </div>
      )}

      {phase.kind === "idle" && !declined && (
        <label className="mt-4 block w-full cursor-pointer rounded-2xl bg-blue-600 px-6 py-5 text-center text-xl font-semibold text-white active:bg-blue-700">
          {isVideo ? "Record video" : "Take photo"}
          <input
            type="file"
            accept={isVideo ? "video/*" : "image/*"}
            capture="environment"
            className="sr-only"
            onChange={(e) => {
              const file = e.target.files?.[0];
              e.target.value = "";
              if (file) pick(file);
            }}
          />
        </label>
      )}

      {phase.kind === "uploading" && (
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
            className="flex-1 rounded-2xl bg-blue-600 px-4 py-4 text-lg font-semibold text-white"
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

      {error && (
        <p role="alert" className="mt-3 text-red-600">
          {error}
        </p>
      )}

      {phase.kind !== "sent" && !declined && (
        <div className="mt-4 flex items-end gap-2 border-t border-gray-100 pt-4">
          <label className="flex-1 text-sm text-gray-600">
            Reason (optional)
            <input
              type="text"
              value={reason}
              disabled={busy}
              onChange={(e) => setReason(e.target.value)}
              className="mt-1 block w-full rounded-lg border border-gray-300 px-3 py-2 text-base text-black"
            />
          </label>
          <button
            type="button"
            disabled={busy}
            onClick={doDecline}
            className="rounded-lg bg-gray-100 px-4 py-2 text-base font-medium disabled:opacity-50"
          >
            Decline
          </button>
        </div>
      )}
    </section>
  );
}
