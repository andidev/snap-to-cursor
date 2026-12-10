import { FluentBundle, FluentResource } from "@fluent/bundle";
import { PSEUDO, pseudoText } from "./pseudo";

export type Args = Record<string, string | number>;

function bundle(locale: string, source: string, transform?: (s: string) => string): FluentBundle {
  const b = new FluentBundle(locale, { useIsolating: false, transform });
  b.addResource(new FluentResource(source));
  return b;
}

function format(b: FluentBundle, id: string, args?: Args): string | null {
  const pattern = b.getMessage(id)?.value;
  if (!pattern) return null;
  const errors: Error[] = [];
  const out = b.formatPattern(pattern, args, errors);
  return errors.length ? null : out;
}

/**
 * Messages in one language. A message that is missing or fails in that language is shown whole
 * in English; one English lacks too shows its id.
 */
export class Translator {
  readonly locale: string;
  private readonly active: FluentBundle | null;
  private readonly en: FluentBundle;
  private readonly pseudo: boolean;

  constructor(locale: string, enSource: string, source?: string) {
    this.locale = locale;
    this.pseudo = locale === PSEUDO;
    this.en = bundle("en", enSource);
    if (this.pseudo) this.active = bundle("en", enSource, pseudoText);
    else this.active = locale !== "en" && source !== undefined ? bundle(locale, source) : null;
  }

  t(id: string, args?: Args): string {
    const active = this.active ? format(this.active, id, args) : null;
    if (active !== null) {
      return this.pseudo ? `⟦${active}⟧` : active;
    }
    const en = format(this.en, id, args);
    if (en !== null) return en;
    if (import.meta.env?.DEV) console.error(`missing message: ${id}`);
    return id;
  }
}

export type TFn = Translator["t"];
