import { createContext, useContext, useEffect, useMemo, type ReactElement, type ReactNode } from "react";
import type { Args, TFn, Translator } from "./translator";

/** React bindings for one app; with no Provider above them they use `english`. */
export function createI18n(english: Translator) {
  const Context = createContext<Translator>(english);

  function Provider({ translator, children }: { translator: Translator; children: ReactNode }): ReactElement {
    useEffect(() => {
      document.documentElement.lang = translator.locale;
    }, [translator]);
    return <Context.Provider value={translator}>{children}</Context.Provider>;
  }

  function useTranslator(): Translator {
    return useContext(Context);
  }

  /** `t` for the current language: the same function until the language changes, so it is
   * safe in effect and callback dependencies. */
  function useT(): TFn {
    const translator = useTranslator();
    return useMemo<TFn>(() => (id, args) => translator.t(id, args), [translator]);
  }

  function T({ id, args }: { id: string; args?: Args }): string {
    return useT()(id, args);
  }

  return { Provider, useT, useTranslator, T };
}
