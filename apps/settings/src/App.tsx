import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import QRCode from "qrcode";

interface Status {
  pairing_urls: string[];
  phone_connected: boolean;
  mcp_url: string;
  stdio_command: string;
  launch_at_login: boolean;
  /** "Delete old captures after N days"; null is off. */
  cleanup_days: number | null;
  problems: string[];
  delivery: { mode: DeliveryMode; folder_name: string | null };
  permissions: { accessibility: boolean; notifications: "granted" | "denied" | "notdetermined" };
  pair_request: { code: string; device: string } | null;
  /** This Mac's name on the phone; `custom` is null while the Mac's own name is used. */
  phone_name: { name: string; custom: string | null; default: string; max_chars: number };
}

type DeliveryMode = "paste" | "folder";
type PermissionPane = "accessibility" | "notifications";

const MASK = "••••••";
const maskToken = (url: string) => url.replace(/([?&]t=)[^&#\s]*/, `$1${MASK}`);

const MODES: [DeliveryMode, string][] = [
  ["paste", "Paste at cursor"],
  ["folder", "Save to folder"],
];

const POLL_MS = 2000;
const DEFAULT_CLEANUP_DAYS = 7;
const MAX_CLEANUP_DAYS = 365;

const SWITCH =
  "relative h-[22px] w-[38px] shrink-0 cursor-pointer appearance-none rounded-full bg-[#d9d9de] transition-colors checked:bg-ok after:absolute after:top-[2px] after:left-[2px] after:h-[18px] after:w-[18px] after:rounded-full after:bg-white after:shadow-[0_1px_2px_rgba(0,0,0,.25)] after:transition-transform checked:after:translate-x-4 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-cursor";

/** "after [N] days": a typed number is saved on Enter or when the field loses focus. */
function DaysField({ days, onSave }: { days: number; onSave: (d: number) => void }) {
  const [draft, setDraft] = useState(String(days));
  useEffect(() => setDraft(String(days)), [days]);
  const commit = () => {
    const n = Number(draft);
    if (Number.isInteger(n) && n >= 1 && n <= MAX_CLEANUP_DAYS) {
      if (n !== days) onSave(n);
    } else {
      setDraft(String(days));
    }
  };
  return (
    <label className="flex items-center gap-1.5 text-muted">
      after
      <input
        type="number"
        inputMode="numeric"
        min={1}
        max={MAX_CLEANUP_DAYS}
        aria-label="Days to keep captures"
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
        className="h-6 w-12 rounded-md bg-white px-1.5 text-center text-ink shadow-[0_0_0_0.5px_rgba(0,0,0,.2)] focus-visible:outline-2 focus-visible:outline-cursor"
      />
      days
    </label>
  );
}
/** "Name on phone": saved on Enter or when the field loses focus; blank goes back to the Mac's name. */
function NameField({
  custom,
  placeholder,
  maxChars,
  onSave,
}: {
  custom: string | null;
  placeholder: string;
  maxChars: number;
  onSave: (name: string) => void;
}) {
  const [draft, setDraft] = useState(custom ?? "");
  useEffect(() => setDraft(custom ?? ""), [custom]);
  const commit = () => {
    const next = draft.trim();
    if (next !== (custom ?? "")) onSave(next);
    else setDraft(custom ?? "");
  };
  return (
    <input
      id="phone-name"
      type="text"
      value={draft}
      placeholder={placeholder}
      maxLength={maxChars}
      spellCheck={false}
      autoComplete="off"
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") (e.target as HTMLInputElement).blur();
        if (e.key === "Escape") {
          setDraft(custom ?? "");
          (e.target as HTMLInputElement).blur();
        }
      }}
      className="h-6 w-40 rounded-md bg-white px-2 text-ink shadow-[0_0_0_0.5px_rgba(0,0,0,.2)] placeholder:text-[#9a9ea6] focus-visible:outline-2 focus-visible:outline-cursor"
    />
  );
}

const MCP_NAME = "snaptocursor";

/** A macOS-style button: small, white, hairline edge. */
function MacButton({ children, onClick, primary = false }: { children: ReactNode; onClick: () => void; primary?: boolean }) {
  const look = primary
    ? "bg-cursor text-white"
    : "bg-white shadow-[0_0_0_0.5px_rgba(0,0,0,.2),0_1px_1px_rgba(0,0,0,.06)] active:bg-haze";
  return (
    <button type="button" onClick={onClick} className={`h-6 shrink-0 rounded-md px-2.5 text-[13px] whitespace-nowrap ${look}`}>
      {children}
    </button>
  );
}

