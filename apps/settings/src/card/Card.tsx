import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useT } from "../i18n";
import { FADE_MS, cardOpacity, fadeDeadline, shouldExpire, type CardStatus } from "./fade";

/** A card's button as Rust sends it: its tagged fields (sent back as they are) and its words. */
interface CardAction {
  kind: string;
  label: string;
  [field: string]: unknown;
}

/** Rust's `Card`. */
export interface CardData {
  id: string;
  kind: "screenshot" | "photo" | "video" | "recording" | "file";
  status: { state: CardStatus; pct?: number };
  title: string;
  detail: string;
  file: string | null;
  /** A `data:image/jpeg;base64,…` preview. */
  thumb: string | null;
  actions: CardAction[];
  /** "Click to show in Finder"; only with a file. */
  hint: string | null;
  display: number | null;
}

/** How a card's fade stands: since when it counts, and when the pointer was last over it. */
interface Fade {
  state: CardStatus;
  shownAt: number;
  hoveredAt: number | null;
  expiring: boolean;
}

/** How often the fades are checked and their bars redrawn. */
const TICK_MS = 100;

/** The cards Rust shows, oldest first: from `card_list` as the page loads, then `card://cards`. */
function useCards(): CardData[] {
  const [cards, setCards] = useState<CardData[]>([]);
  useEffect(() => {
    let live = true;
    invoke<CardData[]>("card_list")
      .then((c) => live && c && setCards(c))
      .catch(() => {});
    const un = listen<CardData[]>("card://cards", (e) => setCards(e.payload));
    return () => {
      live = false;
      void un.then((f) => f());
    };
  }, []);
  return cards;
}

/**
 * Where the pointer is, in the window's points. On macOS Rust says so (`card://pointer`): the
 * window is never the key window, so the page gets no mouse moves of its own there.
 */
function usePointer(): [{ x: number; y: number } | null, (p: { x: number; y: number } | null) => void] {
  const [at, setAt] = useState<{ x: number; y: number } | null>(null);
  useEffect(() => {
    const un = listen<[number, number] | null>("card://pointer", (e) =>
      setAt(e.payload ? { x: e.payload[0], y: e.payload[1] } : null),
    );
    return () => void un.then((f) => f());
  }, []);
  return [at, setAt];
}

/** A small picture of what the card reports on: a play mark for videos, a frame for images. */
function Placeholder({ video }: { video: boolean }) {
  return (
    <svg viewBox="0 0 16 16" className="h-4 w-4 text-muted" aria-hidden="true">
      {video ? (
        <path d="M5 3.5v9l7.5-4.5z" fill="currentColor" />
      ) : (
        <path d="M2.5 3.5h11v9h-11zM2.5 10.5l3-3 3 3 2-2 3 3" fill="none" stroke="currentColor" strokeWidth="1.2" />
      )}
    </svg>
  );
}

function CardView({
  card,
  remaining,
  opacity,
  closeLit,
  error,
  onAction,
}: {
  card: CardData;
  /** The fade left, 1 to 0; `null` for a card that doesn't fade. */
  remaining: number | null;
  /** 1, or less while the card fades out after its countdown. */
  opacity: number;
  /** The pointer is over the ✕ (macOS gives the page no hover of its own). */
  closeLit: boolean;
  error: string | undefined;
  onAction: (a: CardAction) => void;
}) {
  const t = useT();
  const { state, pct } = card.status;
  const video = card.kind === "video" || card.kind === "recording";
  return (
    <div
      data-card={card.id}
      onClick={() => void invoke("card_open", { id: card.id }).catch(() => {})}
      className={`relative flex h-24 shrink-0 flex-col overflow-hidden rounded-xl bg-card px-3 pt-2.5 pb-3 text-ink shadow-[0_0_0_0.5px_var(--color-edge),0_4px_16px_rgba(0,0,0,.16)] select-none transition-opacity duration-100 ease-linear ${card.file ? "cursor-pointer" : "cursor-default"}`}
      style={{ opacity }}
    >
      <div className="flex min-w-0 gap-2.5 pr-5">
        <div className="flex h-[38px] w-14 shrink-0 items-center justify-center overflow-hidden rounded-[5px] bg-haze">
          {card.thumb ? <img src={card.thumb} alt="" className="h-full w-full object-cover" draggable={false} /> : <Placeholder video={video} />}
        </div>
        <div className="min-w-0 flex-1 leading-4">
          <div className="truncate text-[13px] font-semibold">{card.title}</div>
          <div className={`truncate text-[12px] ${error ? "text-danger" : "text-muted"}`}>{error ?? card.detail}</div>
          {card.hint && <div className="truncate text-[12px] text-cursor">{card.hint}</div>}
        </div>
      </div>
      <div className="mt-auto">
        {state === "progress" && (
          <div className="h-[5px] overflow-hidden rounded-full bg-haze">
            <div className="h-full rounded-full bg-cursor transition-[width] duration-200" style={{ width: `${pct ?? 0}%` }} />
          </div>
        )}
        {card.actions.length > 0 && (
          <div className={`flex gap-1.5 ${state === "progress" ? "mt-2" : ""}`}>
            {card.actions.map((a, i) => {
              const primary = i === 0 && a.kind !== "cancel_export";
              return (
                <button
                  key={`${a.kind}-${i}`}
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    onAction(a);
                  }}
                  className={`h-[22px] cursor-pointer rounded-md px-2 text-[12px] whitespace-nowrap ${primary ? "bg-cursor text-white" : "bg-haze text-ink"}`}
                >
                  {a.label}
                </button>
              );
            })}
          </div>
        )}
      </div>
      <button
        type="button"
        data-close
        aria-label={t("card-close")}
        onClick={(e) => {
          e.stopPropagation();
          void invoke("card_close", { id: card.id }).catch(() => {});
        }}
        className={`absolute top-1.5 right-1.5 flex h-[22px] w-[22px] cursor-pointer items-center justify-center rounded-md text-[12px] text-muted hover:bg-haze ${closeLit ? "bg-haze" : ""}`}
      >
        ✕
      </button>
      {remaining !== null && (
        <div className="absolute bottom-0 left-0 h-[2px] bg-cursor/50" style={{ width: `${remaining * 100}%` }} aria-hidden="true" />
      )}
    </div>
  );
}

