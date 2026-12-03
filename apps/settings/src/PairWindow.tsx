import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  AgentWaiting,
  Dot,
  MacButton,
  PairingQr,
  PairRequestBox,
  scanHint,
  type AgentRequest,
  type PairRequest,
} from "./ui";

/** The part of `get_status` this window reads. */
interface PairStatus {
  pairing_urls: string[];
  phone_connected: boolean;
  phone_seen: boolean;
  pair_request: PairRequest | null;
  agent_request: AgentRequest | null;
  /** Absent from an app before Windows support: a Mac. */
  platform?: "mac" | "windows" | "linux";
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
  const [status, setStatus] = useState<PairStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  const refresh = useCallback(async () => {
    try {
      setStatus(await invoke<PairStatus>("get_status"));
      setError(null);
    } catch (e) {
      setError(`Could not read status: ${e}`);
    }
  }, []);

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
    return () => {
      live = false;
      clearInterval(id);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [refresh]);

  if (!status) {
    return <main className="min-h-screen p-6 text-[13px]">{error ?? "Loading…"}</main>;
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
  const pc = status.platform === "mac" || !status.platform ? "Mac" : "PC";
  const agent = status.agent_request && !status.phone_connected ? status.agent_request : null;
  const hint = scanHint(status.phone_seen);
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
      ) : url ? (
        <>
          <div className="rounded-[10px] bg-white p-3 shadow-[0_0_0_0.5px_rgba(0,0,0,.12)]">
            <PairingQr url={url} size={agent ? QR_SIZE_WITH_BANNER : QR_SIZE} />
          </div>
          <p className="mt-4 leading-[1.45]">
            <b className="font-semibold">{hint.title}</b>
            <br />
            <span className="text-muted">{hint.detail}</span>
          </p>
          <div className="mt-3 flex items-center gap-2">
            {copied && <span className="text-xs text-ok">Copied</span>}
            <MacButton
              onClick={async () => {
                await navigator.clipboard.writeText(url);
                setCopied(true);
                setTimeout(() => setCopied(false), 1500);
              }}
            >
              Copy link
            </MacButton>
          </div>
        </>
      ) : (
        <p className="mt-10">No network address found. Connect this {pc} to Wi-Fi.</p>
      )}
      {error && <p className="mt-3 text-xs text-danger">{error}</p>}
      <p className="mt-auto flex items-center gap-1.5 pt-4 text-muted" role="status">
        <Dot color={status.phone_connected ? "bg-ok" : "bg-[#b0b3ba]"} />
        {status.phone_connected ? "Phone connected" : "No phone connected"}
      </p>
    </main>
  );
}
