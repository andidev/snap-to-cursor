import { useEffect, useRef, useState, type ReactNode } from "react";

/**
 * The editors' floating frosted bar, at the bottom of the window: drag it by its background.
 * `error` shows as the red pill above it; `above` holds other pills that sit there.
 */
export function FrostedBar({ error, above, children }: { error: string | null; above?: ReactNode; children: ReactNode }) {
  const [offset, setOffset] = useState({ x: 0, y: 0 });
  const grab = useRef<{ x: number; y: number } | null>(null);

  useEffect(() => {
    const move = (e: MouseEvent) => {
      if (!grab.current) return;
      const x = e.clientX - grab.current.x;
      const y = e.clientY - grab.current.y;
      // Never dragged out of the window.
      const maxX = window.innerWidth / 2 - 40;
      setOffset({ x: Math.max(-maxX, Math.min(maxX, x)), y: Math.max(-(window.innerHeight - 70), Math.min(0, y)) });
    };
    const up = () => {
      grab.current = null;
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
    return () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
    };
  }, []);

  return (
    <div
      className="fixed inset-x-0 bottom-3 mx-auto flex w-fit max-w-[calc(100vw-16px)] cursor-grab flex-wrap items-stretch justify-center gap-2.5 whitespace-nowrap rounded-[14px] bg-white/92 px-2 py-1.5 text-ink shadow-[0_0_0_0.5px_#d3d6dc,0_6px_20px_rgba(0,0,0,.16)] backdrop-blur-[10px]"
      style={{ transform: `translate(${offset.x}px, ${offset.y}px)` }}
      onMouseDown={(e) => {
        // The bar is never drawn on.
        e.stopPropagation();
        if ((e.target as HTMLElement).closest("button,label,input")) return;
        e.preventDefault();
        grab.current = { x: e.clientX - offset.x, y: e.clientY - offset.y };
      }}
    >
      {children}
      {error && (
        // Above the bar, where it can't be missed (the bar's own captions are tooltips).
        <p
          role="alert"
          title={error}
          className="pointer-events-none absolute bottom-full left-1/2 mb-2 max-w-[min(420px,calc(100vw-32px))] -translate-x-1/2 truncate rounded-full bg-danger px-3 py-1.5 text-[12px] text-white shadow-[0_6px_18px_rgba(0,0,0,.25)]"
        >
          {error}
        </p>
      )}
      {above}
    </div>
  );
}

/** The bar's blue Done ↵. */
export function DoneButton({ busy, onDone }: { busy: boolean; onDone: () => void }) {
  return (
    <button
      type="button"
      disabled={busy}
      onClick={onDone}
      title="Done (Enter)"
      className="flex cursor-default items-center gap-1 rounded-[9px] bg-cursor px-3.5 text-[12px] font-semibold text-white disabled:opacity-60"
    >
      Done
      <span aria-hidden="true">↵</span>
    </button>
  );
}

/** A pill above the bar, like the editors' "Press Esc again" (dark) or the error (red). */
export const DARK_PILL =
  "pointer-events-none absolute bottom-full mb-2 rounded-full bg-[#15171c]/90 px-3 py-1.5 text-[12px] text-white shadow-[0_6px_18px_rgba(0,0,0,.25)]";

/** The bar's grey group of buttons (tools, MP4 | GIF), and one button in it. */
export const TOOL_GROUP = "flex gap-0.5 rounded-[9px] bg-[#eceef1] p-[3px]";
export function toolButton(on: boolean): string {
  return `flex cursor-default items-center gap-1 rounded-[7px] px-2.5 py-1 text-[12px] disabled:text-[#b6b9c0] ${
    on ? "bg-white font-semibold text-ink shadow-[0_0_0_0.5px_var(--color-line)]" : "text-muted"
  }`;
}