/**
 * The capture cards (`#card`), newest at the bottom, nearest the corner. A finished card fades
 * after 4 s, then fades out over a second; the pointer over it keeps it; a click shows its file; the ✕ closes it.
 */
export default function CardStack() {
  const cards = useCards();
  const [pointer, setPointer] = usePointer();
  const [now, setNow] = useState(() => Date.now());
  const [errors, setErrors] = useState<Record<string, string>>({});
  const fades = useRef(new Map<string, Fade>());

  const over = pointer ? document.elementFromPoint(pointer.x, pointer.y) : null;
  const hovered = over?.closest("[data-card]")?.getAttribute("data-card") ?? null;
  const closeLit = over?.closest("[data-close]") ? hovered : null;
  // Over the card's body (with a file), its ✕ or a button. The card never takes the keyboard, so
  // macOS and Windows don't apply the CSS cursor: Rust sets the hand (`card_cursor`).
  const hand = !!over?.closest(".cursor-pointer");

  useEffect(() => {
    void invoke("card_cursor", { hand }).catch(() => {});
  }, [hand]);

  // A card's fade starts when it shows, and again when its state changes (progress to done).
  const t0 = Date.now();
  for (const c of cards) {
    const f = fades.current.get(c.id);
    if (!f || f.state !== c.status.state) {
      fades.current.set(c.id, { state: c.status.state, shownAt: t0, hoveredAt: null, expiring: false });
    }
  }
  for (const id of [...fades.current.keys()]) {
    if (!cards.some((c) => c.id === id)) fades.current.delete(id);
  }

  useEffect(() => {
    if (cards.length === 0) return;
    const id = setInterval(() => setNow(Date.now()), TICK_MS);
    return () => clearInterval(id);
  }, [cards.length]);

  const deadline = (f: Fade) => fadeDeadline(f.state, f.shownAt);

  // The countdown runs on under the pointer; a card whose time is up fades out over a second once
  // the pointer is off it, and goes.
  useEffect(() => {
    for (const [id, f] of fades.current) {
      if (id === hovered) f.hoveredAt = now;
      if (shouldExpire(deadline(f), now, id === hovered, f.hoveredAt) && !f.expiring) {
        f.expiring = true;
        void invoke("card_expire", { id }).catch(() => {});
      }
    }
  });

  const act = (card: CardData, action: CardAction) => {
    setErrors(({ [card.id]: _, ...rest }) => rest);
    invoke("card_act", { id: card.id, action }).catch((e: unknown) =>
      setErrors((was) => ({ ...was, [card.id]: String(e) })),
    );
  };

  return (
    <div
      className="flex h-screen flex-col justify-end gap-2 p-2"
      onMouseMove={(e) => setPointer({ x: e.clientX, y: e.clientY })}
      onMouseLeave={() => setPointer(null)}
    >
      {cards.map((c) => {
        const f = fades.current.get(c.id);
        const d = f ? deadline(f) : null;
        const remaining = d === null ? null : Math.min(1, Math.max(0, (d - now) / FADE_MS));
        return (
          <CardView
            key={c.id}
            card={c}
            remaining={remaining}
            opacity={f ? cardOpacity(d, now, c.id === hovered, f.hoveredAt) : 1}
            closeLit={closeLit === c.id}
            error={errors[c.id]}
            onAction={(a) => act(c, a)}
          />
        );
      })}
    </div>
  );
}
