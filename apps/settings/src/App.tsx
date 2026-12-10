import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  AgentWaiting,
  checkedAgo,
  Dot,
  Group,
  MacButton,
  PairingQr,
  PairRequestBox,
  Row,
  scanHint,
  type AgentRequest,
  type PairRequest,
} from "./ui";
import type { GoesTo } from "./screenshot/GoesToToggle";
import { ShortcutRecorder } from "./screenshot/ShortcutRecorder";
import { useT, type LanguageInfo } from "./i18n";

interface Status {
  pairing_urls: string[];
  phone_connected: boolean;
  mcp_url: string;
  stdio_command: string;
  launch_at_login: boolean;
  /** "Delete old captures after N days"; null is off. */
  cleanup_days: number | null;
  /** "Delete old captures" from the save folder; null keeps them. */
  saved_days?: number | null;
  problems: string[];
  delivery: { mode: DeliveryMode; folder_name: string | null };
  permissions: {
    accessibility: boolean;
    notifications: "granted" | "denied" | "notdetermined";
    /** Linux Wayland: may SnapToCursor press keys through the desktop? Null elsewhere. */
    keyboard?: KeyboardStatus | null;
  };
  pair_request: PairRequest | null;
  /** This Mac's name on the phone; `custom` is null while the Mac's own name is used. */
  phone_name: { name: string; custom: string | null; default: string; max_chars: number };
  /** A paired phone has connected before, so it can be opened from its Home Screen. */
  phone_seen: boolean;
  /** The request an agent has waited on longest. */
  agent_request: AgentRequest | null;
  /** This app's version, and a newer one when GitHub has it. */
  /** `self_update` is false for a Linux package install, which only opens the download page. */
  update: {
    current: string;
    available: string | null;
    downloading: boolean;
    self_update?: boolean;
    /** A check is running. */
    checking?: boolean;
    /** When the last check ran, in unix seconds; null before the first. */
    checked_at?: number | null;
    /** The last check couldn't reach the update server. */
    check_failed?: boolean;
  };
  /** Absent from an app before Windows support: a Mac. */
  platform?: "mac" | "windows" | "linux";
  /** Windows: the Wi-Fi is set to Public, where Windows Firewall keeps phones out. */
  network_public?: boolean;
  /** Linux: the desktop shows no tray icons (stock GNOME). */
  tray_missing?: boolean;
  /** Linux: which display server. Null elsewhere. */
  session?: "x11" | "wayland" | null;
  /** The ⌘⇧1 screenshot (macOS 14+). Absent from an app before screenshots. */
  screenshots?: Screenshots;
  /** Screen recording (macOS 15+, Windows 10 2004+, Linux). Absent from an app before recording. */
  recording?: RecordingStatus | null;
}

interface RecordingStatus {
  /** macOS 15 or later; Windows 10 2004 or later; Linux with the ScreenCast portal and GStreamer. */
  supported: boolean;
  config: {
    shortcut: string;
    goes_to: GoesTo;
    format: "mp4" | "gif";
    /** When the recording starts after the pick; `countdown_s` is the countdown's length (3, 5
     * or 10). */
    start: "now" | "countdown" | "key";
    countdown_s: number;
    /** `null` is off; "default" is the system's default microphone. */
    mic_device: string | null;
    last_mic_device: string | null;
    computer_audio: boolean;
    show_clicks: boolean;
  };
  mic_permission: "not_asked" | "allowed" | "denied";
  mic_devices: { id: string; name: string }[];
  /** What the video format is called: `MP4`, or `WebM` (Linux without an H.264 encoder). */
  video_label?: string;
  /** Why recording is off, when there's more to say than the usual line (Linux: KDE Plasma on X11). */
  unsupported_reason?: string | null;
  /** Linux: why this desktop has no record shortcut (Wayland other than GNOME). */
  shortcut_error?: string | null;
}

/** The video choice is called what the app exports: `WebM` on Linux without an H.264 encoder. */
function recordingFormats(videoLabel?: string): ["mp4" | "gif", string][] {
  return [
    ["mp4", videoLabel ?? "MP4"],
    ["gif", "GIF"],
  ];
}

const STARTS: ["now" | "countdown" | "key", string][] = [
  ["now", "Right away"],
  ["countdown", "After countdown"],
  ["key", "On a key"],
];

const COUNTDOWNS: [string, string][] = [
  ["3", "3 s"],
  ["5", "5 s"],
  ["10", "10 s"],
];

