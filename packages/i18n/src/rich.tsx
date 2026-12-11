import { Fragment, type ReactNode } from "react";

/**
 * A translated message with marked parts, like `Tap <key>Add</key>`: each `<tag>…</tag>` is
 * drawn by `tags[tag]`, the rest stays text. An unknown tag shows its text plainly. Tags do not
 * nest (a tag's text has no `<`), which keeps matching linear.
 */
export function rich(text: string, tags: Record<string, (children: string) => ReactNode>): ReactNode[] {
  const out: ReactNode[] = [];
  let last = 0;
  for (const m of text.matchAll(/<(\w+)>([^<]*)<\/\1>/g)) {
    if (m.index > last) out.push(text.slice(last, m.index));
    const draw = tags[m[1]];
    out.push(<Fragment key={m.index}>{draw ? draw(m[2]) : m[2]}</Fragment>);
    last = m.index + m[0].length;
  }
  if (last < text.length) out.push(text.slice(last));
  return out;
}
