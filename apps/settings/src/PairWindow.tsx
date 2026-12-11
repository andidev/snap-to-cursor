import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  AgentWaiting,
  Dot,
  MacButton,
  PairingQr,
  PairRequestBox,
  scanHint,
  type AgentRequest,
  type Computer,
  type PairRequest,
  type PhoneServer,
} from "./ui";
import { useT } from "./i18n";

/** The part of `get_status` this window reads. */
interface PairStatus {
  pairing_urls: string[];
  phone_connected: boolean;
  phone_server: PhoneServer;
  phone_seen: boolean;
  pair_request: PairRequest | null;
  agent_request: AgentRequest | null;
  /** Absent from an app before Windows support: a Mac. */
  platform?: "mac" | "windows" | "linux";
  delivery: { mode: "paste" | "folder" };
  permissions: { accessibility: boolean };
}

const POLL_MS = 2000;
const QR_SIZE = 200;
/** Smaller while an agent's request is shown above it, so the window still fits. */
const QR_SIZE_WITH_BANNER = 160;

/**
 * "Connect a phone…" from the menu bar: the pairing QR code, and whatever needs the owner while
 * pairing: a phone asking to pair (it takes the QR code's place until answered), or an agent
 * waiting with no phone connected. Settings keeps the rest (the link as text, the name, unpairing).
 */
export default function PairWindow() {
  const t = useT();
  const [status, setStatus] = useState<PairStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  const refresh = useCallback(async () => {
    try {
      setStatus(await invoke<PairStatus>("get_status"));
      setError(null);
    } catch (e) {
      setError(t("settings-error-read-status", { error: String(e) }));
    }
  }, [t]);

  // Rust starts the server before showing this window, so "off" is a race at most: start it once.
  const startedRef = useRef(false);
  const startPhoneServer = useCallback(async () => {
    try {
      await invoke("start_phone_server");
    } catch {
      // a failed start shows as the phone server's "failed" state after the refresh
    }
    await refresh();
  }, [refresh]);
  const serverOff = status?.phone_server.state === "off";
  useEffect(() => {
    if (serverOff && !startedRef.current) {
      startedRef.current = true;
      startPhoneServer();
    }
  }, [serverOff, startPhoneServer]);

  useEffect(() => {
    let live = true;
    const tick = () => live && refresh();
    tick();
    // The window is only hidden on close: skip polls while hidden, refresh as soon as it shows.
    const id = setInterval(() => {
      if (!document.hidden) tick();
    }, POLL_MS);
    const onVisibility = () => {
      if (!document.hidden) tick();
      else setCopied(false);
    };
    document.addEventListener("visibilitychange", onVisibility);
    // Back from System Settings: show a newly allowed permission at once.
    window.addEventListener("focus", tick);
    return () => {
      live = false;
      clearInterval(id);
      document.removeEventListener("visibilitychange", onVisibility);
      window.removeEventListener("focus", tick);
    };
  }, [refresh]);

  if (!status) {
    return <main className="min-h-screen p-6 text-[13px]">{error ?? t("settings-loading")}</main>;
  }

  const answer = async (allow: boolean) => {
    try {
      await invoke("answer_pair_request", { code: status.pair_request!.code, allow });
      setError(null);
    } catch (e) {
      setError(String(e));
    }
    await refresh();
  };

  const url = status.pairing_urls[0];
  const pc: Computer = status.platform === "mac" || !status.platform ? "mac" : "pc";
  const agent = status.agent_request && !status.phone_connected ? status.agent_request : null;
  const hint = scanHint(status.phone_seen, t);
  // macOS only, and only when captures are pasted: without Accessibility a capture is just copied.
  const askPaste = pc === "mac" && status.delivery.mode === "paste";
  const allowPaste = async () => {
    try {
      await invoke("open_permission_settings", { which: "accessibility" });
    } catch (e) {
      setError(String(e));
    }
  };
  return (
    <main className="flex min-h-screen flex-col items-center px-6 pt-6 pb-6 text-center text-[13px]">
      {agent && (
        <div className="mb-4 w-full">
          <AgentWaiting request={agent} />
        </div>
      )}
      {status.pair_request ? (
        <div className="w-full">
          <PairRequestBox request={status.pair_request} computer={pc} onAnswer={answer} />
        </div>
      ) : status.phone_server.state === "failed" ? (
        <>
          <p className="mt-6 text-danger">{status.phone_server.message}</p>
          <div className="mt-3">
            <MacButton onClick={startPhoneServer}>{t("settings-try-again")}</MacButton>
          </div>
        </>
      ) : url ? (
        <>
          <div className="rounded-[10px] bg-card p-3 shadow-[0_0_0_0.5px_var(--color-edge)]">
            <PairingQr url={url} size={agent ? QR_SIZE_WITH_BANNER : QR_SIZE} />
          </div>
          <p className="mt-4 leading-[1.45]">
            <b className="font-semibold">{hint.title}</b>
            <br />
            <span className="text-muted">{hint.detail}</span>
          </p>
          <div className="mt-3 flex items-center gap-2">
            {copied && <span className="text-xs text-ok">{t("settings-copied")}</span>}
            <MacButton
              onClick={async () => {
                await navigator.clipboard.writeText(url);
                setCopied(true);
                setTimeout(() => setCopied(false), 1500);
              }}
            >
              {t("settings-copy-link")}
            </MacButton>
          </div>
          {askPaste && <PastePermission allowed={status.permissions.accessibility} onAllow={allowPaste} />}
        </>
      ) : (
        <p className="mt-10">{t("settings-no-network", { computer: pc })}</p>
      )}
      {error && <p className="mt-3 text-xs text-danger">{error}</p>}
      <p className="mt-auto flex items-center gap-1.5 pt-4 text-muted" role="status">
        <Dot color={status.phone_connected ? "bg-ok" : "bg-dot-off"} />
        {status.phone_connected ? t("settings-phone-connected") : t("settings-no-phone-connected")}
      </p>
    </main>
  );
}

/**
 * The one permission a first send needs on a Mac. Asked for here, before the first photo,
 * so that photo is pasted rather than only copied.
 */
function PastePermission({ allowed, onAllow }: { allowed: boolean; onAllow: () => void }) {
  const t = useT();
  if (allowed) {
    return (
      <p className="mt-4 flex items-center gap-1.5 text-muted">
        <Dot color="bg-ok" />
        {t("settings-pasting-allowed")}
      </p>
    );
  }
  return (
    <div className="mt-4 flex w-full items-center gap-3 rounded-[10px] bg-card px-3 py-2.5 text-left shadow-[0_0_0_0.5px_var(--color-edge)]">
      <div className="min-w-0 flex-1 leading-[1.35]">
        <b className="font-semibold">{t("settings-allow-pasting")}</b>
        <div className="text-xs text-muted">
          {t("settings-allow-pasting-detail")}
        </div>
      </div>
      <MacButton primary onClick={onAllow}>
        {t("settings-allow-ellipsis")}
      </MacButton>
    </div>
  );
}
