import type { TFn } from "@snaptocursor/i18n";
import { tNow } from "./i18n";
import { computerKind, pasteKeys } from "./platform";

export interface Failure {
  status?: number;
  network?: boolean;
  /** An upload the computer couldn't be reached for 10 minutes, or that it dropped. */
  expired?: boolean;
}

/** On-screen wording for every way talking to the computer can fail. */
export function describeFailure(f: Failure, t: TFn = tNow): string {
  const computer = computerKind();
  if (f.expired) return t("phone-sending-expired");
  if (f.network) return t("phone-error-unreachable", { computer });
  switch (f.status) {
    case 401:
      return t("phone-error-unpaired", { computer });
    case 404:
      return t("phone-error-request-gone");
    case 409:
      return t("phone-error-already-answered");
    case 413:
      return t("phone-error-too-big");
    case 415:
      return t("phone-error-wrong-kind");
    default:
      return t("phone-error-upload-failed", { status: String(f.status) });
  }
}

/** Wording for a failed upload from the "Send to your Mac" section. */
export function describeFreeFailure(f: Failure, t: TFn = tNow): string {
  return f.status === 415 ? t("phone-error-not-photo-or-video") : describeFailure(f, t);
}

/** Wording for a failed "Ask your Mac to pair". */
export function describePairFailure(f: Failure, t: TFn = tNow): string {
  if (f.network) return describeFailure(f, t);
  const computer = computerKind();
  // A Mac app from before this flow has no /pair route.
  if (f.status === 404 || f.status === 405) return t("phone-error-pair-too-old", { computer });
  // One request at a time: another phone's is open, or the owner just denied this one.
  if (f.status === 429) return t("phone-error-pair-busy");
  return t("phone-error-pair-failed", { computer, status: String(f.status) });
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
export function describeDelivery(r: DeliveryResult, t: TFn = tNow): string {
  const computer = computerKind();
  const keys = pasteKeys();
  const withNote = (text: string) => (r.message ? `${text.endsWith(".") ? text : `${text}.`} ${r.message}` : text);
  switch (r.result) {
    case "pasted":
      return withNote(r.app ? t("phone-delivery-pasted-into", { app: r.app }) : t("phone-delivery-pasted"));
    case "copied":
      if (r.mode === "folder" && !r.reason) {
        return withNote(
          r.folder
            ? t("phone-delivery-saved-and-copied", { folder: r.folder })
            : t("phone-delivery-copied", { computer }),
        );
      }
      if (r.reason === "not_trusted") return withNote(t("phone-delivery-copied-not-trusted", { computer, keys }));
      if (r.reason === "locked") return withNote(t("phone-delivery-copied-locked", { computer, keys }));
      if (r.reason === "elevated") {
        return withNote(
          r.app
            ? t("phone-delivery-copied-elevated-app", { computer, keys, app: r.app })
            : t("phone-delivery-copied-elevated", { computer, keys }),
        );
      }
      if (r.reason === "no_keyboard") return withNote(t("phone-delivery-copied-no-keyboard", { computer }));
      return withNote(t("phone-delivery-copied-press-keys", { computer, keys }));
    case "saved":
      // A message on a save says the custom folder failed and Downloads took it instead.
      return (
        r.message ??
        (r.folder ? t("phone-delivery-saved-to", { folder: r.folder }) : t("phone-delivery-saved-to-your-folder"))
      );
    case "failed":
      return r.message ?? t("phone-delivery-failed", { computer });
  }
}

/** A failed call to the Mac; `message` is ready to show on screen. */
export class ApiError extends Error {
  constructor(public failure: Failure) {
    super(describeFailure(failure));
  }
}
