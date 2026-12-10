import { useEffect, useState, type ReactNode } from "react";
import QRCode from "qrcode";

/** A macOS-style button: small, white, hairline edge. */
export function MacButton({
  children,
  onClick,
  primary = false,
}: {
  children: ReactNode;
  onClick: () => void;
  primary?: boolean;
}) {
  const look = primary
    ? "bg-cursor text-white"
    : "bg-card shadow-[0_0_0_0.5px_var(--color-edge-strong),0_1px_1px_rgba(0,0,0,.06)] active:bg-haze";
  return (
    <button type="button" onClick={onClick} className={`h-6 shrink-0 rounded-md px-2.5 text-[13px] whitespace-nowrap ${look}`}>
      {children}
    </button>
  );
}

export function Dot({ color }: { color: string }) {
  return <span className={`inline-block h-2 w-2 shrink-0 rounded-full ${color}`} aria-hidden="true" />;
}

/** The pairing URL as a QR code, drawn at twice `size` for Retina screens. */
export function PairingQr({ url, size = 132 }: { url: string; size?: number }) {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    QRCode.toDataURL(url, { width: size * 2, margin: 1 }).then((s) => live && setSrc(s));
    return () => {
      live = false;
    };
  }, [url, size]);
  return src ? <img src={src} alt="Pairing QR code" width={size} height={size} className="shrink-0" /> : null;
}

export function Group({
  title,
  children,
  tone = "plain",
}: {
  title?: string;
  children: ReactNode;
  tone?: "plain" | "warn" | "error";
}) {
  const look = {
    plain: "bg-card shadow-[0_0_0_0.5px_var(--color-edge)] divide-line",
    warn: "bg-warn-bg shadow-[0_0_0_0.5px_rgba(194,124,0,.35)] divide-[rgba(194,124,0,.2)]",
    error: "bg-error-bg shadow-[0_0_0_0.5px_rgba(217,45,32,.3)] divide-[rgba(217,45,32,.15)] text-error-fg",
  }[tone];
  return (
    <section className="mt-5 first:mt-0">
      {title && <h2 className="mb-[7px] ml-1 text-[13px] font-semibold text-muted">{title}</h2>}
      <div className={`divide-y-[0.5px] rounded-[10px] ${look}`}>{children}</div>
    </section>
  );
}

export function Row({ children }: { children: ReactNode }) {
  return <div className="flex min-h-11 items-center justify-between gap-3 px-3.5 py-2">{children}</div>;
}

/** A phone asking to be paired, as `get_status` reports it. */
export interface PairRequest {
  code: string;
  device: string;
}

/** The request an agent has waited on longest, as `get_status` reports it. */
export interface AgentRequest {
  kind: "photo" | "video" | "file";
  prompt: string;
}

/** What to tell the owner under the QR code: a phone that connected before has a Home Screen icon. */
export function scanHint(phoneSeen: boolean): { title: string; detail: string } {
  return {
    title: "Scan with your phone's camera",
    detail: phoneSeen
      ? "Or open SnapToCursor from your phone's Home Screen."
      : "Then add the page to your Home Screen to open it in one tap.",
  };
}

/** "Pair a phone?": the code both screens show, and Allow or Deny. */
export function PairRequestBox({
  request,
  computer = "Mac",
  onAnswer,
}: {
  request: PairRequest;
  /** "Mac" or "PC". */
  computer?: string;
  onAnswer: (allow: boolean) => void;
}) {
  return (
    <div role="alertdialog" aria-label="Pair a phone?">
      <Group tone="warn">
        <div className="space-y-2.5 px-3.5 py-3 text-left">
          <p className="leading-[1.45]">
            <b className="font-semibold">Pair a phone?</b> {request.device} is asking to send captures to this {computer}. Allow
            it only if your phone shows this code:
          </p>
          <p aria-label="Pairing code" className="font-mono text-[22px] font-semibold tracking-[0.3em]">
            {request.code}
          </p>
          <div className="flex gap-2">
            <MacButton primary onClick={() => onAnswer(true)}>
              Allow
            </MacButton>
            <MacButton onClick={() => onAnswer(false)}>Deny</MacButton>
          </div>
        </div>
      </Group>
    </div>
  );
}

const KIND_NOUN: Record<AgentRequest["kind"], string> = { photo: "a photo", video: "a video", file: "a file" };

/** An agent is waiting and no phone is connected: say what it wants, above the way to connect one. */
export function AgentWaiting({ request }: { request: AgentRequest }) {
  return (
    <div role="status" aria-label="An agent is waiting">
      <Group tone="warn">
        <div className="px-3.5 py-2.5 text-left leading-[1.45]">
          <b className="font-semibold">An agent wants {KIND_NOUN[request.kind]}</b>
          <p className="line-clamp-2 text-muted">“{request.prompt}”</p>
        </div>
      </Group>
    </div>
  );
}

/** A clipboard, for "Clipboard" in the screenshot editor's Goes to. */
export function ClipboardIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinejoin="round" aria-hidden="true">
      <path d="M9 4.5H7A1.5 1.5 0 0 0 5.5 6v13.5A1.5 1.5 0 0 0 7 21h10a1.5 1.5 0 0 0 1.5-1.5V6A1.5 1.5 0 0 0 17 4.5h-2" />
      <rect x="9" y="3" width="6" height="3.5" rx="1" />
    </svg>
  );
}

/** A folder (the phone's Goes to shape), for the save folder in the screenshot editor. */
export function FolderIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinejoin="round" aria-hidden="true">
      <path d="M3.5 7a1.5 1.5 0 0 1 1.5-1.5h4.2l2 2.2H19a1.5 1.5 0 0 1 1.5 1.5v8.3A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5z" />
    </svg>
  );
}

/** How long ago the last update check ran, from unix seconds. */
export function checkedAgo(checkedAt: number | null, nowSeconds: number): string {
  if (checkedAt == null) return "Not checked yet";
  const ago = Math.max(0, nowSeconds - checkedAt);
  const say = (n: number, unit: string) => `Checked ${n} ${unit}${n === 1 ? "" : "s"} ago`;
  if (ago < 60) return "Checked just now";
  if (ago < 3600) return say(Math.floor(ago / 60), "minute");
  if (ago < 86400) return say(Math.floor(ago / 3600), "hour");
  return say(Math.floor(ago / 86400), "day");
}
