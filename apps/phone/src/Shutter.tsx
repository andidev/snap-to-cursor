import { useT } from "./i18n";
import { useRef, type KeyboardEvent } from "react";
import { CameraIcon, CloseIcon, PaperclipIcon, ProgressRing } from "./icons";

export type ShutterKind = "photo" | "video" | "file";

/**
 * One of the three round thumb buttons. Ready, Photo and Video open the camera (a file input with `capture`) and File opens the file picker;
 * while its capture is sending it becomes Cancel, with the progress drawn around it.
 */
export function Shutter({
  kind,
  caption,
  asked = false,
  sending = null,
  dimmed = false,
  disabled = false,
  onPick,
  onCancel,
}: {
  kind: ShutterKind;
  /** The small word under the button. */
  caption: string;
  /** An agent's open request is for this kind: the button answers it. */
  asked?: boolean;
  /** Upload percent while this button's capture is sending, else null. */
  sending?: number | null;
  /** Another capture is sending: this button waits. */
  dimmed?: boolean;
  disabled?: boolean;
  onPick: (file: File) => void;
  onCancel: () => void;
}) {
  const t = useT();
  const input = useRef<HTMLInputElement>(null);
  const name = { photo: t("phone-take-photo"), video: t("phone-record-video"), file: t("phone-choose-file") }[kind];
  const face = {
    photo: "bg-ink",
    video: "bg-paper shadow-[inset_0_0_0_3px_var(--color-ink)]",
    file: "bg-haze",
  }[kind];
  const ring = asked ? " outline outline-[3px] outline-offset-4 outline-cursor" : "";
  const base = `relative grid h-[72px] w-[72px] place-items-center rounded-full transition-transform active:scale-95 ${face}${ring}`;
  const captionClass = `text-[13px] ${asked ? "font-semibold text-cursor" : "text-muted"}`;

  if (sending !== null) {
    return (
      <div className="flex flex-col items-center gap-3">
        <button type="button" aria-label={t("phone-cancel")} onClick={onCancel} className={base}>
          <ProgressRing percent={sending} />
          <CloseIcon color={kind === "photo" ? "#fff" : "var(--color-ink)"} />
        </button>
        <span className="text-[13px] text-muted" aria-hidden="true">
          {t("phone-cancel")}
        </span>
      </div>
    );
  }

  const off = disabled || dimmed;
  const open = (e: KeyboardEvent) => {
    if (off || (e.key !== "Enter" && e.key !== " ")) return;
    e.preventDefault();
    input.current?.click();
  };
  return (
    <div className={`flex flex-col items-center gap-3 ${off ? "opacity-30" : ""}`}>
      <label
        role="button"
        tabIndex={off ? -1 : 0}
        aria-label={name}
        aria-disabled={off || undefined}
        onKeyDown={open}
        className={`${base} ${off ? "pointer-events-none" : "cursor-pointer"} focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-cursor`}
      >
        {kind === "photo" && <CameraIcon />}
        {kind === "video" && <span className="h-[30px] w-[30px] rounded-full bg-record" />}
        {kind === "file" && <PaperclipIcon />}
        <input
          ref={input}
          type="file"
          accept={kind === "photo" ? "image/*" : kind === "video" ? "video/*" : undefined}
          capture={kind === "file" ? undefined : "environment"}
          className="sr-only"
          tabIndex={-1}
          aria-hidden="true"
          disabled={off}
          onChange={(e) => {
            const file = e.target.files?.[0];
            e.target.value = "";
            if (file) onPick(file);
          }}
        />
      </label>
      <span className={captionClass} aria-hidden="true">
        {caption}
      </span>
    </div>
  );
}
