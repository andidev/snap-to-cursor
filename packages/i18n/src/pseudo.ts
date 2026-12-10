import table from "../../../locales/pseudo.json";

/** The pseudo-locale: English with accents and padding, to spot hard-coded and cut-off text. */
export const PSEUDO = "en-XA";

const map: Record<string, string> = table.map;

/** Accents every ASCII letter and pads with `~`, 35% of the length (rounded up). */
export function pseudoText(s: string): string {
  let out = "";
  for (const ch of s) out += map[ch] ?? ch;
  return out + "~".repeat(Math.ceil(s.length * table.expansion));
}