function Group({ title, children, tone = "plain" }: { title?: string; children: ReactNode; tone?: "plain" | "warn" | "error" }) {
  const look = {
    plain: "bg-white shadow-[0_0_0_0.5px_rgba(0,0,0,.12)] divide-line",
    warn: "bg-[#fff8e6] shadow-[0_0_0_0.5px_rgba(194,124,0,.35)] divide-[rgba(194,124,0,.2)]",
    error: "bg-[#fdecea] shadow-[0_0_0_0.5px_rgba(217,45,32,.3)] divide-[rgba(217,45,32,.15)] text-[#8c1d13]",
  }[tone];
  return (
    <section className="mt-5 first:mt-0">
      {title && <h2 className="mb-[7px] ml-1 text-[13px] font-semibold text-muted">{title}</h2>}
      <div className={`divide-y-[0.5px] rounded-[10px] ${look}`}>{children}</div>
    </section>
  );
}

function Row({ children }: { children: ReactNode }) {
  return <div className="flex min-h-11 items-center justify-between gap-3 px-3.5 py-2">{children}</div>;
}

function Dot({ color }: { color: string }) {
  return <span className={`inline-block h-2 w-2 shrink-0 rounded-full ${color}`} aria-hidden="true" />;
}

function CopyButton({ label, text }: { label: string; text: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <span className="flex items-center gap-2">
      {copied && <span className="text-xs text-ok">Copied</span>}
      <MacButton
        onClick={async () => {
          await navigator.clipboard.writeText(text);
          setCopied(true);
          setTimeout(() => setCopied(false), 1500);
        }}
      >
        {label}
      </MacButton>
    </span>
  );
}

function ConfigBlock({ label, text }: { label: string; text: string }) {
  return (
    <div className="px-3.5 py-2.5">
      <div className="flex items-center justify-between gap-3">
        <span>{label.replace("Copy ", "")}</span>
        <CopyButton label={label} text={text} />
      </div>
      <code className="mt-2 block rounded-md bg-haze px-2.5 py-2 font-mono text-[11.5px] break-all text-muted">{text}</code>
    </div>
  );
}

