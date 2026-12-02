import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import QRCode from "qrcode";

interface Status {
  pairing_urls: string[];
  phone_connected: boolean;
  mcp_url: string;
  stdio_command: string;
  launch_at_login: boolean;
  captures_dir: string;
  problems: string[];
  delivery: { mode: DeliveryMode; folder_name: string | null };
  permissions: { accessibility: boolean; notifications: "granted" | "denied" | "notdetermined" };
}

type DeliveryMode = "paste" | "downloads" | "folder";
type PermissionPane = "accessibility" | "notifications";

const MASK = "••••••";
const maskToken = (url: string) => url.replace(/([?&]t=)[^&#\s]*/, `$1${MASK}`);

const MODES: [DeliveryMode, string][] = [
  ["paste", "Paste at cursor"],
  ["downloads", "Downloads"],
  ["folder", "Custom folder"],
];

const POLL_MS = 2000;
const MCP_NAME = "snaptocursor";

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="mt-6">
      <h2 className="text-base font-semibold">{title}</h2>
      <div className="mt-2 space-y-2">{children}</div>
    </section>
  );
}

function CopyRow({ label, text }: { label: string; text: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <div>
      <button
        className="rounded border px-2 py-1 text-sm"
        onClick={async () => {
          await navigator.clipboard.writeText(text);
          setCopied(true);
          setTimeout(() => setCopied(false), 1500);
        }}
      >
        {label}
      </button>
      {copied && <span className="ml-2 text-xs text-green-700">Copied</span>}
      <code className="mt-1 block break-all rounded bg-gray-100 p-2 text-xs">{text}</code>
    </div>
  );
}

function PairingQr({ url }: { url: string }) {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    QRCode.toDataURL(url, { width: 220, margin: 1 }).then((s) => live && setSrc(s));
    return () => {
      live = false;
    };
  }, [url]);
  return src ? <img src={src} alt="Pairing QR code" width={220} height={220} /> : null;
}

function SettingsButton({ onOpen }: { onOpen: () => void }) {
  return (
    <button className="rounded border px-2 py-1 text-sm" onClick={onOpen}>
      Open System Settings
    </button>
  );
}