interface Screenshots {
  /** macOS 14 or later. */
  supported: boolean;
  permission: "granted" | "denied" | "unsupported";
  /** The accelerator, e.g. `CmdOrCtrl+Shift+1`. */
  shortcut: string;
  goes_to: GoesTo;
  /** The saved shortcut couldn't be registered (another app holds it). */
  shortcut_error: string | null;
}



type DeliveryMode = "paste" | "folder";
type PermissionPane = "accessibility" | "notifications" | "network" | "screen_recording";
type KeyboardStatus = "granted" | "not_asked" | "refused";

const MASK = "••••••";
const maskToken = (url: string) => url.replace(/([?&]t=)[^&#\s]*/, `$1${MASK}`);


const POLL_MS = 2000;
/** "Delete old captures" starts at this many days when switched on. */
const DEFAULT_CLEANUP_DAYS = 30;
const MAX_CLEANUP_DAYS = 365;

const SWITCH =
  "relative h-[22px] w-[38px] shrink-0 cursor-pointer appearance-none rounded-full bg-switch-off transition-colors checked:bg-ok after:absolute after:top-[2px] after:left-[2px] after:h-[18px] after:w-[18px] after:rounded-full after:bg-white after:shadow-[0_1px_2px_rgba(0,0,0,.25)] after:transition-transform checked:after:translate-x-4 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-cursor";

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
        className="h-6 w-12 rounded-md bg-card px-1.5 text-center text-ink shadow-[0_0_0_0.5px_var(--color-edge-strong)] focus-visible:outline-2 focus-visible:outline-cursor"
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
      className="h-6 w-40 rounded-md bg-card px-2 text-ink shadow-[0_0_0_0.5px_var(--color-edge-strong)] placeholder:text-faint focus-visible:outline-2 focus-visible:outline-cursor"
    />
  );
}

const MCP_NAME = "snaptocursor";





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


/** A Settings-style segmented control: one choice of a few, saved when picked. */
function Segmented<T extends string>({
  label,
  name,
  options,
  value,
  onChange,
}: {
  label: string;
  name: string;
  options: [T, string][];
  value: T;
  onChange: (v: T) => void;
}) {
  return (
    <div role="radiogroup" aria-label={label} className="inline-flex shrink-0 rounded-[7px] bg-field p-0.5">
      {options.map(([v, text]) => (
        <label
          key={v}
          className="h-[22px] cursor-pointer whitespace-nowrap rounded-[5px] px-[11px] text-[12.5px] leading-[22px] has-[:checked]:bg-card has-[:checked]:font-medium has-[:checked]:shadow-[0_1px_2px_rgba(0,0,0,.15)] has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-cursor"
        >
          <input type="radio" name={name} className="sr-only" checked={value === v} onChange={() => onChange(v)} />
          {text}
        </label>
      ))}
    </div>
  );
}

type Appearance = "system" | "light" | "dark";
const APPEARANCES: [Appearance, string][] = [
  ["system", "System"],
  ["light", "Light"],
  ["dark", "Dark"],
];

