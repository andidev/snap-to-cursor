import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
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

const pill = () => screen.queryByRole("button", { name: "How to add to Home Screen" });
const sheet = () => screen.queryByRole("dialog", { name: "Add to Home Screen" });

describe("InstallHint", () => {
  it("shows one small pill on an iPhone, with no steps until asked", () => {
    as(IPHONE);
    render(<InstallHint />);
    expect(pill()).toBeTruthy();
    expect(sheet()).toBeNull();
  });

  it("How opens the iPhone steps: Share, Add to Home Screen, Add", () => {
    as(IPHONE);
    render(<InstallHint />);
    fireEvent.click(pill()!);
    const steps = within(sheet()!).getAllByRole("listitem").map((li) => li.textContent);
    expect(steps).toHaveLength(3);
    expect(steps[0]).toMatch(/Share/);
    expect(steps[0]).toMatch(/···/);
    expect(steps[1]).toMatch(/Add to Home Screen/);
    expect(steps[2]).toMatch(/Add/);
  });

  it("points an Android phone at the browser menu", () => {
    as(ANDROID);
    render(<InstallHint />);
    fireEvent.click(pill()!);
    expect(within(sheet()!).getAllByRole("listitem")[0].textContent).toMatch(/menu/);
  });

  it("closes the sheet with Done, the backdrop or Escape, and keeps the pill", () => {
    as(IPHONE);
    render(<InstallHint />);
    fireEvent.click(pill()!);
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    expect(sheet()).toBeNull();
    fireEvent.click(pill()!);
    fireEvent.click(screen.getByTestId("install-backdrop"));
    expect(sheet()).toBeNull();
    fireEvent.click(pill()!);
    fireEvent.keyDown(document, { key: "Escape" });
    expect(sheet()).toBeNull();
    expect(pill()).toBeTruthy();
  });

  it("treats a touch-screen 'Mac' as an iPad", () => {
    as(MAC, { touch: 5 });
    render(<InstallHint />);
    expect(pill()).toBeTruthy();
  });

  it("stays hidden on a computer", () => {
    as(MAC, { touch: 0 });
    render(<InstallHint />);
    expect(pill()).toBeNull();
  });

  it("stays hidden once the page runs from the Home Screen", () => {
    as(IPHONE, { standalone: true });
    render(<InstallHint />);
    expect(pill()).toBeNull();
  });

  it("the pill's close button hides it for good", () => {
    as(IPHONE);
    render(<InstallHint />);
    fireEvent.click(screen.getByRole("button", { name: "Hide this tip" }));
    expect(pill()).toBeNull();
    cleanup();
    render(<InstallHint />);
    expect(pill()).toBeNull();
  });
});
