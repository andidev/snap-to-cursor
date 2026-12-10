import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { isPc } from "../screenshot/platform";
import { DARK, DARK_BTN, ESC_WINDOW_MS, I, MicLevel, fmtTime, takeKey, useRecordingState, type Ask } from "./state";

type Question = "discard" | "restart" | "back";

function questionOf(ask: Ask): Question | null {
  return ask === "confirm_discard"
    ? "discard"
    : ask === "confirm_restart"
      ? "restart"
      : ask === "confirm_back"
        ? "back"
        : null;
}

/** The question's words and its yes. */
const ASKED: Record<Question, { text: (time: string) => string; yes: string }> = {
  discard: { text: (t) => `Discard ${t}?`, yes: "Discard" },
  restart: { text: (t) => `Restart ${t}?`, yes: "Restart" },
  back: { text: (t) => `Throw away ${t}?`, yes: "Go back" },
};

/**
 * The floating control while recording (its own 320×52 window, never in the recording, and
 * draggable; on Linux a window over the work area, with the pill where Rust puts it, outside the
 * recorded area): stop with the time, mute the mic, pause, restart, discard. Discard and Restart ask once, inline,
 * when Rust says the take is long enough to matter.
 */
export default function RecPill() {
  const s = useRecordingState();
  const [asking, setAsking] = useState<Question | null>(null);
  const phase = s?.phase;
  const live = phase === "recording" || phase === "paused";

  useEffect(() => {
    const un = listen<Ask>("recording://ask", (e) => setAsking(questionOf(e.payload)));
    return () => void un.then((f) => f());
  }, []);
  // The question goes with the recording.
  useEffect(() => {
    if (!live) setAsking(null);
  }, [live]);

  if (!s || !live) return null;
  const paused = phase === "paused";
  const time = fmtTime(s.elapsed_ms);
  const ask = (cmd: "recording_discard" | "recording_restart") => {
    invoke<Ask>(cmd)
      .then((a) => setAsking(questionOf(a)))
      .catch(() => {});
  };
  const run = (cmd: string) => void invoke(cmd).catch(() => {});
  const pc = isPc();
  const tip = (name: string, k: Parameters<typeof takeKey>[0]) => `${name} (${takeKey(k, pc)})`;
  // A take's first seconds: Esc alone goes back to the area (Rust holds Esc that long).
  const escGoesBack = phase === "recording" && s.elapsed_ms < ESC_WINDOW_MS;
  // Linux: the window covers the work area and Rust says where the pill goes (outside the
  // recorded area); it doesn't drag there. Elsewhere the window is the pill's own, and drags.
  const at = s.pill ?? null;
  const drag = at ? undefined : true;

  return (
    <div
      data-testid="recpill"
      data-tauri-drag-region={drag}
      className={`fixed flex items-center justify-center select-none ${at ? "" : "inset-0"}`}
      style={at ? { left: at.x, top: at.y, width: at.w, height: at.h } : undefined}
    >
      <div data-tauri-drag-region={drag} className={DARK}>
        {asking ? (
          <>
            <span className="pointer-events-none flex h-[26px] items-center px-[7px] font-semibold tabular-nums">
              {ASKED[asking].text(time)}
            </span>
            <button
              type="button"
              aria-label={ASKED[asking].yes}
              className={`${DARK_BTN} !bg-danger px-2.5 font-semibold hover:!bg-[#c02418]`}
              onClick={() => {
                setAsking(null);
                run("recording_confirm");
              }}
            >
              {I.check}
              {ASKED[asking].yes}
            </button>
            <button type="button" className={DARK_BTN} onClick={() => setAsking(null)}>
              Keep recording
            </button>
          </>
        ) : (
          <>
            <button type="button" aria-label="Stop" title="Stop" className={DARK_BTN} onClick={() => run("recording_stop")}>
              <span className="h-2.5 w-2.5 rounded-[2px] bg-[#ff453a]" />
              <span
                data-tauri-drag-region={drag}
                className={`min-w-[34px] text-left font-semibold tabular-nums ${paused ? "animate-pulse" : ""}`}
              >
                {time}
              </span>
            </button>
            {escGoesBack && (
              <span data-testid="esc-note" className="pointer-events-none flex h-[26px] items-center whitespace-nowrap px-[5px] text-white/70">
                Esc goes back
              </span>
            )}
            {s.disk_warning && (
              <span
                title="Low disk space: the recording stops on its own below 500 MB"
                className="flex h-[26px] items-center px-[7px] text-[#ffb4ab]"
              >
                Low disk
              </span>
            )}
            {s.mic && (
              // Mute while recording: the live level fills the icon until it is muted.
              <button
                type="button"
                aria-label={s.mic_muted ? "Unmute microphone" : "Mute microphone"}
                aria-pressed={!!s.mic_muted}
                title={tip(s.mic_muted ? "Microphone muted, click to unmute" : "Recording the microphone, click to mute", "mic")}
                className={`${DARK_BTN} ${s.mic_muted ? "!text-[#ffb4ab]" : ""}`}
                onClick={() => run("recording_toggle_mic_mute")}
              >
                {s.mic_muted ? I.micOff : <MicLevel />}
              </button>
            )}
            {s.computer_audio && (
              <span title="Recording computer audio" className="flex h-[26px] min-w-[26px] items-center justify-center text-white/60">
                {I.speaker}
              </span>
            )}
            <span data-tauri-drag-region={drag} className="mx-0.5 h-4 w-px bg-white/20" />
            <button
              type="button"
              aria-label={paused ? "Resume" : "Pause"}
              title={tip(paused ? "Resume" : "Pause", "pause")}
              className={DARK_BTN}
              onClick={() => run(paused ? "recording_resume" : "recording_pause")}
            >
              {paused ? I.play : I.pause}
            </button>
            <button type="button" aria-label="Restart" title={tip("Restart", "restart")} className={DARK_BTN} onClick={() => ask("recording_restart")}>
              {I.restart}
            </button>
            <button type="button" aria-label="Discard" title={tip("Discard", "discard")} className={DARK_BTN} onClick={() => ask("recording_discard")}>
              {I.trash}
            </button>
          </>
        )}
      </div>
    </div>
  );
}