export default function App() {
  const [revealedKey, setRevealedKey] = useState<string | null>(null);
  const seq = useRef(0);
  const inFlight = useRef(false);
  const [status, setStatus] = useState<Status | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [confirming, setConfirming] = useState(false);

  // `force` (after an action) always fetches; a timer tick skips while a poll is outstanding.
  // Only the newest request may update the state, so a slow older poll can't overwrite it.
  const refresh = useCallback(async (force = false) => {
    if (!force && inFlight.current) return;
    const mine = ++seq.current;
    inFlight.current = true;
    try {
      const next = await invoke<Status>("get_status");
      if (mine === seq.current) {
        setStatus(next);
        setError(null);
      }
    } catch (e) {
      if (mine === seq.current) setError(`Could not read status: ${e}`);
    } finally {
      if (mine === seq.current) inFlight.current = false;
    }
  }, []);

  useEffect(() => {
    refresh();
    const id = setInterval(() => refresh(), POLL_MS);
    return () => clearInterval(id);
  }, [refresh]);

  const act = async (fn: () => Promise<unknown>) => {
    setActionError(null);
    try {
      await fn();
      await refresh(true);
    } catch (e) {
      setActionError(String(e));
    }
  };

  if (!status) {
    return <main className="p-6 font-sans text-sm">{error ?? "Loading…"}</main>;
  }

  const urlsKey = status.pairing_urls.join("\n");
  const revealed = revealedKey === urlsKey;
  const { accessibility, notifications } = status.permissions;
  const notificationsOk = notifications === "granted";
  const mode = status.delivery.mode;
  const openSettings = (which: PermissionPane) =>
    act(() => invoke("open_permission_settings", { which }));
  const warnings: { which: PermissionPane; text: string }[] = [];
  if (!accessibility && mode === "paste") {
    warnings.push({
      which: "accessibility",
      text: "Accessibility is off, so SnapToCursor can't paste into your apps.",
    });
  }
  // Only an explicit Denied warns: the notification plugin never asks for authorization,
  // so NotDetermined can last forever while notifications still show.
  if (notifications === "denied") {
    warnings.push({
      which: "notifications",
      text: "Notifications are off, so you won't be told when an agent asks for a capture.",
    });
  }

  const httpConfig = JSON.stringify({ mcpServers: { [MCP_NAME]: { url: status.mcp_url } } });
  const stdioConfig = JSON.stringify({
    mcpServers: { [MCP_NAME]: { command: status.stdio_command, args: ["--mcp-stdio"] } },
  });
  const addCommand = `claude mcp add --transport http --scope user ${MCP_NAME} ${status.mcp_url}`;

  return (
    <main className="p-6 font-sans text-sm">
      <h1 className="text-xl font-semibold">SnapToCursor</h1>
      {[...status.problems, ...(error ? [error] : []), ...(actionError ? [actionError] : [])].map((p) => (
        <p key={p} className="mt-2 rounded bg-red-100 p-2 text-red-800">
          {p}
        </p>
      ))}

      {warnings.length > 0 && (
        <div role="alert" className="mt-2 space-y-2 rounded bg-amber-100 p-2 text-amber-900">
          {warnings.map((w) => (
            <div key={w.which} className="flex items-center justify-between gap-2">
              <span>{w.text}</span>
              <SettingsButton onOpen={() => openSettings(w.which)} />
            </div>
          ))}
        </div>
      )}

      <Section title="Pair your phone">
        {status.pairing_urls.length > 0 ? (
          <>
            <PairingQr url={status.pairing_urls[0]} />
            {status.pairing_urls.map((u) => (
              <p key={u} className="break-all text-xs">
                {revealed ? u : maskToken(u)}
              </p>
            ))}
            <div className="flex gap-2">
              <button className="rounded border px-2 py-1 text-sm" onClick={() => setRevealedKey(revealed ? null : urlsKey)}>
                {revealed ? "Hide" : "Show"}
              </button>
              <button
                className="rounded border px-2 py-1 text-sm"
                onClick={() => act(() => navigator.clipboard.writeText(status.pairing_urls[0]))}
              >
                Copy link
              </button>
            </div>
          </>
        ) : (
          <p>No network address found. Connect this Mac to Wi-Fi.</p>
        )}
        <p>{status.phone_connected ? "Phone connected" : "No phone connected"}</p>
      </Section>

      <Section title="Connect an agent">
        <CopyRow label="Copy command" text={addCommand} />
        <CopyRow label="Copy HTTP config" text={httpConfig} />
        <CopyRow label="Copy stdio config" text={stdioConfig} />
        <p className="text-xs text-gray-600">
          Tools that only start a command use the stdio form; they launch SnapToCursor if it isn't running.
        </p>
      </Section>

      <Section title="General">
        <label className="flex items-center gap-2">
          <input
            type="checkbox"
            checked={status.launch_at_login}
            onChange={(e) => act(() => invoke("set_launch_at_login", { enabled: e.target.checked }))}
          />
          Launch at login
        </label>
      </Section>

      <Section title="Captures you send">
        {MODES.map(([value, label]) => (
          <label key={value} className="flex items-center gap-2">
            <input
              type="radio"
              name="delivery-mode"
              checked={mode === value}
              onChange={() => act(() => invoke("set_delivery_mode", { mode: value }))}
            />
            {label}
          </label>
        ))}
        <div className="flex items-center gap-2">
          <button
            className="rounded border px-2 py-1"
            onClick={() => act(() => invoke("choose_delivery_folder"))}
          >
            Choose folder…
          </button>
          <span>{status.delivery.folder_name ?? "No folder chosen"}</span>
        </div>
        <button
          className="rounded border px-2 py-1"
          onClick={() => act(() => invoke("open_captures_folder"))}
        >
          Open captures folder
        </button>
      </Section>

      <Section title="Permissions">
        <div className="flex items-center justify-between gap-2">
          <span>Accessibility: {accessibility ? "Allowed" : "Not allowed"}</span>
          <SettingsButton onOpen={() => openSettings("accessibility")} />
        </div>
        <p className="text-xs text-gray-600">After updating SnapToCursor you may need to allow it again.</p>
        <div className="flex items-center justify-between gap-2">
          <span>
            Notifications:{" "}
            {notificationsOk ? "Allowed" : notifications === "denied" ? "Denied" : "Not asked yet"}
          </span>
          <SettingsButton onOpen={() => openSettings("notifications")} />
        </div>
      </Section>

      <Section title="Danger zone">
        {confirming ? (
          <div className="space-y-2">
            <p>Unpair phone? This makes a new code; the paired phone stops working.</p>
            <button
              className="mr-2 rounded bg-red-600 px-2 py-1 text-white"
              onClick={() =>
                act(async () => {
                  await invoke("revoke_pairing");
                  setConfirming(false);
                })
              }
            >
              Confirm
            </button>
            <button className="rounded border px-2 py-1" onClick={() => setConfirming(false)}>
              Cancel
            </button>
          </div>
        ) : (
          <button className="rounded border border-red-600 px-2 py-1 text-red-700" onClick={() => setConfirming(true)}>
            Unpair phone
          </button>
        )}
      </Section>
    </main>
  );
}