function PairingQr({ url }: { url: string }) {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    QRCode.toDataURL(url, { width: 264, margin: 1 }).then((s) => live && setSrc(s));
    return () => {
      live = false;
    };
  }, [url]);
  return src ? <img src={src} alt="Pairing QR code" width={132} height={132} className="shrink-0" /> : null;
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
    // The window is preloaded and only hidden on close: skip polls while it is hidden, refresh
    // the moment it shows again, and don't leave a revealed key or open confirm behind.
    const id = setInterval(() => {
      if (!document.hidden) refresh();
    }, POLL_MS);
    const onVisibility = () => {
      if (document.hidden) {
        setRevealedKey(null);
        setConfirming(false);
      } else {
        refresh(true);
      }
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      clearInterval(id);
      document.removeEventListener("visibilitychange", onVisibility);
    };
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
    return <main className="min-h-screen p-6 text-[13px]">{error ?? "Loading…"}</main>;
  }

  const urlsKey = status.pairing_urls.join("\n");
  const revealed = revealedKey === urlsKey;
  const { accessibility, notifications } = status.permissions;
  const notificationsOk = notifications === "granted";
  const mode = status.delivery.mode;
  const folderName = status.delivery.folder_name;
  const openSettings = (which: PermissionPane) => act(() => invoke("open_permission_settings", { which }));
  // Choosing a folder also switches to "Save to folder"; with none chosen it saves to Downloads.
  const chooseFolder = () => act(() => invoke("choose_delivery_folder"));
  const useDownloads = () => act(() => invoke("reset_delivery_folder"));
  const showFolder = () => act(() => invoke("open_save_folder"));
  const setCleanup = (days: number | null) => act(() => invoke("set_cleanup_days", { days }));
  const setMode = (next: DeliveryMode) => act(() => invoke("set_delivery_mode", { mode: next }));
  const setPhoneName = (name: string) => act(() => invoke("set_phone_name", { name }));

  const warnings: { which: PermissionPane; text: string }[] = [];
  if (!accessibility && mode === "paste") {
    warnings.push({ which: "accessibility", text: "Accessibility is off, so SnapToCursor can't paste into your apps." });
  }
  // Only an explicit Denied warns: the notification plugin never asks for authorization,
  // so NotDetermined can last forever while notifications still show.
  if (notifications === "denied") {
    warnings.push({
      which: "notifications",
      text: "Notifications are off, so you won't be told when an agent asks for a capture.",
    });
  }
  const problems = [...status.problems, ...(error ? [error] : []), ...(actionError ? [actionError] : [])];

  const httpConfig = JSON.stringify({ mcpServers: { [MCP_NAME]: { url: status.mcp_url } } });
  const stdioConfig = JSON.stringify({
    mcpServers: { [MCP_NAME]: { command: status.stdio_command, args: ["--mcp-stdio"] } },
  });
  const addCommand = `claude mcp add --transport http --scope user ${MCP_NAME} ${status.mcp_url}`;

  const permission = (name: string, ok: boolean, text: string, which: PermissionPane, note?: string) => (
    <Row>
      <div>
        {name}
        {note && <div className="mt-0.5 text-xs text-muted">{note}</div>}
      </div>
      <span className="flex items-center gap-3">
        <span className="flex items-center gap-1.5">
          <Dot color={ok ? "bg-ok" : "bg-danger"} />
          {text}
        </span>
        {!ok && <MacButton onClick={() => openSettings(which)}>Open Settings</MacButton>}
      </span>
    </Row>
  );

  return (
    <main className="min-h-screen px-6 pt-[22px] pb-8 text-[13px]">
      <header className="mb-[18px] flex items-center justify-between">
        <h1 className="flex items-center gap-1 text-xl font-semibold tracking-[-0.01em]">
          SnapToCursor
          <svg width="7" height="23" viewBox="0 0 10 32" fill="currentColor" className="text-cursor" aria-hidden="true">
            <rect x="3" y="1" width="4" height="30" rx="1" />
            <rect width="10" height="3.5" rx="1.75" />
            <rect y="28.5" width="10" height="3.5" rx="1.75" />
          </svg>
        </h1>
        <span className="flex items-center gap-1.5 text-muted">
          <Dot color={status.phone_connected ? "bg-ok" : "bg-[#b0b3ba]"} />
          {status.phone_connected ? "Phone connected" : "No phone connected"}
        </span>
      </header>

      {status.pair_request && (
        <div role="alertdialog" aria-label="Pair a phone?" className="mb-5">
          <Group tone="warn">
            <div className="space-y-2.5 px-3.5 py-3">
              <p className="leading-[1.45]">
                <b className="font-semibold">Pair a phone?</b> {status.pair_request.device} is asking to send captures
                to this Mac. Allow it only if your phone shows this code:
              </p>
              <p aria-label="Pairing code" className="font-mono text-[22px] font-semibold tracking-[0.3em]">
                {status.pair_request.code}
              </p>
              <div className="flex gap-2">
                <MacButton
                  primary
                  onClick={() => act(() => invoke("answer_pair_request", { code: status.pair_request!.code, allow: true }))}
                >
                  Allow
                </MacButton>
                <MacButton
                  onClick={() => act(() => invoke("answer_pair_request", { code: status.pair_request!.code, allow: false }))}
                >
                  Deny
                </MacButton>
              </div>
            </div>
          </Group>
        </div>
      )}

      {problems.length > 0 && (
        <Group tone="error">
          {problems.map((p) => (
            <Row key={p}>
              <span>{p}</span>
            </Row>
          ))}
        </Group>
      )}

      {warnings.length > 0 && (
        <div role="alert">
          <Group tone="warn">
            {warnings.map((w) => (
              <Row key={w.which}>
                <span>{w.text}</span>
                <MacButton primary onClick={() => openSettings(w.which)}>
                  Open Settings
                </MacButton>
              </Row>
            ))}
          </Group>
        </div>
      )}

      <Group title="Phone">
        {status.pairing_urls.length > 0 ? (
          <div className="flex items-center gap-[18px] p-4">
            <PairingQr url={status.pairing_urls[0]} />
            <div className="min-w-0">
              <p className="leading-[1.45]">
                <b className="font-semibold">Scan with your iPhone camera</b>
                <br />
                <span className="text-muted">Then add the page to your Home Screen to open it in one tap.</span>
              </p>
              <div className="mt-2 mb-2.5 space-y-0.5">
                {status.pairing_urls.map((u) => (
                  <p key={u} className="font-mono text-xs break-all text-muted">
                    {revealed ? u : maskToken(u)}
                  </p>
                ))}
              </div>
              <div className="flex gap-2">
                <MacButton onClick={() => act(() => navigator.clipboard.writeText(status.pairing_urls[0]))}>Copy link</MacButton>
                <MacButton onClick={() => setRevealedKey(revealed ? null : urlsKey)}>{revealed ? "Hide" : "Show"}</MacButton>
              </div>
            </div>
          </div>
        ) : (
          <Row>
            <span>No network address found. Connect this Mac to Wi-Fi.</span>
          </Row>
        )}
        <Row>
          <div className="flex-1">
            <label htmlFor="phone-name" className="cursor-pointer">
              Name on phone
            </label>
            <div className="mt-0.5 text-xs text-muted">
              Tells this Mac apart on your Home Screen. Short names fit best; re-add the icon to rename it.
            </div>
          </div>
          <NameField
            custom={status.phone_name.custom}
            placeholder={status.phone_name.default}
            maxChars={status.phone_name.max_chars}
            onSave={setPhoneName}
          />
        </Row>
      </Group>

      <Group title="Captures you send">
        <Row>
          <span>Goes to</span>
          <div role="radiogroup" aria-label="Goes to" className="inline-flex rounded-[7px] bg-[#e8e8ed] p-0.5">
            {MODES.map(([value, label]) => (
              <label
                key={value}
                className="h-[22px] cursor-pointer rounded-[5px] px-[11px] text-[12.5px] leading-[22px] has-[:checked]:bg-white has-[:checked]:font-medium has-[:checked]:shadow-[0_1px_2px_rgba(0,0,0,.15)] has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-cursor"
              >
                <input
                  type="radio"
                  name="delivery-mode"
                  className="sr-only"
                  checked={mode === value}
                  onChange={() => setMode(value)}
                />
                {label}
              </label>
            ))}
          </div>
        </Row>
        {mode === "folder" && (
          <Row>
            <span>Folder</span>
            <span className="flex items-center gap-2.5">
              <span className="text-muted">{folderName ?? "Downloads"}</span>
              {folderName && <MacButton onClick={useDownloads}>Use Downloads</MacButton>}
              <MacButton onClick={showFolder}>Show in Finder</MacButton>
              <MacButton onClick={chooseFolder}>Change…</MacButton>
            </span>
          </Row>
        )}
        <Row>
          <div className="flex-1">
            <label htmlFor="cleanup" className="cursor-pointer">
              Delete old captures
            </label>
            <div className="mt-0.5 text-xs text-muted">
              Only SnapToCursor's own copies, kept for agents. Your save folder is never touched.
            </div>
          </div>
          <span className="flex items-center gap-3">
            {status.cleanup_days !== null && <DaysField days={status.cleanup_days} onSave={(d) => setCleanup(d)} />}
            <input
              id="cleanup"
              type="checkbox"
              role="switch"
              checked={status.cleanup_days !== null}
              onChange={(e) => setCleanup(e.target.checked ? DEFAULT_CLEANUP_DAYS : null)}
              className={SWITCH}
            />
          </span>
        </Row>
      </Group>

      <Group title="Agents">
        <Row>
          <div>
            Claude Code
            <div className="mt-0.5 text-xs text-muted">Adds SnapToCursor with one Terminal command</div>
          </div>
          <CopyButton label="Copy command" text={addCommand} />
        </Row>
        <details className="group">
          <summary className="flex min-h-11 cursor-pointer list-none items-center justify-between px-3.5 py-2 [&::-webkit-details-marker]:hidden">
            <span>Cursor and other apps</span>
            <span className="text-[#9a9ea6]">
              <span className="group-open:hidden">Show config ›</span>
              <span className="hidden group-open:inline">Hide config</span>
            </span>
          </summary>
          <div className="border-t-[0.5px] border-line">
            <ConfigBlock label="Copy HTTP config" text={httpConfig} />
            <ConfigBlock label="Copy stdio config" text={stdioConfig} />
            <p className="px-3.5 pb-3 text-xs text-muted">
              Tools that only start a command use the stdio form; they launch SnapToCursor if it isn't running.
            </p>
          </div>
        </details>
      </Group>

      <Group title="Permissions">
        {permission(
          "Accessibility",
          accessibility,
          accessibility ? "Allowed" : "Off",
          "accessibility",
          accessibility ? undefined : "After updating SnapToCursor you may need to allow it again.",
        )}
        {permission(
          "Notifications",
          notificationsOk,
          notificationsOk ? "Allowed" : notifications === "denied" ? "Off" : "Not asked yet",
          "notifications",
        )}
      </Group>

      <Group title="General">
        <Row>
          <label htmlFor="login" className="flex-1 cursor-pointer">
            Open at login
          </label>
          <input
            id="login"
            type="checkbox"
            role="switch"
            checked={status.launch_at_login}
            onChange={(e) => act(() => invoke("set_launch_at_login", { enabled: e.target.checked }))}
            className={SWITCH}
          />
        </Row>
      </Group>

      <Group>
        {confirming ? (
          <div className="space-y-2.5 px-3.5 py-3">
            <p>Unpair phone? This makes a new code; the paired phone stops working.</p>
            <div className="flex gap-2">
              <button
                type="button"
                className="h-6 rounded-md bg-danger px-2.5 text-white"
                onClick={() =>
                  act(async () => {
                    await invoke("revoke_pairing");
                    setConfirming(false);
                  })
                }
              >
                Confirm
              </button>
              <MacButton onClick={() => setConfirming(false)}>Cancel</MacButton>
            </div>
          </div>
        ) : (
          <Row>
            <button type="button" className="text-danger" onClick={() => setConfirming(true)}>
              Unpair phone…
            </button>
          </Row>
        )}
      </Group>
    </main>
  );
}
