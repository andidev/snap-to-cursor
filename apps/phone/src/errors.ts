export interface Failure {
  status?: number;
  network?: boolean;
}

/** On-screen wording for every way talking to the Mac can fail. */
export function describeFailure(f: Failure): string {
  if (f.network) return "Can't reach your Mac. Check that it's on the same Wi-Fi and SnapToCursor is running.";
  switch (f.status) {
    case 401:
      return "This phone isn't paired. Scan the QR code in SnapToCursor's settings on your Mac.";
    case 404:
      return "This request is gone — the agent may have stopped waiting.";
    case 409:
      return "This request was already answered.";
    case 413:
      return "That file is too big (limit 1 GB).";
    case 415:
      return "That's the wrong kind of file for this request.";
    default:
      return `Upload failed (error ${f.status}). Try again.`;
  }
}

/** A failed call to the Mac; `message` is ready to show on screen. */
export class ApiError extends Error {
  constructor(public failure: Failure) {
    super(describeFailure(failure));
  }
}
