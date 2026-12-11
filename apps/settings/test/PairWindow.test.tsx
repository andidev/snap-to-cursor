import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("qrcode", () => ({
  default: { toDataURL: vi.fn(async (text: string) => `data:image/png;base64,QR(${text})`) },
}));
import { invoke } from "@tauri-apps/api/core";
import PairWindow from "../src/PairWindow";

const URL1 = "http://Mac.local:47800/?t=s3cretTok3n";
const URL2 = "http://192.168.1.5:47800/?t=s3cretTok3n";

const base = {
  pairing_urls: [URL1, URL2],
  phone_connected: false,
  phone_server: { state: "on" } as { state: "off" | "on" | "failed"; message?: string },
  phone_seen: false,
  pair_request: null as { code: string; device: string } | null,
  agent_request: null as { kind: string; prompt: string } | null,
  platform: "mac" as "mac" | "windows" | "linux",
  delivery: { mode: "paste" as "paste" | "folder" },
  permissions: { accessibility: true },
};
let current = base;
const writeText = vi.fn(async () => {});

beforeEach(() => {
  vi.useFakeTimers();
  current = base;
  Object.assign(navigator, { clipboard: { writeText } });
  vi.mocked(invoke).mockImplementation(async (cmd: string) => {
    if (cmd === "get_status") return current;
    if (cmd === "answer_pair_request") current = { ...current, pair_request: null };
    return undefined;
  });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.resetAllMocks();
});

async function renderWindow() {
  render(<PairWindow />);
  await act(async () => {
    await vi.advanceTimersByTimeAsync(0);
  });
}

describe("pair window", () => {
  it("shows the port error and Try Again instead of the QR code", async () => {
    const message = "Port 47800 is in use — change it in settings.json";
    current = { ...base, phone_server: { state: "failed", message } };
    await renderWindow();
    expect(screen.getByText(message)).toBeTruthy();
    expect(screen.queryByAltText("Pairing QR code")).toBeNull();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Try Again" }));
    });
    expect(invoke).toHaveBeenCalledWith("start_phone_server");
  });

  it("shows a large QR of the first URL and never the token as text", async () => {
    await renderWindow();
    const img = screen.getByAltText("Pairing QR code") as HTMLImageElement;
    expect(img.src).toBe(`data:image/png;base64,QR(${URL1})`);
    expect(img.width).toBe(200);
    expect(document.body.textContent).not.toContain("s3cretTok3n");
    expect(screen.getByText("No phone connected")).toBeTruthy();
  });

  it("copies the link", async () => {
    await renderWindow();
    await act(async () => {
      fireEvent.click(screen.getByText("Copy link"));
    });
    expect(writeText).toHaveBeenLastCalledWith(URL1);
    expect(screen.getByText("Copied")).toBeTruthy();
  });

  it("updates when a phone connects", async () => {
    await renderWindow();
    current = { ...current, phone_connected: true };
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(screen.getByText("Phone connected")).toBeTruthy();
  });

  it("asks for Accessibility before the first photo, and shows when it is allowed", async () => {
    current = { ...base, permissions: { accessibility: false } };
    await renderWindow();
    expect(screen.getByText("Allow pasting")).toBeTruthy();
    await act(async () => {
      fireEvent.click(screen.getByText("Allow…"));
    });
    expect(invoke).toHaveBeenCalledWith("open_permission_settings", { which: "accessibility" });
    current = { ...current, permissions: { accessibility: true } };
    await act(async () => {
      window.dispatchEvent(new Event("focus"));
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(screen.queryByText("Allow pasting")).toBeNull();
    expect(screen.getByText("Pasting allowed")).toBeTruthy();
  });

  it.each([
    ["saving to a folder", { delivery: { mode: "folder" as const } }],
    ["on Windows", { platform: "windows" as const }],
  ])("asks for no paste permission when %s", async (_, over) => {
    current = { ...base, permissions: { accessibility: false }, ...over };
    await renderWindow();
    expect(screen.queryByText("Allow pasting")).toBeNull();
    expect(screen.queryByText("Pasting allowed")).toBeNull();
  });

  it("asks for Wi-Fi when there is no address", async () => {
    current = { ...base, pairing_urls: [] };
    await renderWindow();
    expect(screen.getByText("No network address found. Connect this Mac to Wi-Fi.")).toBeTruthy();
    expect(screen.queryByAltText("Pairing QR code")).toBeNull();
  });

  it("shows a phone asking to pair in place of the QR code, and answers it", async () => {
    current = { ...base, pair_request: { code: "4712", device: "iPhone · Safari" } };
    await renderWindow();
    expect(screen.getByRole("alertdialog", { name: "Pair a phone?" })).toBeTruthy();
    expect(screen.getByLabelText("Pairing code").textContent).toBe("4712");
    expect(screen.queryByAltText("Pairing QR code")).toBeNull();
    await act(async () => {
      fireEvent.click(screen.getByText("Allow"));
    });
    expect(invoke).toHaveBeenCalledWith("answer_pair_request", { code: "4712", allow: true });
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(screen.getByAltText("Pairing QR code")).toBeTruthy();
  });

  it("says what a waiting agent wants above a smaller QR code", async () => {
    current = { ...base, agent_request: { kind: "video", prompt: "Video of the fan" } };
    await renderWindow();
    expect(screen.getByText("An agent wants a video")).toBeTruthy();
    expect(screen.getByText("“Video of the fan”")).toBeTruthy();
    expect((screen.getByAltText("Pairing QR code") as HTMLImageElement).width).toBe(160);
  });

  it("points a phone that connected before at its Home Screen", async () => {
    current = { ...base, phone_seen: true };
    await renderWindow();
    expect(screen.getByText("Or open SnapToCursor from your phone's Home Screen.")).toBeTruthy();
  });
});
