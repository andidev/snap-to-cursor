import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { LanguageRoot, useT } from "../src/i18n";

let changed: ((e: { payload: string }) => void) | null = null;
const info = { setting: "system", resolved: "en", system: "en", available: [{ tag: "en", name: "English" }] };

beforeEach(() => {
  changed = null;
  vi.mocked(invoke).mockImplementation(async (cmd: string) => (cmd === "get_language" ? info : undefined));
  vi.mocked(listen).mockImplementation(async (event: string, handler: never) => {
    if (event === "language-changed") changed = handler;
    return () => {};
  });
});
afterEach(cleanup);

function Counter() {
  const t = useT();
  const [n, setN] = useState(0);
  return (
    <button type="button" onClick={() => setN(n + 1)}>
      {t("settings-language")} {n}
    </button>
  );
}

describe("LanguageRoot", () => {
  it("keeps component state across a language change", async () => {
    await act(async () => {
      render(
        <LanguageRoot>
          <Counter />
        </LanguageRoot>,
      );
    });
    fireEvent.click(screen.getByRole("button"));
    expect(screen.getByRole("button").textContent).toBe("Language 1");
    await act(async () => changed!({ payload: "en-XA" }));
    const text = screen.getByRole("button").textContent!;
    expect(text).toMatch(/^⟦.*⟧ 1$/);
    expect(text).not.toContain("Language");
    expect(document.documentElement.lang).toBe("en-XA");
  });

  it("renders nothing before the language is known", async () => {
    vi.mocked(invoke).mockImplementation(() => new Promise(() => {}));
    const { container } = render(
      <LanguageRoot>
        <Counter />
      </LanguageRoot>,
    );
    await act(async () => {});
    expect(container.innerHTML).toBe("");
  });
});
