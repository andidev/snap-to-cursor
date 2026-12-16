import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { isPc } from "../screenshot/platform";
import { shortcutSymbols } from "../screenshot/shortcut";
import { DARK, DARK_BTN, ESC_WINDOW_MS, I, START_HINT_MS, MicLevel, fmtTime, takeKey, useRecordingState, type Ask } from "./state";
import { rich, type TFn } from "@snaptocursor/i18n";
import { useT } from "../i18n";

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
function asked(q: Question, time: string, t: TFn): { text: string; yes: string } {
  if (q === "discard") return { text: t("rec-ask-discard", { time }), yes: t("rec-discard") };
  if (q === "restart") return { text: t("rec-ask-restart", { time }), yes: t("rec-restart") };
  return { text: t("rec-ask-back", { time }), yes: t("rec-go-back") };
}

/**
 * The floating control while recording (its own 320×52 window, never in the recording, and
 * draggable; on Linux a window over the work area, with the pill where Rust puts it, outside the
 * recorded area): stop with the time, mute the mic, pause, restart, discard. Discard and Restart ask once, inline,
 * when Rust says the take is long enough to matter.
 */
/** Room the window keeps for a tip (Rust's `PILL_TIP_ROOM`). */
const TIP_ROOM = 34;
/**
 * The pill's tooltips, shown at once on hover. macOS shows none of its own for an app that
 * isn't active, and the pill's app never is while recording, so the page draws them, in the
 * room Rust keeps in the window (`pill_tip`): the window never changes size for one.
 */
type Tip = { text: string; keys: string | null };

/**
 * What the pointer over `el` shows: its button's tip; over the pill between buttons (a gap,
 * the divider, the time) the tip already up, so moving across doesn't flicker; else none.
 */
function tipAt(el: Element | null | undefined, was: Tip | null): Tip | null {
  const at = el?.closest("[data-tip]");
  if (at) return { text: at.getAttribute("data-tip") ?? "", keys: at.getAttribute("data-keys") };
  return el?.closest("[data-pill]") ? was : null;
}

function usePillTips() {
  const [tip, setTip] = useState<Tip | null>(null);
  const hover = (el: Element | null | undefined) =>
    setTip((was) => {
      const next = tipAt(el, was);
      return next?.text === was?.text && next?.keys === was?.keys ? was : next;
    });
  // macOS: Rust says where the pointer is over the pill (the page gets no hover of its own
  // there); elsewhere the page's own mouse events do it.
  useEffect(() => {
    const un = listen<[number, number] | null>("recording://pill-pointer", (e) => {
      hover(e.payload ? document.elementFromPoint(e.payload[0], e.payload[1]) : null);
    });
    return () => void un.then((f) => f());
  }, []);
  return { tip, hover };
}

/**
 * Muted as pressed, before the app says so: switching a source in the take's file takes the
 * app a moment, and the icon shouldn't wait for it. Each press holds its guess until its
 * command ends; by then the app's state says how it went (back as it was when it failed).
 */
type Guess = { mic?: boolean; computer?: boolean };

function useMuteGuess() {
  const [guess, setGuess] = useState<Guess>({});
  const press = (which: keyof Guess, muted: boolean, cmd: string) => {
    setGuess((g) => ({ ...g, [which]: muted }));
    void invoke(cmd)
      .catch(() => {})
      .finally(() => setGuess((g) => (g[which] === muted ? { ...g, [which]: undefined } : g)));
  };
  return { guess, press };
}

/**
 * True from a stop until the editor opens: finishing the take's file takes a moment. Set by
 * this pill's Stop at once, and by the app for any other stop (the shortcut, the tray, a lost
 * source). A stop always ends the take, so it holds until the take is no longer live: the app
 * says the file is closed a moment before the pill hears the take has ended, and showing the
 * take's buttons in between looks like the take came back.
 */
function useStopping(live: boolean) {
  const [stopping, setStopping] = useState(false);
  useEffect(() => {
    const un = listen<boolean>("recording://stopping", (e) => e.payload && setStopping(true));
    return () => void un.then((f) => f());
  }, []);
  useEffect(() => {
    if (!live) setStopping(false);
  }, [live]);
  return [stopping, setStopping] as const;
}

/** How far a press moves before it is a drag, not a click, in points. */
const DRAG_SLOP = 4;

