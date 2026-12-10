import { isWindowSource, localFrame, useRecordingState } from "./state";

/** Dashed outline just outside what is being recorded (click-through window; Rust shows it). */
export default function Outline() {
  const s = useRecordingState();
  const r = localFrame(s);
  if (!s || !r || (s.phase !== "recording" && s.phase !== "paused")) return null;
  const paused = s.phase === "paused";
  return (
    <div
      data-testid="outline"
      className="pointer-events-none fixed"
      style={{
        left: r.x,
        top: r.y,
        width: r.w,
        height: r.h,
        outline: "1.5px dashed",
        outlineColor: paused ? "#8a8f98" : "#d92d20",
        outlineOffset: 3,
        boxShadow: "0 0 0 3px rgba(255,255,255,0.55)",
        borderRadius: isWindowSource(s.source) ? 12 : 0,
      }}
    />
  );
}
