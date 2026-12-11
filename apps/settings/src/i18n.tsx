/**
 * The settings windows' language: whatever the Rust side resolved (env, Settings choice, OS).
 * Every language ships inside the app, so all are bundled; a change swaps the translator in
 * place, so open windows keep what the person was doing.
 */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { PSEUDO, Translator, createI18n } from "@snaptocursor/i18n";
import { useEffect, useState, type ReactNode } from "react";
import enSource from "../../../locales/en/settings.ftl?raw";

export const english = new Translator("en", enSource);
export const { Provider, useT, useTranslator, T } = createI18n(english);

/**
 * What `get_language` returns: the saved choice, what it resolved to, what System would
 * resolve to (the OS's language, named in the System choice), and the offered languages.
 */
export type LanguageInfo = {
  setting: string;
  resolved: string;
  system: string;
  available: { tag: string; name: string }[];
};

const sources = import.meta.glob<string>(["../../../locales/*/settings.ftl", "!../../../locales/en/settings.ftl"], {
  query: "?raw",
  import: "default",
  eager: true,
});

/** A translator for a tag the Rust side resolved; an unknown tag gets English. */
export function translatorFor(tag: string): Translator {
  if (tag === "en" || tag === PSEUDO) return new Translator(tag, enSource);
  const source = Object.entries(sources).find(([path]) => path.split("/").at(-2) === tag)?.[1];
  return source ? new Translator(tag, enSource, source) : english;
}

/** Provides the app's language to `children`, and follows it when it changes. */
export function LanguageRoot({ children }: { children: ReactNode }) {
  const [translator, setTranslator] = useState<Translator | null>(null);
  useEffect(() => {
    let live = true;
    invoke<LanguageInfo>("get_language")
      .then((info) => live && setTranslator(translatorFor(info.resolved)))
      // Without an answer the windows still work, in English.
      .catch(() => live && setTranslator(english));
    const stop = listen<string>("language-changed", (e) => setTranslator(translatorFor(e.payload)));
    return () => {
      live = false;
      void stop.then((f) => f());
    };
  }, []);
  if (!translator) return null;
  return <Provider translator={translator}>{children}</Provider>;
}
