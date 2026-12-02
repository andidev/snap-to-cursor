import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { InstallHint } from "../src/InstallHint";

const IPHONE = "Mozilla/5.0 (iPhone; CPU iPhone OS 26_1 like Mac OS X) AppleWebKit/605.1.15 Version/26.1 Mobile/15E148 Safari/604.1";
const ANDROID = "Mozilla/5.0 (Linux; Android 16; Pixel 9) AppleWebKit/537.36 Chrome/142.0 Mobile Safari/537.36";
const MAC = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 Version/26.1 Safari/605.1.15";

function as(ua: string, { standalone = false, touch = 5 } = {}) {
  vi.spyOn(navigator, "userAgent", "get").mockReturnValue(ua);
  Object.defineProperty(navigator, "maxTouchPoints", { value: touch, configurable: true });
  Object.defineProperty(navigator, "standalone", { value: standalone, configurable: true });
}

beforeEach(() => localStorage.clear());
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("InstallHint", () => {
  it("tells an iPhone where Safari keeps Add to Home Screen", () => {
    as(IPHONE);
    render(<InstallHint />);
    expect(screen.getByLabelText("Add to Home Screen").textContent).toMatch(/Tap Share, then Add to Home Screen/);
  });

  it("points an Android phone at the browser menu", () => {
    as(ANDROID);
    render(<InstallHint />);
    expect(screen.getByLabelText("Add to Home Screen").textContent).toMatch(/browser menu/);
  });

  it("treats a touch-screen 'Mac' as an iPad", () => {
    as(MAC, { touch: 5 });
    render(<InstallHint />);
    expect(screen.getByLabelText("Add to Home Screen")).toBeTruthy();
  });

  it("stays hidden on a computer", () => {
    as(MAC, { touch: 0 });
    render(<InstallHint />);
    expect(screen.queryByLabelText("Add to Home Screen")).toBeNull();
  });

  it("stays hidden once the page runs from the Home Screen", () => {
    as(IPHONE, { standalone: true });
    render(<InstallHint />);
    expect(screen.queryByLabelText("Add to Home Screen")).toBeNull();
  });

  it("Not now hides it for good", () => {
    as(IPHONE);
    render(<InstallHint />);
    fireEvent.click(screen.getByText("Not now"));
    expect(screen.queryByLabelText("Add to Home Screen")).toBeNull();
    cleanup();
    render(<InstallHint />);
    expect(screen.queryByLabelText("Add to Home Screen")).toBeNull();
  });
});
