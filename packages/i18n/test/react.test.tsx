import { describe, expect, it } from "vitest";
import { render } from "@testing-library/react";
import { Translator, createI18n } from "../src";

const en = "hello = Hello\n";
const { Provider, useT, T } = createI18n(new Translator("en", en));

function Hello() {
  const t = useT();
  return <p>{t("hello")}</p>;
}

describe("createI18n", () => {
  it("useT falls back to English without a Provider", () => {
    const { container } = render(<Hello />);
    expect(container.textContent).toBe("Hello");
  });
  it("Provider sets html lang", () => {
    const { container } = render(
      <Provider translator={new Translator("en-XA", en)}>
        <T id="hello" />
      </Provider>,
    );
    expect(document.documentElement.lang).toBe("en-XA");
    expect(container.textContent?.startsWith("⟦Ĥéļļö")).toBe(true);
  });
});

describe("useT", () => {
  it("is the same function until the language changes", () => {
    const { Provider, useT } = createI18n(new Translator("en", "a = A"));
    const seen: unknown[] = [];
    function Probe() {
      seen.push(useT());
      return null;
    }
    const xa = new Translator("en-XA", "a = A");
    const { rerender } = render(
      <Provider translator={xa}>
        <Probe />
      </Provider>,
    );
    rerender(
      <Provider translator={xa}>
        <Probe />
      </Provider>,
    );
    expect(seen[0]).toBe(seen[1]);
  });
});
