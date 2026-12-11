import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { rich } from "../src/rich";

describe("rich", () => {
  it("renders tagged parts with their component and keeps the rest as text", () => {
    const { container } = render(<p>{rich("Tap <key>Add</key>, then <b>go</b>", { key: (c) => <i>{c}</i>, b: (c) => <b>{c}</b> })}</p>);
    expect(container.innerHTML).toBe("<p>Tap <i>Add</i>, then <b>go</b></p>");
  });
  it("shows an unknown tag's text plainly", () => {
    const { container } = render(<p>{rich("a <x>b</x> c", {})}</p>);
    expect(container.textContent).toBe("a b c");
  });
});

describe("rich under the pseudo-locale", () => {
  it("still draws the tagged parts", async () => {
    const { Translator } = await import("../src");
    const t = new Translator("en-XA", "m = after <field></field> days, <b>Esc</b>\n");
    const { container } = render(<p>{rich(t.t("m"), { field: () => <input />, b: (c) => <b>{c}</b> })}</p>);
    expect(container.querySelector("input")).not.toBeNull();
    expect(container.querySelector("b")?.textContent).toBe("Éšç");
    expect(container.textContent).not.toContain("<");
  });
});

describe("rich on hostile text", () => {
  it("stays fast on many unclosed tags", () => {
    const text = "<a>" + "<a>a".repeat(20000);
    const start = performance.now();
    rich(text, {});
    expect(performance.now() - start).toBeLessThan(200);
  });
});
