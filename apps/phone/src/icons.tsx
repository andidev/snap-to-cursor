export function CameraIcon() {
  return (
    <svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="#fff" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M4 8h3l1.6-2.2h6.8L17 8h3a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V9a1 1 0 0 1 1-1z" />
      <circle cx="12" cy="13" r="3.6" />
    </svg>
  );
}

/** A paperclip, for the File button. */
export function PaperclipIcon() {
  return (
    <svg width="30" height="30" viewBox="0 0 24 24" fill="none" stroke="var(--color-ink)" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M20 11.5l-7.6 7.6a5 5 0 0 1-7.1-7.1l8.5-8.5a3.3 3.3 0 0 1 4.7 4.7l-8.5 8.5a1.6 1.6 0 0 1-2.3-2.3l7.8-7.8" />
    </svg>
  );
}

/** A sheet with a folded corner, for the preview of a file that is not a picture or video. */
export function FileIcon() {
  return (
    <svg width="40" height="40" viewBox="0 0 24 24" fill="none" stroke="var(--color-muted)" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M14 3H7.5A1.5 1.5 0 0 0 6 4.5v15A1.5 1.5 0 0 0 7.5 21h9a1.5 1.5 0 0 0 1.5-1.5V7z" />
      <path d="M14 3v4h4" />
    </svg>
  );
}

export function CloseIcon({ color }: { color: string }) {
  return (
    <svg width="26" height="26" viewBox="0 0 24 24" fill="none" stroke={color} strokeWidth="2.2" strokeLinecap="round" aria-hidden="true">
      <path d="M6 6l12 12M18 6L6 18" />
    </svg>
  );
}

export function CheckIcon() {
  return (
    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="#fff" strokeWidth="3" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M5 12.5l4.5 4.5L19 7.5" />
    </svg>
  );
}

/** A text cursor, for "Paste" in Goes to. */
export function CursorIcon() {
  return (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true">
      <path d="M9 4h1.5A1.5 1.5 0 0 1 12 5.5v13a1.5 1.5 0 0 1-1.5 1.5H9M15 4h-1.5A1.5 1.5 0 0 0 12 5.5v13a1.5 1.5 0 0 0 1.5 1.5H15" />
    </svg>
  );
}

/** A folder, for "Save to folder" in Goes to. */
export function FolderIcon() {
  return (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinejoin="round" aria-hidden="true">
      <path d="M3.5 7a1.5 1.5 0 0 1 1.5-1.5h4.2l2 2.2H19a1.5 1.5 0 0 1 1.5 1.5v8.3A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5z" />
    </svg>
  );
}

/** Upload progress drawn around a shutter button. */
export function ProgressRing({ percent }: { percent: number }) {
  const r = 44;
  const c = 2 * Math.PI * r;
  return (
    <svg className="pointer-events-none absolute -inset-[7px]" viewBox="0 0 96 96" aria-hidden="true">
      <circle cx="48" cy="48" r={r} fill="none" stroke="var(--color-line)" strokeWidth="4" />
      <circle
        cx="48"
        cy="48"
        r={r}
        fill="none"
        stroke="var(--color-cursor)"
        strokeWidth="4"
        strokeLinecap="round"
        strokeDasharray={c}
        strokeDashoffset={c * (1 - percent / 100)}
        transform="rotate(-90 48 48)"
      />
    </svg>
  );
}

const glyph = { width: 16, height: 16, viewBox: "0 0 24 24", fill: "none", stroke: "currentColor", strokeWidth: 2, strokeLinecap: "round", strokeLinejoin: "round", "aria-hidden": true } as const;

/** A phone with a plus: adding the page to the Home Screen. */
export function AddToPhoneIcon() {
  return (
    <svg {...glyph}>
      <rect x="6" y="3" width="12" height="18" rx="2.5" />
      <path d="M12 9.5v5M9.5 12h5" />
    </svg>
  );
}

/** Safari's Share glyph: a box with an arrow out of the top. */
export function ShareIcon() {
  return (
    <svg {...glyph}>
      <path d="M8 9H6.5A1.5 1.5 0 0 0 5 10.5v8A1.5 1.5 0 0 0 6.5 20h11a1.5 1.5 0 0 0 1.5-1.5v-8A1.5 1.5 0 0 0 17.5 9H16" />
      <path d="M12 3v11M8.5 6.5L12 3l3.5 3.5" />
    </svg>
  );
}

/** The plus-in-a-square that Safari shows next to Add to Home Screen. */
export function PlusSquareIcon() {
  return (
    <svg {...glyph}>
      <rect x="4" y="4" width="16" height="16" rx="3" />
      <path d="M12 8.5v7M8.5 12h7" />
    </svg>
  );
}

/** A small × for dismissing a tip. */
export function SmallCloseIcon() {
  return (
    <svg {...glyph} width={14} height={14}>
      <path d="M7 7l10 10M17 7L7 17" />
    </svg>
  );
}

/** The text cursor that ends the wordmark: the same serifed I-beam as the app icon, in the cursor blue. */
export function IBeamCaret({ height }: { height: number }) {
  return (
    <svg width={(height * 10) / 32} height={height} viewBox="0 0 10 32" fill="currentColor" className="text-cursor" aria-hidden="true">
      <rect x="3" y="1" width="4" height="30" rx="1" />
      <rect width="10" height="3.5" rx="1.75" />
      <rect y="28.5" width="10" height="3.5" rx="1.75" />
    </svg>
  );
}