/**
 * The recorded time to show: the app's `elapsed_ms`, counted on here between its updates (a
 * few a second, and late when it is busy), so each second turns on time. An update a little
 * behind the count (it was on its way) doesn't step it back; a restart does.
 */
function useElapsed(s: { elapsed_ms: number } | null, running: boolean): number {
  const base = useRef({ ms: 0, at: 0, running: false, from: null as object | null });
  const now = Date.now();
  const b = base.current;
  const counted = b.ms + (b.running ? now - b.at : 0);
  if (s && s !== b.from) {
    const behind = counted - s.elapsed_ms;
    const keep = b.running && running && behind > 0 && behind < 1000;
    base.current = { ms: keep ? counted : s.elapsed_ms, at: now, running, from: s };
  }
  const c = base.current;
  const ms = c.ms + (c.running ? now - c.at : 0);
  // Renders again on the next whole second while running.
  const [, setTick] = useState(0);
  useEffect(() => {
    if (!running) return;
    const id = setTimeout(() => setTick((n) => n + 1), 1000 - (ms % 1000));
    return () => clearTimeout(id);
  });
  return ms;
}

/**
 * Press anywhere on the pill and move: it follows (Rust moves its window, and on release keeps
 * it on the display and saves the spot for the next takes there). A press that doesn't move
 * stays a click. Not on Linux, where the pill stays outside the recorded area.
 */
function usePillDrag(on: boolean, onStart: () => void) {
  const moved = useRef(false);
  const onMouseDown = (e: React.MouseEvent) => {
    if (!on || e.button !== 0) return;
    const [x0, y0] = [e.screenX, e.screenY];
    let dragging = false;
    moved.current = false;
    const step = (name: "start" | "move" | "end", ev: MouseEvent) =>
      void invoke("recording_pill_drag", { step: name, dx: ev.screenX - x0, dy: ev.screenY - y0 }).catch(() => {});
    const move = (ev: MouseEvent) => {
      if (!dragging && Math.hypot(ev.screenX - x0, ev.screenY - y0) < DRAG_SLOP) return;
      if (!dragging) {
        dragging = true;
        moved.current = true;
        onStart();
        step("start", ev);
      }
      step("move", ev);
    };
    const up = (ev: MouseEvent) => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
      if (dragging) step("end", ev);
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
  };
  // A drag that ends on a button doesn't click it.
  const onClickCapture = (e: React.MouseEvent) => {
    if (!moved.current) return;
    moved.current = false;
    e.stopPropagation();
    e.preventDefault();
  };
  return { onMouseDown, onClickCapture };
}

