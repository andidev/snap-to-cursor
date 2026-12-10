import { computer, pasteKeys } from "./platform";

export interface Failure {
  status?: number;
  network?: boolean;
}

/** On-screen wording for every way talking to the computer can fail. */
export function describeFailure(f: Failure): string {
  if (f.network) return `Can't reach your ${computer()}. Check that it's on the same Wi-Fi and SnapToCursor is running.`;
  switch (f.status) {
    case 401:
      return `This phone isn't paired. Scan the QR code in SnapToCursor's settings on your ${computer()}.`;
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
    return `Your ${computer()}'s SnapToCursor is too old to pair this way. Update it, or scan the QR code in its Settings.`;
  }
  return `Your ${computer()} couldn't take the request (error ${f.status}). Try again.`;
}

/** Every capture is saved to the save folder and copied; "paste" ("Paste at cursor" on) also
 *  pastes it where the computer's cursor is. "folder" is the switch off. */
export type DeliveryMode = "paste" | "folder";

/** What the Mac reports about where it put a capture. */
export interface DeliveryResult {
  mode: DeliveryMode;
  result: "pasted" | "copied" | "saved" | "failed";
  app?: string | null;
  folder?: string | null;
  message?: string | null;
  /** "elevated": Windows, the app in front runs as administrator and won't take the keys. */
  reason?: "not_trusted" | "no_target" | "locked" | "elevated" | "no_keyboard" | null;
  /** Set on `failed`: "config" means a setting needs fixing, "os" that the OS refused. */
  kind?: "config" | "os" | null;
}

/** The "Goes to" setting, as the Mac sends and accepts it. */
export interface DeliverySettings {
  mode: DeliveryMode;
  /** The custom folder's name; null means Downloads. */
  folder_name: string | null;
}

/**
 * Whether a result asks the owner to do something (press the paste keys, unlock, read a note),
 * so it stays on screen until they tap OK or send again. Plain successes fade on their own.
 */
export function needsAction(r: DeliveryResult): boolean {
  // With Paste at cursor off, copied is what was asked for: a plain success.
  if (r.mode === "folder" && r.result === "copied" && !r.reason) return Boolean(r.message);
  return r.result === "copied" || Boolean(r.message);
}

/**
 * Whether sending the same capture again could paste it this time: the computer copied it only
 * because SnapToCursor wasn't allowed to press the paste keys yet (macOS Accessibility).
 */
export function canPasteAgain(r: DeliveryResult): boolean {
  return r.result === "copied" && r.reason === "not_trusted";
}

/** On-screen wording for what happened to a capture on the computer. A note on a paste (a
 * photo that went as a file, say) follows the main sentence. */
export function describeDelivery(r: DeliveryResult): string {
  const pc = computer();
  const keys = pasteKeys();
  const withNote = (text: string) => (r.message ? `${text.endsWith(".") ? text : `${text}.`} ${r.message}` : text);
  switch (r.result) {
    case "pasted":
      return withNote(`Pasted into ${r.app ?? "the front app"}`);
    case "copied":
      if (r.mode === "folder" && !r.reason) {
        return withNote(r.folder ? `Saved to ${r.folder} and copied` : `Copied on your ${pc}`);
      }
      if (r.reason === "not_trusted") {
        return withNote(
          `Copied on your ${pc}. Press ${keys} to paste it, or allow Accessibility on your ${pc}, click where it goes, and tap Paste again.`,
        );
      }
      if (r.reason === "locked") return withNote(`Copied on your ${pc}. Unlock it and press ${keys} to paste.`);
      if (r.reason === "elevated") {
        const app = r.app ?? "The app in front";
        return withNote(`Copied on your ${pc}. ${app} runs as administrator, so press ${keys} there yourself.`);
      }
      if (r.reason === "no_keyboard") {
        return withNote(`Copied on your ${pc}. Allow keyboard access in SnapToCursor's Settings to paste for you.`);
      }
      return withNote(`Copied on your ${pc}. Press ${keys} to paste.`);
    case "saved":
      // A message on a save says the custom folder failed and Downloads took it instead.
      return r.message ?? `Saved to ${r.folder ?? "your folder"}`;
    case "failed":
      return r.message ?? `Your ${pc} couldn't deliver it.`
  }
}

/** A failed call to the Mac; `message` is ready to show on screen. */
export class ApiError extends Error {
  constructor(public failure: Failure) {
    super(describeFailure(failure));
  }
}
