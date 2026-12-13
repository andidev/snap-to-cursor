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
  seenAgo,
  shortDate,
  type AgentRequest,
  type Computer,
  type PairRequest,
  type PhoneServer,
} from "./ui";
import { ShortcutRecorder } from "./screenshot/ShortcutRecorder";
import { useT, useTranslator, type LanguageInfo } from "./i18n";
import { rich, type TFn } from "@snaptocursor/i18n";

/** A paired phone, as `get_status` lists it (times in unix milliseconds). */
interface PhoneView {
  id: string;
  label: string;
  paired_at_ms: number;
  moved_over_ms: number | null;
  last_seen_ms: number | null;
}

interface Status {
  pairing_urls: string[];
  phone_connected: boolean;
  /** The paired phones. */
  phones: PhoneView[];
  /** The old (0.5 and earlier) token still pairs phones, so Unpair all shows even with no phones. */
  legacy_live: boolean;
  /** The phone server starts when a phone is paired or being connected, not at launch. */
  phone_server: PhoneServer;
  mcp_url: string;
  stdio_command: string;
  launch_at_login: boolean;
  /** "Delete old captures after N days"; null is off. */
  cleanup_days: number | null;
  /** "Delete old captures" from the save folder; null keeps them. */
  saved_days?: number | null;
  /** "Show a card after each capture"; on when missing. */
  capture_card?: boolean;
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

const starts = (t: TFn): ["now" | "countdown" | "key", string][] => [
  ["now", t("settings-start-now")],
  ["countdown", t("settings-start-countdown")],
  ["key", t("settings-start-key")],
];

const countdowns = (t: TFn): [string, string][] =>
  ["3", "5", "10"].map((n) => [n, t("settings-countdown-seconds", { seconds: n })]);

interface Screenshots {
  /** macOS 14 or later. */
  supported: boolean;
  permission: "granted" | "denied" | "unsupported";
  /** The accelerator, e.g. `CmdOrCtrl+Shift+1`. */
  shortcut: string;
  /** The saved shortcut couldn't be registered (another app holds it). */
  shortcut_error: string | null;
}



type DeliveryMode = "paste" | "folder";
type PermissionPane = "accessibility" | "notifications" | "network" | "screen_recording";
type KeyboardStatus = "granted" | "not_asked" | "refused";

const MASK = "••••••";
// The secret sits after `#p=` (older links had `?t=`): hidden until Show.
const maskToken = (url: string) => url.replace(/([#?&][pt]=)[^&#\s]*/, `$1${MASK}`);


const POLL_MS = 2000;
/** "Delete old captures" starts at this many days when switched on. */
const DEFAULT_CLEANUP_DAYS = 30;
const MAX_CLEANUP_DAYS = 365;

const SWITCH =
  "relative h-[22px] w-[38px] shrink-0 cursor-pointer appearance-none rounded-full bg-switch-off transition-colors checked:bg-ok after:absolute after:top-[2px] after:left-[2px] after:h-[18px] after:w-[18px] after:rounded-full after:bg-white after:shadow-[0_1px_2px_rgba(0,0,0,.25)] after:transition-transform checked:after:translate-x-4 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-cursor";

/** "after [N] days": a typed number is saved on Enter or when the field loses focus. */
function DaysField({ days, onSave }: { days: number; onSave: (d: number) => void }) {
  const t = useT();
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
      {rich(t("settings-cleanup-after", { count: Number(draft) || days }), {
        field: () => (
      <input
        type="number"
        inputMode="numeric"
        min={1}
        max={MAX_CLEANUP_DAYS}
        aria-label={t("settings-cleanup-days-label")}
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
        className="h-6 w-12 rounded-md bg-card px-1.5 text-center text-ink shadow-[0_0_0_0.5px_var(--color-edge-strong)] focus-visible:outline-2 focus-visible:outline-cursor"
      />
        ),
      })}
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
  const t = useT();
  const [copied, setCopied] = useState(false);
  return (
    <span className="flex items-center gap-2">
      {copied && <span className="text-xs text-ok">{t("settings-copied")}</span>}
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

function ConfigBlock({ title, button, text }: { title: string; button: string; text: string }) {
  return (
    <div className="px-3.5 py-2.5">
      <div className="flex items-center justify-between gap-3">
        <span>{title}</span>
        <CopyButton label={button} text={text} />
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
const appearances = (t: TFn): [Appearance, string][] => [
  ["system", t("settings-appearance-system")],
  ["light", t("settings-appearance-light")],
  ["dark", t("settings-appearance-dark")],
];

export default function App() {
  const t = useT();
  const { locale } = useTranslator();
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
      if (mine === seq.current) setError(t("settings-error-read-status", { error: String(e) }));
    } finally {
      if (mine === seq.current) inFlight.current = false;
    }
  }, [t]);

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

  // A failed secret write still removed the phone, so the list refreshes either way.
  const removePhone = async (id: string) => {
    setActionError(null);
    try {
      await invoke("remove_phone", { id });
    } catch (e) {
      setActionError(String(e));
    }
    await refresh(true);
  };

  // A failed start shows as the phone server's "failed" state on the refresh, so don't also show the error.
  const startPhoneServer = async () => {
    try {
      await invoke("start_phone_server");
    } catch {
      // reported by the status below
    }
    await refresh(true);
  };

  if (!status) {
    return <main className="min-h-screen p-6 text-[13px]">{error ?? t("settings-loading")}</main>;
  }

  const phoneDetail = (p: PhoneView) =>
    [
      t("settings-phone-paired", { date: shortDate(p.paired_at_ms, locale) }),
      p.moved_over_ms != null && t("settings-phone-moved-over", { date: shortDate(p.moved_over_ms, locale) }),
      p.last_seen_ms != null && t("settings-phone-seen", { when: seenAgo(p.last_seen_ms, Date.now(), locale) }),
    ]
      .filter(Boolean)
      .join(" · ");

  const urlsKey = status.pairing_urls.join("\n");
  const revealed = revealedKey === urlsKey;
  const { accessibility, notifications } = status.permissions;
  const windows = status.platform === "windows";
  const mac = !status.platform || status.platform === "mac";
  const pc: Computer = mac ? "mac" : "pc";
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
  const captureCard = status.capture_card ?? true;
  const setCaptureCard = (on: boolean) => act(() => invoke("set_capture_card", { on }));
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
  const keyboardButton = keyboard === "refused" ? t("settings-ask-again") : t("settings-allow");
  const warnings: { which: PermissionPane; text: string; button?: string }[] = [];
  if (windows && status.network_public && status.phone_server.state === "on") {
    warnings.push({
      which: "network",
      text: t("settings-warn-network-public"),
    });
  }
  if (keyboard && keyboard !== "granted" && mode === "paste") {
    warnings.push({
      which: "accessibility",
      text: t("settings-warn-keyboard-off"),
      button: keyboardButton,
    });
  }
  if (mac && !accessibility && mode === "paste") {
    warnings.push({ which: "accessibility", text: t("settings-warn-accessibility-off") });
  }
  if (mac && shots?.supported && !screenRecordingOk) {
    warnings.push({ which: "screen_recording", text: t("settings-warn-screen-recording-off") });
  }
  // Only an explicit Denied warns: the notification plugin never asks for authorization,
  // so NotDetermined can last forever while notifications still show.
  if (notifications === "denied") {
    warnings.push({
      which: "notifications",
      text: t("settings-warn-notifications-off"),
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
        {!ok && <MacButton onClick={() => openSettings(which)}>{t("settings-open-settings")}</MacButton>}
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
          {status.phone_connected ? t("settings-phone-connected") : t("settings-no-phone-connected")}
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

      <Group title={t("settings-group-update")}>
        <Row>
          {!status.update.available ? (
            <>
              <div className="flex-1">
                {t("settings-version", { version: status.update.current })}
                <div className="mt-0.5 text-xs text-muted">
                  {status.update.checking ? (
                    t("settings-checking")
                  ) : status.update.check_failed ? (
                    <span className="text-danger">{t("settings-check-failed")}</span>
                  ) : (
                    t("settings-update-schedule", {
                      checked: checkedAgo(status.update.checked_at ?? null, Date.now() / 1000, t),
                    })
                  )}
                </div>
              </div>
              <MacButton onClick={checkForUpdates}>{t("settings-check-now")}</MacButton>
            </>
          ) : status.update.downloading ? (
            <span className="text-muted">{t("settings-downloading-update")}</span>
          ) : (
            <>
              <div className="flex-1">
                {t("settings-update-available", { version: status.update.available })}
                <div className="mt-0.5 text-xs text-muted">
                  {status.update.self_update === false
                    ? t("settings-update-opens-download-page")
                    : t("settings-update-restarts")}
                </div>
              </div>
              <MacButton primary onClick={installUpdate}>
                {status.update.self_update === false
                  ? t("settings-update-get", { version: status.update.available })
                  : t("settings-update-to", { version: status.update.available })}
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
                  {w.button ?? t("settings-open-settings")}
                </MacButton>
              </Row>
            ))}
          </Group>
        </div>
      )}

      {status.tray_missing && (
        <p className="mb-5 text-xs text-muted">
          {t("settings-tray-missing")}
        </p>
      )}

      <Group title={t("settings-group-phone")}>
        {status.phone_server.state === "off" ? (
          <Row>
            <div className="flex-1">
              <div>{t("settings-phone-off", { computer: pc })}</div>
              {windows && <div className="mt-0.5 text-xs text-muted">{t("settings-phone-firewall")}</div>}
            </div>
            <MacButton onClick={startPhoneServer}>{t("settings-connect-phone")}</MacButton>
          </Row>
        ) : status.phone_server.state === "failed" ? (
          <Row>
            <span className="flex-1 text-danger">{status.phone_server.message}</span>
            <MacButton onClick={startPhoneServer}>{t("settings-try-again")}</MacButton>
          </Row>
        ) : status.pairing_urls.length > 0 ? (
          <div className="flex items-center gap-[18px] p-4">
            <PairingQr url={status.pairing_urls[0]} />
            <div className="min-w-0">
              <p className="leading-[1.45]">
                <b className="font-semibold">{scanHint(status.phone_seen, t).title}</b>
                <br />
                <span className="text-muted">{scanHint(status.phone_seen, t).detail}</span>
              </p>
              <div className="mt-2 mb-2.5 space-y-0.5">
                {status.pairing_urls.map((u) => (
                  <p key={u} className="font-mono text-xs break-all text-muted">
                    {revealed ? u : maskToken(u)}
                  </p>
                ))}
              </div>
              <div className="flex gap-2">
                <MacButton onClick={() => act(() => navigator.clipboard.writeText(status.pairing_urls[0]))}>{t("settings-copy-link")}</MacButton>
                <MacButton onClick={() => setRevealedKey(revealed ? null : urlsKey)}>{revealed ? t("settings-hide") : t("settings-show")}</MacButton>
              </div>
            </div>
          </div>
        ) : (
          <Row>
            <span>{t("settings-no-network", { computer: pc })}</span>
          </Row>
        )}
        {status.phones.length > 0 && (
          <>
            <div className="px-3.5 pt-2.5 pb-1 text-xs font-semibold text-muted">{t("settings-phones")}</div>
            {status.phones.map((p) => (
              <div key={p.id} data-phone className="flex min-h-11 items-center justify-between gap-3 px-3.5 py-2">
                <div className="min-w-0 flex-1">
                  <div className="truncate">{p.label}</div>
                  <div className="mt-0.5 text-xs text-muted">{phoneDetail(p)}</div>
                </div>
                <MacButton aria-label={t("settings-phone-remove-label", { label: p.label })} onClick={() => removePhone(p.id)}>{t("settings-phone-remove")}</MacButton>
              </div>
            ))}
          </>
        )}
        {(status.phones.length > 0 || status.legacy_live) && (
          <>
            {confirming ? (
              <div className="space-y-2.5 px-3.5 py-3">
                <p>{t("settings-unpair-confirm")}</p>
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
                    {t("settings-confirm")}
                  </button>
                  <MacButton onClick={() => setConfirming(false)}>{t("settings-cancel")}</MacButton>
                </div>
              </div>
            ) : (
              <div className="flex items-center justify-between gap-3 px-3.5 py-2">
                <span className="text-xs text-muted">{status.phones.length > 0 && t("settings-remove-note")}</span>
                <button type="button" className="shrink-0 text-danger" onClick={() => setConfirming(true)}>
                  {t("settings-unpair-all")}
                </button>
              </div>
            )}
          </>
        )}
        <Row>
          <div className="flex-1">
            <label htmlFor="phone-name" className="cursor-pointer">
              {t("settings-name-on-phone")}
            </label>
            <div className="mt-0.5 text-xs text-muted">
              {t("settings-name-on-phone-detail", { computer: pc })}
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
              {t("settings-paste-at-cursor")}
            </label>
            <div className="mt-0.5 text-xs text-muted">
              {windows && mode === "paste" ? t("settings-paste-at-cursor-detail-windows") : t("settings-paste-at-cursor-detail")}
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
        <Row>
          <div className="flex-1">
            <label htmlFor="capture-card" className="cursor-pointer">
              {t("settings-capture-card")}
            </label>
            <div className="mt-0.5 text-xs text-muted">
              {t("settings-capture-card-detail")}
            </div>
          </div>
          <input
            id="capture-card"
            type="checkbox"
            role="switch"
            checked={captureCard}
            onChange={(e) => setCaptureCard(e.target.checked)}
            className={SWITCH}
          />
        </Row>
      </Group>

      <Group title={t("settings-group-saving")}>
        <Row>
          <div className="flex-1">
            {t("settings-save-folder")}
            <div className="mt-0.5 text-xs text-muted">
              {t("settings-save-folder-detail")}
            </div>
          </div>
          <span className="flex shrink-0 items-center gap-2.5">
            <span className="text-muted">{folderName ?? t("settings-downloads")}</span>
            <MacButton onClick={showFolder}>{mac ? t("settings-show-in-finder") : windows ? t("settings-show-in-explorer") : t("settings-show-in-file-manager")}</MacButton>
            <MacButton onClick={chooseFolder}>{t("settings-change-folder")}</MacButton>
          </span>
        </Row>
        <Row>
          <div className="flex-1">
            <label htmlFor="cleanup" className="cursor-pointer">
              {t("settings-cleanup")}
            </label>
            <div className="mt-0.5 text-xs text-muted">
              {t("settings-cleanup-detail")}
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
        <Group title={t("settings-group-screenshots")}>
          {shots.supported ? (
            <>
              <Row>
                <div className="flex-1">
                  {t("settings-shortcut")}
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
                {mac ? t("settings-screenshots-need-macos-14") : t("settings-screenshots-need-desktop")}
              </span>
            </Row>
          )}
        </Group>
      )}

      {rec && (
        <Group title={t("settings-group-recordings")}>
          {rec.supported ? (
            <>
              <Row>
                <div className="flex-1">
                  {t("settings-shortcut")}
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
                <span>{t("settings-format")}</span>
                <Segmented
                  label={t("settings-format")}
                  name="recording-format"
                  options={recordingFormats(rec.video_label)}
                  value={rec.config.format}
                  onChange={setRecordingFormat}
                />
              </Row>
              <Row>
                <div>
                  {t("settings-start-recording")}
                  <div className="mt-0.5 text-xs text-muted">{t("settings-start-recording-detail")}</div>
                </div>
                <Segmented
                  label={t("settings-start-recording")}
                  name="recording-start"
                  options={starts(t)}
                  value={rec.config.start}
                  onChange={setRecordingStart}
                />
              </Row>
              {rec.config.start === "countdown" && (
                <Row>
                  <span>{t("settings-count-down-from")}</span>
                  <Segmented
                    label={t("settings-count-down-from")}
                    name="recording-countdown"
                    options={countdowns(t)}
                    value={String(rec.config.countdown_s)}
                    onChange={(v) => setRecordingCountdown(Number(v))}
                  />
                </Row>
              )}
              <Row>
                <div>
                  {t("settings-computer-audio")}
                  <div className="mt-0.5 text-xs text-muted">{t("settings-computer-audio-detail")}</div>
                </div>
                <input
                  type="checkbox"
                  role="switch"
                  aria-label={t("settings-computer-audio")}
                  checked={rec.config.computer_audio}
                  onChange={(e) => setRecordingAudio(e.target.checked)}
                  className={SWITCH}
                />
              </Row>
              <Row>
                <div>
                  {t("settings-microphone")}
                  {rec.mic_permission === "denied" && rec.config.mic_device !== null && (
                    <div className="mt-0.5 text-xs text-danger">
                      {t("settings-microphone-denied")}
                    </div>
                  )}
                </div>
                <select
                  aria-label={t("settings-microphone")}
                  value={rec.config.mic_device ?? ""}
                  onChange={(e) => setRecordingMic(e.target.value === "" ? null : e.target.value)}
                  className="h-[26px] max-w-[220px] cursor-pointer truncate rounded-[6px] bg-field px-2 text-[12.5px] focus-visible:outline-2 focus-visible:outline-cursor"
                >
                  <option value="">{t("settings-off")}</option>
                  {rec.config.mic_device !== null && !rec.mic_devices.some((d) => d.id === rec.config.mic_device) && (
                    <option value={rec.config.mic_device}>
                      {rec.config.mic_device === "default" ? t("settings-default-microphone") : rec.config.mic_device}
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
                  {t("settings-show-clicks")}
                  <div className="mt-0.5 text-xs text-muted">
                    {t("settings-show-clicks-detail")}
                  </div>
                </div>
                <input
                  type="checkbox"
                  role="switch"
                  aria-label={t("settings-show-clicks")}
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
                    ? t("settings-recordings-need-windows")
                    : mac
                      ? t("settings-recordings-need-macos-15")
                      : t("settings-recordings-need-linux")}
              </span>
            </Row>
          )}
        </Group>
      )}

      <Group title={t("settings-group-agents")}>
        <Row>
          <div>
            {t("settings-claude-code")}
            <div className="mt-0.5 text-xs text-muted">{t("settings-claude-code-detail")}</div>
          </div>
          <CopyButton label={t("settings-copy-command")} text={addCommand} />
        </Row>
        <details className="group">
          <summary className="flex min-h-11 cursor-pointer list-none items-center justify-between px-3.5 py-2 [&::-webkit-details-marker]:hidden">
            <span>{t("settings-other-apps")}</span>
            <span className="text-faint">
              <span className="group-open:hidden">{t("settings-show-config")}</span>
              <span className="hidden group-open:inline">{t("settings-hide-config")}</span>
            </span>
          </summary>
          <div className="border-t-[0.5px] border-line">
            <ConfigBlock title={t("settings-http-config")} button={t("settings-copy-http-config")} text={httpConfig} />
            <ConfigBlock title={t("settings-stdio-config")} button={t("settings-copy-stdio-config")} text={stdioConfig} />
            <p className="px-3.5 pb-3 text-xs text-muted">
              {t("settings-stdio-detail")}
            </p>
          </div>
        </details>
      </Group>

      {/* Windows has no Accessibility permission, and toasts need no permission up front. Linux X11
          needs none either; Wayland asks for Keyboard access. */}
      {keyboard && (
        <Group title={t("settings-group-permissions")}>
          <Row>
            <div>
              {t("settings-keyboard-access")}
              {keyboard === "refused" && (
                <div className="mt-0.5 text-xs text-muted">
                  {t("settings-keyboard-refused")}
                </div>
              )}
            </div>
            <span className="flex items-center gap-3">
              <span className="flex items-center gap-1.5">
                <Dot color={keyboard === "granted" ? "bg-ok" : "bg-danger"} />
                {keyboard === "granted" ? t("settings-allowed") : t("settings-not-allowed")}
              </span>
              {keyboard !== "granted" && (
                <MacButton onClick={() => openSettings("accessibility")}>{keyboardButton}</MacButton>
              )}
            </span>
          </Row>
        </Group>
      )}
      {mac && (
        <Group title={t("settings-group-permissions")}>
          {permission(
            t("settings-accessibility"),
            accessibility,
            accessibility ? t("settings-allowed") : t("settings-off"),
            "accessibility",
            accessibility ? undefined : t("settings-accessibility-after-update"),
          )}
          {permission(
            t("settings-notifications"),
            notificationsOk,
            notificationsOk ? t("settings-allowed") : notifications === "denied" ? t("settings-off") : t("settings-not-asked"),
            "notifications",
          )}
          {shots?.supported &&
            permission(
              t("settings-screen-recording"),
              screenRecordingOk,
              screenRecordingOk ? t("settings-allowed") : t("settings-off"),
              "screen_recording",
            )}
          {rec?.supported && (
            <Row>
              <div>
                {t("settings-microphone")}
                {rec.mic_permission === "not_asked" && (
                  <div className="mt-0.5 text-xs text-muted">{t("settings-microphone-not-asked")}</div>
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
                    {rec.mic_permission === "allowed"
                      ? t("settings-allowed")
                      : rec.mic_permission === "denied"
                        ? t("settings-off")
                        : t("settings-not-asked")}
                  </span>
                </span>
                {rec.mic_permission === "denied" && (
                  <MacButton onClick={() => act(() => invoke("recording_open_mic_settings"))}>{t("settings-open-settings")}</MacButton>
                )}
              </span>
            </Row>
          )}
        </Group>
      )}

      <Group title={t("settings-group-general")}>
        <Row>
          <div>
            {t("settings-appearance")}
            <div className="mt-0.5 text-xs text-muted">{t("settings-appearance-detail")}</div>
          </div>
          <Segmented
            label={t("settings-appearance")}
            name="appearance"
            options={appearances(t)}
            value={appearance}
            onChange={setAppearance}
          />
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
                  name: language.available.find((l) => l.tag === language.system)?.name ?? language.system,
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
            {t("settings-open-at-login")}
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

      <footer className="mt-2 text-center text-xs text-muted">
        <span>{t("settings-footer-version", { version: status.update.current })}</span>
        {" · "}
        <button type="button" className="underline underline-offset-2 hover:text-ink" onClick={reportIssue}>
          {t("settings-report-issue")}
        </button>
        {" · "}
        <button type="button" className="underline underline-offset-2 hover:text-ink" onClick={requestFeature}>
          {t("settings-request-feature")}
        </button>
      </footer>
    </main>
  );
}