export default function RecPill() {
  const t = useT();
  const s = useRecordingState();
  const [asking, setAsking] = useState<Question | null>(null);
  const phase = s?.phase;
  const live = phase === "recording" || phase === "paused";

  useEffect(() => {
    const un = listen<Ask>("recording://ask", (e) => setAsking(questionOf(e.payload)));
    return () => void un.then((f) => f());
  }, []);
  const elapsed = useElapsed(s, phase === "recording");
  const tips = usePillTips();
  const drag = usePillDrag(!s?.pill, () => tips.hover(null));
  const { guess, press } = useMuteGuess();
  const [stopping, setStopping] = useStopping(live);
  // The question goes with the recording.
  useEffect(() => {
    if (!live) setAsking(null);
  }, [live]);
  // A tip goes when its button does: the take ends, a question or Saving takes the pill.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => tips.hover(null), [live, asking, stopping]);

  if (!s || !live) return null;
  const onOver = (e: React.MouseEvent) => {
    tips.hover(e.target as Element);
  };
  const paused = phase === "paused";
  const time = fmtTime(elapsed);
  const ask = (cmd: "recording_discard" | "recording_restart") => {
    invoke<Ask>(cmd)
      .then((a) => setAsking(questionOf(a)))
      .catch(() => {});
  };
  const run = (cmd: string) => void invoke(cmd).catch(() => {});
  const stop = () => {
    setStopping(true);
    setAsking(null);
    // Refused (the take goes on): its buttons come back.
    void invoke("recording_stop").catch(() => setStopping(false));
  };
  const micMuted = guess.mic ?? !!s.mic_muted;
  const computerMuted = guess.computer ?? !!s.computer_audio_muted;
  const pc = isPc();
  const tip = (name: string, k: Parameters<typeof takeKey>[0]) => ({ "data-tip": name, "data-keys": takeKey(k, pc) });
  // A take's first seconds: Esc alone goes back to the area (Rust holds Esc that long). It says
  // so in the tip's place, unless the pointer is on a button: that button's tip wins.
  // The audio note (a source that failed to turn on) comes before both; all of them only when no
  // hover tip is up. The Esc note and the start hint (a source is off) come one after the other:
  // every take opens Rust's Esc window, so the Esc note has the first seconds and the hint the
  // seconds after.
  const noTip = !asking && !stopping && !tips.tip;
  const audioNote = noTip && s.audio_note
    ? s.audio_note === "mic_failed"
      ? t("rec-mic-failed")
      : s.audio_note === "computer_failed"
        ? t("rec-computer-audio-failed")
        : t("rec-mic-denied-tip", { platform: pc ? "pc" : "mac" })
    : null;
  const escGoesBack = phase === "recording" && s.elapsed_ms < ESC_WINDOW_MS && noTip && !audioNote;
  const hintTime = s.elapsed_ms >= ESC_WINDOW_MS && s.elapsed_ms < ESC_WINDOW_MS + START_HINT_MS;
  const startHint =
    noTip && !audioNote && phase === "recording" && hintTime && (!s.mic || !s.computer_audio)
      ? !s.mic && !s.computer_audio
        ? t("rec-start-hint-both")
        : s.mic
          ? t("rec-start-hint-computer-audio")
          : t("rec-start-hint-mic")
      : null;
  // Linux: the window covers the work area and Rust says where the pill goes (outside the
  // recorded area); it doesn't drag there. Elsewhere the window is the pill's own, and drags.
  const at = s.pill ?? null;
  // Linux draws the tip above the pill in its work-area window.
  const side = at ? "above" : (s.pill_tip ?? null);

  return (
    <div
      data-testid="recpill"
     
      className={`fixed flex items-center justify-center select-none ${at ? "" : "inset-0"}`}
      // The window keeps room for the tip on one side; the pill sits in the rest.
      style={
        at
          ? { left: at.x, top: at.y, width: at.w, height: at.h }
          : { paddingTop: side === "above" ? TIP_ROOM : 0, paddingBottom: side === "below" ? TIP_ROOM : 0 }
      }
      onMouseOver={onOver}
      onMouseDown={drag.onMouseDown}
      onClickCapture={drag.onClickCapture}
      onMouseLeave={() => tips.hover(null)}
    >
      <div data-pill className={`relative ${DARK}`}>
        {side && (tips.tip || audioNote || startHint || escGoesBack) && (
          <span
            role="tooltip"
            data-testid={tips.tip ? undefined : audioNote ? "audio-note" : startHint ? "start-hint" : "esc-note"}
            className={`pointer-events-none absolute left-1/2 flex -translate-x-1/2 items-center whitespace-nowrap rounded-md bg-hud px-2 py-1 text-[11.5px] text-white shadow-[0_4px_12px_rgba(0,0,0,0.25)] ${
              side === "above" ? "bottom-[calc(100%+6px)]" : "top-[calc(100%+6px)]"
            }`}
          >
            {tips.tip ? (
              <>
                {tips.tip.text}
                {tips.tip.keys && <kbd className="ml-1.5 inline-flex h-[16px] min-w-[16px] items-center justify-center rounded-[4px] bg-white/15 px-1 font-sans text-[10px] font-semibold leading-none text-white/80">{tips.tip.keys}</kbd>}
              </>
            ) : audioNote || startHint ? (
              (audioNote ?? startHint)
            ) : (
              <>
                {rich(t("rec-esc-goes-back"), {
                  key: (c) => (
                    <kbd className="mr-1 inline-flex h-[16px] min-w-[16px] items-center justify-center rounded-[4px] bg-white/15 px-1 font-sans text-[10px] font-semibold leading-none text-white/80">
                      {c}
                    </kbd>
                  ),
                })}
              </>
            )}
          </span>
        )}
        {stopping ? (
          <span
            data-testid="saving"
            role="status"
            className="pointer-events-none flex h-[26px] items-center gap-2 px-[9px] font-semibold"
          >
            <span className="h-3 w-3 animate-spin rounded-full border-2 border-white/30 border-t-white" />
            {t("rec-saving")}
          </span>
        ) : asking ? (
          <>
            <span className="pointer-events-none flex h-[26px] items-center px-[7px] font-semibold tabular-nums">
              {asked(asking, time, t).text}
            </span>
            <button
              type="button"
              aria-label={asked(asking, time, t).yes}
              className={`${DARK_BTN} !bg-danger px-2.5 font-semibold hover:!bg-[#c02418]`}
              onClick={() => {
                setAsking(null);
                run("recording_confirm");
              }}
            >
              {I.check}
              {asked(asking, time, t).yes}
            </button>
            <button type="button" className={DARK_BTN} onClick={() => setAsking(null)}>
              {t("rec-keep-recording")}
            </button>
          </>
        ) : (
          <>
            <button type="button" aria-label={t("rec-stop")} data-tip={t("rec-stop")} data-keys={s.shortcut ? shortcutSymbols(s.shortcut) : undefined} className={DARK_BTN} onClick={stop}>
              <span className="h-2.5 w-2.5 rounded-[2px] bg-[#ff453a]" />
              <span
                data-testid="rec-time"
                className={`min-w-[34px] text-left font-semibold tabular-nums ${paused ? "animate-pulse" : ""}`}
              >
                {time}
              </span>
            </button>
            {s.disk_warning && (
              <span
                data-tip={t("rec-low-disk-hint")}
                className="flex h-[26px] items-center px-[7px] text-hud-warn"
              >
                {t("rec-low-disk")}
              </span>
            )}
            {/* Off (never on, didn't open, or lost): crossed out; a press turns it on. */}
            <button
              type="button"
              aria-label={!s.mic ? t("rec-mic-off") : micMuted ? t("rec-unmute") : t("rec-mute")}
              aria-pressed={!s.mic || micMuted}
              {...tip(!s.mic ? t("rec-mic-off") : micMuted ? t("rec-unmute") : t("rec-mute"), "mic")}
              className={`${DARK_BTN} ${!s.mic || micMuted ? "!text-hud-warn" : ""}`}
              onClick={() =>
                s.mic ? press("mic", !micMuted, "recording_toggle_mic_mute") : run("recording_toggle_mic_mute")
              }
            >
              {/* Mute while recording: the live level fills the icon until it is muted. */}
              {!s.mic || micMuted ? I.micOff : <MicLevel />}
            </button>
            <button
              type="button"
              aria-label={
                !s.computer_audio
                  ? t("rec-computer-audio-off")
                  : computerMuted
                    ? t("rec-unmute-computer-audio")
                    : t("rec-mute-computer-audio")
              }
              aria-pressed={!s.computer_audio || computerMuted}
              data-tip={
                !s.computer_audio
                  ? t("rec-computer-audio-off")
                  : computerMuted
                    ? t("rec-unmute-computer-audio")
                    : t("rec-mute-computer-audio")
              }
              className={`${DARK_BTN} ${!s.computer_audio || computerMuted ? "!text-hud-warn" : ""}`}
              onClick={() =>
                s.computer_audio
                  ? press("computer", !computerMuted, "recording_toggle_computer_audio_mute")
                  : run("recording_toggle_computer_audio_mute")
              }
            >
              {!s.computer_audio || computerMuted ? I.speakerOff : I.speaker}
            </button>
            <span className="mx-0.5 h-4 w-px bg-hud-sep" />
            <button
              type="button"
              aria-label={paused ? t("rec-resume") : t("rec-pause")}
              {...tip(paused ? t("rec-resume") : t("rec-pause"), "pause")}
              className={DARK_BTN}
              onClick={() => run(paused ? "recording_resume" : "recording_pause")}
            >
              {paused ? I.play : I.pause}
            </button>
            <button type="button" aria-label={t("rec-restart")} {...tip(t("rec-restart"), "restart")} className={DARK_BTN} onClick={() => ask("recording_restart")}>
              {I.restart}
            </button>
            <button type="button" aria-label={t("rec-discard")} {...tip(t("rec-discard"), "discard")} className={DARK_BTN} onClick={() => ask("recording_discard")}>
              {I.trash}
            </button>
          </>
        )}
      </div>
    </div>
  );
}
