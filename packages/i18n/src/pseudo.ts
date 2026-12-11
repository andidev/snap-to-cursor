import table from "../../../locales/pseudo.json";

/** The pseudo-locale: English with accents and padding, to spot hard-coded and cut-off text. */
export const PSEUDO = "en-XA";

const map: Record<string, string> = table.map;

/** Accents every ASCII letter and pads with `~`, 35% of the length (rounded up). Markup tags
 * like `<b>` and `</field>` stay as they are, so `rich()` still finds them. */
export function pseudoText(s: string): string {
  let out = "";
  for (const part of s.split(/(<\/?[A-Za-z]\w*>)/)) {
    if (/^<\/?[A-Za-z]\w*>$/.test(part)) out += part;
    else for (const ch of part) out += map[ch] ?? ch;
  }
  return out + "~".repeat(Math.ceil(s.length * table.expansion));
}
