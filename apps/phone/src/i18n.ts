/**
 * The phone page's language: `?lang=` if given, else the phone browser's. English is bundled;
 * another language loads on its own, so a phone never downloads languages it doesn't use.
 */
import { PSEUDO, Translator, createI18n, negotiate, type Args, type TFn } from "@snaptocursor/i18n";
import enSource from "../../../locales/en/phone.ftl?raw";
import languages from "../../../locales/languages.json";

export const english = new Translator("en", enSource);
export const { Provider, useT, T } = createI18n(english);

// Every other language, each loaded only when used.
const sources = import.meta.glob<string>(["../../../locales/*/phone.ftl", "!../../../locales/en/phone.ftl"], {
  query: "?raw",
  import: "default",
});
const tagOf = (path: string) => path.split("/").at(-2)!;
// The shipped languages (locales/languages.json); a folder that isn't shipped yet is never offered.
const shipped = languages.filter((l) => l.status === "shipped").map((l) => l.tag);
const available = [...shipped.filter((tag) => tag === "en" || Object.keys(sources).some((p) => tagOf(p) === tag)), PSEUDO];

/** The language this page uses, loaded. */
export async function loadTranslator(requested: readonly string[], search: string): Promise<Translator> {
  const wanted = new URLSearchParams(search).get("lang");
  const tag = negotiate(wanted ? [wanted] : requested, available);
  if (tag === "en" || tag === PSEUDO) return new Translator(tag, enSource);
  const load = Object.entries(sources).find(([path]) => tagOf(path) === tag)?.[1];
  return new Translator(tag, enSource, load ? await load() : undefined);
}

let active: Translator = english;

/** Sets the language for code outside React (errors built before anything renders). */
export function setActive(translator: Translator): void {
  active = translator;
}

/** A message in the page's language, for code outside React. */
export const tNow: TFn = (id: string, args?: Args) => active.t(id, args);
