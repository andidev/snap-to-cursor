import { useState } from "react";
import { shortcutFromKey, shortcutSymbols } from "./shortcut";
import { useT } from "../i18n";

/**
 * The screenshot shortcut, shown as `⌘⇧1`. Click it, then press the new shortcut; Escape or
 * clicking away keeps the old one. With `retry` (the shortcut couldn't be registered), pressing the
 * same shortcut again records it, so the app tries it once more.
 */
export function ShortcutRecorder({
  shortcut,
  onRecord,
  retry = false,
}: {
  shortcut: string;
  onRecord: (accelerator: string) => void;
  retry?: boolean;
}) {
  const t = useT();
  const [recording, setRecording] = useState(false);
  const symbols = shortcutSymbols(shortcut);
  return (
    <button
      type="button"
      aria-label={t("editor-shortcut-label", { keys: symbols })}
      aria-pressed={recording}
      onClick={(e) => {
        // WebKit doesn't focus a clicked button, and the keys arrive only while it has focus.
        e.currentTarget.focus();
        setRecording(true);
      }}
      onBlur={() => setRecording(false)}
      onKeyDown={(e) => {
        if (!recording) return;
        e.preventDefault();
        if (e.key === "Escape") {
          setRecording(false);
          return;
        }
        const next = shortcutFromKey(e);
        if (!next) return;
        setRecording(false);
        if (next !== shortcut || retry) onRecord(next);
      }}
      className={`h-6 min-w-[72px] shrink-0 rounded-md px-2.5 text-[13px] whitespace-nowrap shadow-[0_0_0_0.5px_rgba(0,0,0,.2),0_1px_1px_rgba(0,0,0,.06)] focus-visible:outline-2 focus-visible:outline-cursor ${
        recording ? "bg-haze text-muted" : "bg-white font-medium tracking-[0.08em]"
      }`}
    >
      {recording ? t("editor-type-shortcut") : symbols}
    </button>
  );
}