export default function App() {
  const t = useT();
  const [revealedKey, setRevealedKey] = useState<string | null>(null);
  /** A shortcut just recorded that couldn't be used; cleared by the next try. */
  const [shortcutError, setShortcutError] = useState<string | null>(null);
  const [recShortcutError, setRecShortcutError] = useState<string | null>(null);
  const seq = useRef(0);
  const inFlight = useRef(false);
  const [status, setStatus] = useState<Status | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [appearance, setAppearanceState] = useState<Appearance>("system");
  useEffect(() => {
    invoke<Appearance>("get_appearance")
      .then((a) => a && setAppearanceState(a))
      .catch(() => {});
  }, []);
  const setAppearance = (a: Appearance) => {
    setAppearanceState(a);
    invoke("set_appearance", { appearance: a }).catch((e: unknown) => setActionError(String(e)));
  };
  const [language, setLanguageState] = useState<LanguageInfo | null>(null);
  useEffect(() => {
    invoke<LanguageInfo>("get_language")
      .then((l) => l && setLanguageState(l))
      .catch(() => {});
  }, []);
  const setLanguage = (setting: string) => {
    setLanguageState((l) => l && { ...l, setting });
    invoke<LanguageInfo>("set_language", { language: setting })
      .then((info) => info && setLanguageState(info))
      .catch((e: unknown) => setActionError(String(e)));
  };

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
    // The window is hidden for a moment before it is destroyed on close: skip polls while it is
    // hidden, refresh the moment it shows again, and don't leave a revealed key or open confirm
    // behind.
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
  const windows = status.platform === "windows";
  const mac = !status.platform || status.platform === "mac";
  const pc = mac ? "Mac" : "PC";
  const notificationsOk = notifications === "granted";
  const mode = status.delivery.mode;
  const folderName = status.delivery.folder_name;
  const openSettings = (which: PermissionPane) => act(() => invoke("open_permission_settings", { which }));
  // With no folder chosen (older installs), captures are saved to Downloads.
  const chooseFolder = () => act(() => invoke("choose_delivery_folder"));
  const showFolder = () => act(() => invoke("open_save_folder"));
  const savedDays = status.saved_days ?? null;
  const setSavedDays = (days: number | null) => act(() => invoke("set_saved_days", { days }));
  const installUpdate = () => act(() => invoke("install_update"));
  const checkForUpdates = () => act(() => invoke("check_for_updates"));
  const reportIssue = () => act(() => invoke("report_issue"));
  const requestFeature = () => act(() => invoke("request_feature"));
  const setMode = (next: DeliveryMode) => act(() => invoke("set_delivery_mode", { mode: next }));
  const setPhoneName = (name: string) => act(() => invoke("set_phone_name", { name }));
  const shots = status.screenshots;
  const screenRecordingOk = shots?.permission === "granted";
  const recordShortcut = async (shortcut: string) => {
    setShortcutError(null);
    try {
      await invoke("set_screenshot_shortcut", { shortcut });
    } catch (e) {
      setShortcutError(String(e));
    }
    await refresh(true);
  };
  const rec = status.recording;
  const recordRecordingShortcut = async (shortcut: string) => {
    setRecShortcutError(null);
    try {
      await invoke("set_recording_shortcut", { shortcut });
    } catch (e) {
      setRecShortcutError(String(e));
    }
    await refresh(true);
  };
  const setRecordingFormat = (format: "mp4" | "gif") => act(() => invoke("set_recording_format", { format }));
  const setRecordingCountdown = (seconds: number) => act(() => invoke("set_recording_countdown", { seconds }));
  const setRecordingStart = (start: string) => act(() => invoke("set_recording_start", { start }));
  const setRecordingAudio = (enabled: boolean) => act(() => invoke("set_recording_computer_audio", { enabled }));
  const setRecordingClicks = (enabled: boolean) => act(() => invoke("set_recording_show_clicks", { enabled }));
  const setRecordingMic = (device: string | null) => act(() => invoke("set_recording_mic_device", { device }));
  const answerPair = (allow: boolean) =>
    act(() => invoke("answer_pair_request", { code: status.pair_request!.code, allow }));

  // Wayland only: the desktop has to allow SnapToCursor to press Ctrl+V. The row's button asks
  // through the same command as the macOS Accessibility one.
  const keyboard = status.session === "wayland" ? (status.permissions.keyboard ?? null) : null;
  const keyboardButton = keyboard === "refused" ? "Ask again" : "Allow";
  const warnings: { which: PermissionPane; text: string; button?: string }[] = [];
  if (windows && status.network_public) {
    warnings.push({
      which: "network",
      text: "This Wi-Fi is set to Public, so Windows Firewall keeps phones out. Set it to Private.",
    });
  }
  if (keyboard && keyboard !== "granted" && mode === "paste") {
    warnings.push({
      which: "accessibility",
      text: "Keyboard access is off, so SnapToCursor can't paste into your apps.",
      button: keyboardButton,
    });
  }
  if (mac && !accessibility && mode === "paste") {
    warnings.push({ which: "accessibility", text: "Accessibility is off, so SnapToCursor can't paste into your apps." });
  }
  if (mac && shots?.supported && !screenRecordingOk) {
    warnings.push({ which: "screen_recording", text: "Screen Recording is off, so SnapToCursor can't take screenshots." });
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
          <Dot color={status.phone_connected ? "bg-ok" : "bg-dot-off"} />
          {status.phone_connected ? "Phone connected" : "No phone connected"}
        </span>
      </header>

      {status.agent_request && !status.phone_connected && (
        <div className="mb-5">
          <AgentWaiting request={status.agent_request} />
        </div>
      )}

      {status.pair_request && (
        <div className="mb-5">
          <PairRequestBox request={status.pair_request} computer={pc} onAnswer={(allow) => answerPair(allow)} />
        </div>
      )}

      <Group title="Update">
        <Row>
          {!status.update.available ? (
            <>
              <div className="flex-1">
                Version {status.update.current}
                <div className="mt-0.5 text-xs text-muted">
                  {status.update.checking ? (
                    "Checking…"
                  ) : status.update.check_failed ? (
                    <span className="text-danger">Couldn't reach GitHub. Try again.</span>
                  ) : (
                    `${checkedAgo(status.update.checked_at ?? null, Date.now() / 1000)} · checks every 6 hours`
                  )}
                </div>
              </div>
              <MacButton onClick={checkForUpdates}>Check now</MacButton>
            </>
          ) : status.update.downloading ? (
            <span className="text-muted">Downloading update…</span>
          ) : (
            <>
              <div className="flex-1">
                SnapToCursor {status.update.available} is available
                <div className="mt-0.5 text-xs text-muted">
                  {status.update.self_update === false
                    ? "Opens the download page."
                    : "Installing restarts SnapToCursor."}
                </div>
              </div>
              <MacButton primary onClick={installUpdate}>
                {status.update.self_update === false ? "Get" : "Update to"} {status.update.available}
              </MacButton>
            </>
          )}
        </Row>
      </Group>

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
                  {w.button ?? "Open Settings"}
                </MacButton>
              </Row>
            ))}
          </Group>
        </div>
      )}

      {status.tray_missing && (
        <p className="mb-5 text-xs text-muted">
          Your desktop can't show SnapToCursor's icon in the top bar. On GNOME, turn on the AppIndicator
          extension. Everything in the menu is also here.
        </p>
      )}

      <Group title="Phone">
        {status.pairing_urls.length > 0 ? (
          <div className="flex items-center gap-[18px] p-4">
            <PairingQr url={status.pairing_urls[0]} />
            <div className="min-w-0">
              <p className="leading-[1.45]">
                <b className="font-semibold">{scanHint(status.phone_seen).title}</b>
                <br />
                <span className="text-muted">{scanHint(status.phone_seen).detail}</span>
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
            <span>No network address found. Connect this {pc} to Wi-Fi.</span>
          </Row>
        )}
        <Row>
          <div className="flex-1">
            <label htmlFor="phone-name" className="cursor-pointer">
              Name on phone
            </label>
            <div className="mt-0.5 text-xs text-muted">
              Tells this {pc} apart on your Home Screen. Short names fit best; re-add the icon to rename it.
            </div>
          </div>
          <NameField
            custom={status.phone_name.custom}
            placeholder={status.phone_name.default}
            maxChars={status.phone_name.max_chars}
            onSave={setPhoneName}
          />
        </Row>
        <Row>
          <div className="flex-1">
            <label htmlFor="paste-at-cursor" className="cursor-pointer">
              Paste at cursor
            </label>
            <div className="mt-0.5 text-xs text-muted">
              Also pastes what you send from the phone where your cursor is.
              {windows && mode === "paste" && " Apps running as administrator don't take it: press Ctrl+V there yourself."}
            </div>
          </div>
          <input
            id="paste-at-cursor"
            type="checkbox"
            role="switch"
            checked={mode === "paste"}
            onChange={(e) => setMode(e.target.checked ? "paste" : "folder")}
            className={SWITCH}
          />
        </Row>
      </Group>

      <Group title="Saving">
        <Row>
          <div className="flex-1">
            Save folder
            <div className="mt-0.5 text-xs text-muted">
              Screenshots, recordings and what you send from the phone. Each is also copied, ready to paste.
            </div>
          </div>
          <span className="flex shrink-0 items-center gap-2.5">
            <span className="text-muted">{folderName ?? "Downloads"}</span>
            <MacButton onClick={showFolder}>{mac ? "Show in Finder" : windows ? "Show in File Explorer" : "Show in your file manager"}</MacButton>
            <MacButton onClick={chooseFolder}>Change…</MacButton>
          </span>
        </Row>
        <Row>
          <div className="flex-1">
            <label htmlFor="cleanup" className="cursor-pointer">
              Delete old captures
            </label>
            <div className="mt-0.5 text-xs text-muted">
              Only the ones SnapToCursor saved; nothing else in the folder is touched.
            </div>
          </div>
          <span className="flex items-center gap-3">
            {savedDays !== null && <DaysField days={savedDays} onSave={(d) => setSavedDays(d)} />}
            <input
              id="cleanup"
              type="checkbox"
              role="switch"
              checked={savedDays !== null}
              onChange={(e) => setSavedDays(e.target.checked ? DEFAULT_CLEANUP_DAYS : null)}
              className={SWITCH}
            />
          </span>
        </Row>
      </Group>

      {shots && (
        <Group title="Screenshots">
          {shots.supported ? (
            <>
              <Row>
                <div className="flex-1">
                  Shortcut
                  {(shortcutError ?? shots.shortcut_error) && (
                    <div className="mt-0.5 text-xs text-danger">{shortcutError ?? shots.shortcut_error}</div>
                  )}
                </div>
                <ShortcutRecorder
                  shortcut={shots.shortcut}
                  onRecord={recordShortcut}
                  retry={Boolean(shortcutError ?? shots.shortcut_error)}
                />
              </Row>
            </>
          ) : (
            <Row>
              <span className="text-muted">
                {mac ? "Screenshots need macOS 14 Sonoma or later." : "Screenshots need a desktop session."}
              </span>
            </Row>
          )}
        </Group>
      )}

      {rec && (
        <Group title="Screen recordings">
          {rec.supported ? (
            <>
              <Row>
                <div className="flex-1">
                  Shortcut
                  {(recShortcutError ?? rec.shortcut_error) && (
                    <div className="mt-0.5 text-xs text-danger">{recShortcutError ?? rec.shortcut_error}</div>
                  )}
                </div>
                <ShortcutRecorder
                  shortcut={rec.config.shortcut}
                  onRecord={recordRecordingShortcut}
                  retry={Boolean(recShortcutError ?? rec.shortcut_error)}
                />
              </Row>
              <Row>
                <span>Format</span>
                <Segmented
                  label="Format"
                  name="recording-format"
                  options={recordingFormats(rec.video_label)}
                  value={rec.config.format}
                  onChange={setRecordingFormat}
                />
              </Row>
              <Row>
                <div>
                  Start recording
                  <div className="mt-0.5 text-xs text-muted">Once the area is picked; T in the picker switches</div>
                </div>
                <Segmented
                  label="Start recording"
                  name="recording-start"
                  options={STARTS}
                  value={rec.config.start}
                  onChange={setRecordingStart}
                />
              </Row>
              {rec.config.start === "countdown" && (
                <Row>
                  <span>Count down from</span>
                  <Segmented
                    label="Count down from"
                    name="recording-countdown"
                    options={COUNTDOWNS}
                    value={String(rec.config.countdown_s)}
                    onChange={(v) => setRecordingCountdown(Number(v))}
                  />
                </Row>
              )}
              <Row>
                <div>
                  Record computer audio
                  <div className="mt-0.5 text-xs text-muted">Sound from apps, not the microphone</div>
                </div>
                <input
                  type="checkbox"
                  role="switch"
                  aria-label="Record computer audio"
                  checked={rec.config.computer_audio}
                  onChange={(e) => setRecordingAudio(e.target.checked)}
                  className={SWITCH}
                />
              </Row>
              <Row>
                <div>
                  Microphone
                  {rec.mic_permission === "denied" && rec.config.mic_device !== null && (
                    <div className="mt-0.5 text-xs text-danger">
                      Microphone access is off; recordings have no voice.
                    </div>
                  )}
                </div>
                <select
                  aria-label="Microphone"
                  value={rec.config.mic_device ?? ""}
                  onChange={(e) => setRecordingMic(e.target.value === "" ? null : e.target.value)}
                  className="h-[26px] max-w-[220px] cursor-pointer truncate rounded-[6px] bg-field px-2 text-[12.5px] focus-visible:outline-2 focus-visible:outline-cursor"
                >
                  <option value="">Off</option>
                  {rec.config.mic_device !== null && !rec.mic_devices.some((d) => d.id === rec.config.mic_device) && (
                    <option value={rec.config.mic_device}>
                      {rec.config.mic_device === "default" ? "Default microphone" : rec.config.mic_device}
                    </option>
                  )}
                  {rec.mic_devices.map((d) => (
                    <option key={d.id} value={d.id}>
                      {d.name}
                    </option>
                  ))}
                </select>
              </Row>
              <Row>
                <div>
                  Show clicks
                  <div className="mt-0.5 text-xs text-muted">
                    Draws a ring where you click into the video. Agents always get the clicks as text.
                  </div>
                </div>
                <input
                  type="checkbox"
                  role="switch"
                  aria-label="Show clicks"
                  checked={rec.config.show_clicks}
                  onChange={(e) => setRecordingClicks(e.target.checked)}
                  className={SWITCH}
                />
              </Row>
            </>
          ) : (
            <Row>
              <span className="text-muted">
                {rec.unsupported_reason
                  ? rec.unsupported_reason
                  : windows
                    ? "Screen recordings need Windows 10 version 2004 or later."
                    : mac
                      ? "Screen recordings need macOS 15 Sequoia or later."
                      : "Screen recordings need the ScreenCast portal and GStreamer's PipeWire and VP8 plugins (gstreamer1.0-pipewire, gstreamer1.0-plugins-good)."}
              </span>
            </Row>
          )}
        </Group>
      )}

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
            <span className="text-faint">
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

      {/* Windows has no Accessibility permission, and toasts need no permission up front. Linux X11
          needs none either; Wayland asks for Keyboard access. */}
      {keyboard && (
        <Group title="Permissions">
          <Row>
            <div>
              Keyboard access
              {keyboard === "refused" && (
                <div className="mt-0.5 text-xs text-muted">
                  Your desktop didn't allow it. Ask again, or press Ctrl+V yourself after each capture.
                </div>
              )}
            </div>
            <span className="flex items-center gap-3">
              <span className="flex items-center gap-1.5">
                <Dot color={keyboard === "granted" ? "bg-ok" : "bg-danger"} />
                {keyboard === "granted" ? "Allowed" : "Not allowed"}
              </span>
              {keyboard !== "granted" && (
                <MacButton onClick={() => openSettings("accessibility")}>{keyboardButton}</MacButton>
              )}
            </span>
          </Row>
        </Group>
      )}
      {mac && (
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
          {shots?.supported &&
            permission("Screen Recording", screenRecordingOk, screenRecordingOk ? "Allowed" : "Off", "screen_recording")}
          {rec?.supported && (
            <Row>
              <div>
                Microphone
                {rec.mic_permission === "not_asked" && (
                  <div className="mt-0.5 text-xs text-muted">Asked the first time you turn on Mic</div>
                )}
              </div>
              <span className="flex items-center gap-3">
                <span className="flex items-center gap-1.5">
                  <Dot
                    color={
                      rec.mic_permission === "allowed"
                        ? "bg-ok"
                        : rec.mic_permission === "denied"
                          ? "bg-danger"
                          : "bg-dot-off"
                    }
                  />
                  <span>
                    {rec.mic_permission === "allowed" ? "Allowed" : rec.mic_permission === "denied" ? "Off" : "Not asked yet"}
                  </span>
                </span>
                {rec.mic_permission === "denied" && (
                  <MacButton onClick={() => act(() => invoke("recording_open_mic_settings"))}>Open Settings</MacButton>
                )}
              </span>
            </Row>
          )}
        </Group>
      )}

      <Group title="General">
        <Row>
          <div>
            Appearance
            <div className="mt-0.5 text-xs text-muted">Settings and the editors; toolbars stay black</div>
          </div>
          <Segmented label="Appearance" name="appearance" options={APPEARANCES} value={appearance} onChange={setAppearance} />
        </Row>
        {language && (
          <Row>
            <label htmlFor="language" className="flex-1">
              {t("settings-language")}
            </label>
            <select
              id="language"
              value={language.setting}
              onChange={(e) => setLanguage(e.target.value)}
              className="h-[26px] max-w-[220px] cursor-pointer truncate rounded-[6px] bg-field px-2 text-[12.5px] focus-visible:outline-2 focus-visible:outline-cursor"
            >
              <option value="system">
                {t("settings-language-system", {
                  name: language.available.find((l) => l.tag === language.resolved)?.name ?? language.resolved,
                })}
              </option>
              {[...language.available]
                .sort((a, b) => a.name.localeCompare(b.name))
                .map((l) => (
                  <option key={l.tag} value={l.tag}>
                    {l.name}
                  </option>
                ))}
            </select>
          </Row>
        )}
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

      <footer className="mt-2 text-center text-xs text-muted">
        <span>SnapToCursor {status.update.current}</span>
        {" · "}
        <button type="button" className="underline underline-offset-2 hover:text-ink" onClick={reportIssue}>
          Report an issue
        </button>
        {" · "}
        <button type="button" className="underline underline-offset-2 hover:text-ink" onClick={requestFeature}>
          Request a feature
        </button>
      </footer>
    </main>
  );
}
