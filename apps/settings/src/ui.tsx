import { useEffect, useState, type ReactNode } from "react";
import QRCode from "qrcode";
import { rich, type TFn } from "@snaptocursor/i18n";
import { english, useT } from "./i18n";

const englishT: TFn = (id, args) => english.t(id, args);

/** Which the messages call the computer: `mac` ("Mac") or `pc` ("PC"), the `$computer` argument. */
export type Computer = "mac" | "pc";

/** A macOS-style button: small, white, hairline edge. */
export function MacButton({
  children,
  onClick,
  primary = false,
  "aria-label": ariaLabel,
}: {
  children: ReactNode;
  onClick: () => void;
  primary?: boolean;
  "aria-label"?: string;
}) {
  const look = primary
    ? "bg-cursor text-white"
    : "bg-card shadow-[0_0_0_0.5px_var(--color-edge-strong),0_1px_1px_rgba(0,0,0,.06)] active:bg-haze";
  return (
    <button type="button" aria-label={ariaLabel} onClick={onClick} className={`h-6 shrink-0 rounded-md px-2.5 text-[13px] whitespace-nowrap ${look}`}>
      {children}
    </button>
  );
}

export function Dot({ color }: { color: string }) {
  return <span className={`inline-block h-2 w-2 shrink-0 rounded-full ${color}`} aria-hidden="true" />;
}

/** The pairing URL as a QR code, drawn at twice `size` for Retina screens. */
export function PairingQr({ url, size = 132 }: { url: string; size?: number }) {
  const t = useT();
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    QRCode.toDataURL(url, { width: size * 2, margin: 1 }).then((s) => live && setSrc(s));
    return () => {
      live = false;
    };
  }, [url, size]);
  return src ? <img src={src} alt={t("settings-pairing-qr")} width={size} height={size} className="shrink-0" /> : null;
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
export function scanHint(phoneSeen: boolean, t: TFn = englishT): { title: string; detail: string } {
  return {
    title: t("settings-scan-title"),
    detail: phoneSeen ? t("settings-scan-open-from-home") : t("settings-scan-add-to-home"),
  };
}

/** "Pair a phone?": the code both screens show, and Allow or Deny. */
export function PairRequestBox({
  request,
  computer = "mac",
  onAnswer,
}: {
  request: PairRequest;
  /** Which the messages call this computer: Mac or PC. */
  computer?: Computer;
  onAnswer: (allow: boolean) => void;
}) {
  const t = useT();
  return (
    <div role="alertdialog" aria-label={t("settings-pair-request-label")}>
      <Group tone="warn">
        <div className="space-y-2.5 px-3.5 py-3 text-left">
          <p className="leading-[1.45]">
            {rich(t("settings-pair-request", { device: request.device, computer }), {
              b: (c) => <b className="font-semibold">{c}</b>,
            })}
          </p>
          <p aria-label={t("settings-pairing-code")} className="font-mono text-[22px] font-semibold tracking-[0.3em]">
            {request.code}
          </p>
          <div className="flex gap-2">
            <MacButton primary onClick={() => onAnswer(true)}>
              {t("settings-allow")}
            </MacButton>
            <MacButton onClick={() => onAnswer(false)}>{t("settings-deny")}</MacButton>
          </div>
        </div>
      </Group>
    </div>
  );
}

/** An agent is waiting and no phone is connected: say what it wants, above the way to connect one. */
export function AgentWaiting({ request }: { request: AgentRequest }) {
  const t = useT();
  return (
    <div role="status" aria-label={t("settings-agent-waiting-label")}>
      <Group tone="warn">
        <div className="px-3.5 py-2.5 text-left leading-[1.45]">
          <b className="font-semibold">{t("settings-agent-wants", { kind: request.kind })}</b>
          <p className="line-clamp-2 text-muted">“{request.prompt}”</p>
        </div>
      </Group>
    </div>
  );
}

/** How long ago the last update check ran, from unix seconds. */
export function checkedAgo(checkedAt: number | null, nowSeconds: number, t: TFn = englishT): string {
  if (checkedAt == null) return t("settings-not-checked");
  const ago = Math.max(0, nowSeconds - checkedAt);
  if (ago < 60) return t("settings-checked-just-now");
  if (ago < 3600) return t("settings-checked-minutes-ago", { count: Math.floor(ago / 60) });
  if (ago < 86400) return t("settings-checked-hours-ago", { count: Math.floor(ago / 3600) });
  return t("settings-checked-days-ago", { count: Math.floor(ago / 86400) });
}

/** A short local date, day and month ("12 Dec"), in the app's language. */
export function shortDate(ms: number, locale: string): string {
  const opts: Intl.DateTimeFormatOptions = { day: "numeric", month: "short" };
  try {
    // Plain "en" would give "Dec 12"; the design says day first ("12 Dec").
    return new Intl.DateTimeFormat(locale === "en" ? "en-GB" : locale, opts).format(ms);
  } catch {
    return new Intl.DateTimeFormat("en", opts).format(ms);
  }
}

/** When a phone was last seen, from unix milliseconds: "now" under a minute, then "5 minutes ago". */
export function seenAgo(ms: number, nowMs: number, locale: string): string {
  const ago = Math.max(0, Math.floor((nowMs - ms) / 1000));
  const [value, unit]: [number, Intl.RelativeTimeFormatUnit] =
    ago < 60 ? [0, "second"]
    : ago < 3600 ? [-Math.floor(ago / 60), "minute"]
    : ago < 86400 ? [-Math.floor(ago / 3600), "hour"]
    : [-Math.floor(ago / 86400), "day"];
  let fmt: Intl.RelativeTimeFormat;
  try {
    fmt = new Intl.RelativeTimeFormat(locale, { numeric: "auto" });
  } catch {
    fmt = new Intl.RelativeTimeFormat("en", { numeric: "auto" });
  }
  return fmt.format(value, unit);
}

/** Whether the phone server is listening; it starts on demand, so a failure carries the reason. */
export type PhoneServer = { state: "off" } | { state: "on" } | { state: "failed"; message: string };
