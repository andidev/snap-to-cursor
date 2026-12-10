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
