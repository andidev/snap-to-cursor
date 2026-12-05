import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { DARK, DARK_BTN, I, fmtTime, useRecordingState, type Ask } from "./state";

type Question = "discard" | "restart";

function questionOf(ask: Ask): Question | null {
  return ask === "confirm_discard" ? "discard" : ask === "confirm_restart" ? "restart" : null;
}

/**
 * The floating control while recording (its own 320×52 window, never in the recording, and
 * draggable): stop with the time, pause, restart, discard. Discard and Restart ask once, inline,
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

  return (
    <div data-tauri-drag-region className="fixed inset-0 flex items-center justify-center select-none">
      <div data-tauri-drag-region className={DARK}>
        {asking ? (
          <>
            <span className="pointer-events-none flex h-[26px] items-center px-[7px] font-semibold tabular-nums">
              {`${asking === "discard" ? "Discard" : "Restart"} ${time}?`}
            </span>
            <button
              type="button"
              aria-label={asking === "discard" ? "Discard" : "Restart"}
              className={`${DARK_BTN} !bg-danger px-2.5 font-semibold hover:!bg-[#c02418]`}
              onClick={() => {
                setAsking(null);
                run("recording_confirm");
              }}
            >
              {I.check}
              {asking === "discard" ? "Discard" : "Restart"}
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
                data-tauri-drag-region
                className={`min-w-[34px] text-left font-semibold tabular-nums ${paused ? "animate-pulse" : ""}`}
              >
                {time}
              </span>
            </button>
            {s.disk_warning && (
              <span
                title="Low disk space: the recording stops on its own below 500 MB"
                className="flex h-[26px] items-center px-[7px] text-[#ffb4ab]"
              >
                Low disk
              </span>
            )}
            {s.mic && (
              <span title="Recording the microphone" className="flex h-[26px] min-w-[26px] items-center justify-center text-white/60">
                {I.mic}
              </span>
            )}
            {s.computer_audio && (
              <span title="Recording computer audio" className="flex h-[26px] min-w-[26px] items-center justify-center text-white/60">
                {I.speaker}
              </span>
            )}
            <span data-tauri-drag-region className="mx-0.5 h-4 w-px bg-white/20" />
            <button
              type="button"
              aria-label={paused ? "Resume" : "Pause"}
              title={paused ? "Resume" : "Pause"}
              className={DARK_BTN}
              onClick={() => run(paused ? "recording_resume" : "recording_pause")}
            >
              {paused ? I.play : I.pause}
            </button>
            <button type="button" aria-label="Restart" title="Restart" className={DARK_BTN} onClick={() => ask("recording_restart")}>
              {I.restart}
            </button>
            <button type="button" aria-label="Discard" title="Discard" className={DARK_BTN} onClick={() => ask("recording_discard")}>
              {I.trash}
            </button>
          </>
        )}
      </div>
    </div>
  );
}
