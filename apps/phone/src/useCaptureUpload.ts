import { useCallback, useEffect, useRef, useState } from "react";
import { ApiError, describeFailure, type Failure } from "./errors";

export const MAX_UPLOAD_BYTES = 1_073_741_824;

export type UploadPhase<T> =
  | { kind: "idle" }
  /** `waiting`: the computer is out of reach; sending goes on by itself when it answers. */
  | { kind: "uploading"; file: File; url: string; percent: number; waiting: boolean }
  /** `expired`: out of reach for 10 minutes, or the computer dropped it; offer Send again. */
  | { kind: "failed"; file: File; url: string; expired: boolean }
  | { kind: "sent"; file: File; url: string; result: T };

function messageOf(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

/**
 * The pick → upload → cancel / try again / retake flow, for one capture at a time.
 * Each hook instance has its own state, so several can be in flight together.
 */
export function useCaptureUpload<T>(
  upload: (
    file: File,
    onProgress: (pct: number) => void,
    signal: AbortSignal,
    onWaiting: (waiting: boolean) => void,
  ) => Promise<T>,
  opts: {
    onTouched?: () => void;
    onSent?: (result: T) => void;
    /** Wording for a failed call; defaults to the request-card copy. */
    describe?: (f: Failure) => string;
  } = {},
) {
  const [phase, setPhase] = useState<UploadPhase<T>>({ kind: "idle" });
  const [error, setError] = useState<string | null>(null);
  /** The upload in flight; anything an older (cancelled) upload reports is ignored. */
  const inFlight = useRef<AbortController | null>(null);

  const previewUrl = phase.kind === "idle" ? null : phase.url;
  useEffect(() => {
    return () => {
      if (previewUrl) URL.revokeObjectURL(previewUrl);
    };
  }, [previewUrl]);
  useEffect(() => () => inFlight.current?.abort(), []);

  const send = (file: File, url: string) => {
    const controller = new AbortController();
    inFlight.current = controller;
    const current = () => inFlight.current === controller;
    setError(null);
    setPhase({ kind: "uploading", file, url, percent: 0, waiting: false });
    const update = (change: { percent?: number; waiting?: boolean }) => {
      if (current()) setPhase((p) => (p.kind === "uploading" ? { ...p, ...change } : p));
    };
    upload(file, (percent) => update({ percent }), controller.signal, (waiting) => update({ waiting }))
      .then((result) => {
        if (!current()) return;
        inFlight.current = null;
        setPhase({ kind: "sent", file, url, result });
        opts.onSent?.(result);
      })
      .catch((err: unknown) => {
        if (!current()) return;
        inFlight.current = null;
        setError(err instanceof ApiError && opts.describe ? opts.describe(err.failure) : messageOf(err));
        setPhase({ kind: "failed", file, url, expired: err instanceof ApiError && err.failure.expired === true });
      });
  };

  // The camera's own Use Photo / Use Video is the one tap: sending starts as soon as it returns.
  const pick = (file: File) => {
    if (file.size > MAX_UPLOAD_BYTES) {
      setError(describeFailure({ status: 413 }));
      return;
    }
    opts.onTouched?.();
    send(file, URL.createObjectURL(file));
  };

  /** Try again, or Send again: the whole upload again, from the same file. */
  const retry = () => {
    if (phase.kind === "failed") send(phase.file, phase.url);
  };

  /** Sends a capture the computer already took again (to paste it once allowed to). */
  const resend = () => {
    if (phase.kind === "sent") send(phase.file, phase.url);
  };

  // Aborting stops the pieces in flight and asks the computer to drop what it has.
  const cancel = () => {
    inFlight.current?.abort();
    inFlight.current = null;
    setError(null);
    setPhase({ kind: "idle" });
  };

  const reset = useCallback(() => {
    inFlight.current = null;
    setError(null);
    setPhase({ kind: "idle" });
  }, []);

  return { phase, error, setError, previewUrl, pick, retry, resend, cancel, reset };
}
