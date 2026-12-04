// How a text mark lays out: its lines (Enter, plus wrapping when the box has a fixed width) and
// the box they fill. Shared by the canvas, the typing field's size, hit-testing and the export,
// so all of them break lines in the same places. Image pixels.
import type { Box, Mark } from "./marks";

type TextMark = Extract<Mark, { kind: "text" }>;

/** Line height, as a multiple of the font size. The typing field uses the same. */
export const LINE_HEIGHT = 1.25;

/**
 * `text` as the lines it shows: one per Enter and, with a `maxWidth`, wrapped the way a
 * `pre-wrap` field wraps: between words (spaces at a line's end hang past the edge), and inside a
 * word only when the word alone is wider than the box.
 */
export function wrapText(text: string, maxWidth: number | undefined, measure: (s: string) => number): string[] {
  const paragraphs = text.split("\n");
  if (maxWidth === undefined) return paragraphs;
  return paragraphs.flatMap((p) => wrapParagraph(p, maxWidth, measure));
}

function wrapParagraph(p: string, max: number, measure: (s: string) => number): string[] {
  const out: string[] = [];
  let line = "";
  for (const tok of p.match(/\S+\s*|\s+/g) ?? []) {
    if (measure((line + tok).trimEnd()) <= max) {
      line += tok;
      continue;
    }
    if (line) {
      out.push(line);
      line = "";
    }
    // A word wider than the box breaks between letters.
    let rest = tok;
    while (rest.trimEnd().length > 1 && measure(rest.trimEnd()) > max) {
      let n = 1;
      while (n < rest.length && measure(rest.slice(0, n + 1)) <= max) n++;
      out.push(rest.slice(0, n));
      rest = rest.slice(n);
    }
    line = rest;
  }
  out.push(line);
  return out;
}

/**
 * The lines of `m` and the box they fill: as wide as its fixed `width`, or else its longest line;
 * one line height per line, so the box grows and shrinks a line at a time.
 */
export function layoutText(m: TextMark, fontPx: number, measure: (s: string) => number): { lines: string[]; box: Box } {
  const lines = wrapText(m.text, m.width, measure);
  const w = m.width ?? Math.max(0, ...lines.map(measure));
  return { lines, box: { x: m.at.x, y: m.at.y, w, h: lines.length * fontPx * LINE_HEIGHT } };
}
