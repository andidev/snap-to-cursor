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

/** Wording for a failed upload from the "Send to your Mac" section. */
export function describeFreeFailure(f: Failure): string {
  return f.status === 415 ? "That's not a photo or video." : describeFailure(f);
}

/** Wording for a failed "Ask your Mac to pair". */
export function describePairFailure(f: Failure): string {
  if (f.network) return describeFailure(f);
  // A Mac app from before this flow has no /pair route.
  if (f.status === 404 || f.status === 405) {
    return "Your Mac's SnapToCursor is too old to pair this way. Update it, or scan the QR code in its Settings.";
  }
  return `Your Mac couldn't take the request (error ${f.status}). Try again.`;
}

/** "folder" saves to the Mac's custom folder, or Downloads when none is chosen. */
export type DeliveryMode = "paste" | "folder";

/** What the Mac reports about where it put a capture. */
export interface DeliveryResult {
  mode: DeliveryMode;
  result: "pasted" | "copied" | "saved" | "failed";
  app?: string | null;
  folder?: string | null;
  message?: string | null;
  reason?: "not_trusted" | "no_target" | "locked" | null;
  /** Set on `failed`: "config" means a setting needs fixing, "os" that macOS refused. */
  kind?: "config" | "os" | null;
}

/** The "Goes to" setting, as the Mac sends and accepts it. */
export interface DeliverySettings {
  mode: DeliveryMode;
  /** The custom folder's name; null means Downloads. */
  folder_name: string | null;
}

/** On-screen wording for what happened to a capture on the Mac. */
export function describeDelivery(r: DeliveryResult): string {
  switch (r.result) {
    case "pasted":
      return `Pasted into ${r.app ?? "the front app"}`;
    case "copied":
      if (r.reason === "not_trusted") {
        return "Copied on your Mac. Press ⌘V to paste. To paste automatically, allow Accessibility in SnapToCursor's Settings.";
      }
      if (r.reason === "locked") return "Copied on your Mac. Unlock it and press ⌘V to paste.";
      return "Copied on your Mac. Press ⌘V to paste.";
    case "saved":
      // A message on a save says the custom folder failed and Downloads took it instead.
      return r.message ?? `Saved to ${r.folder ?? "your folder"}`;
    case "failed":
      return r.message ?? "Your Mac couldn't deliver it."
  }
}

/** A failed call to the Mac; `message` is ready to show on screen. */
export class ApiError extends Error {
  constructor(public failure: Failure) {
    super(describeFailure(failure));
  }
}
