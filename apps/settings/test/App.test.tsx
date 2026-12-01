import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("qrcode", () => ({
  default: { toDataURL: vi.fn(async (text: string) => `data:image/png;base64,QR(${text})`) },
}));
import { invoke } from "@tauri-apps/api/core";
import App from "../src/App";

const URL1 = "http://Mac.local:47800/?t=abc";
const URL2 = "http://192.168.1.5:47800/?t=abc";
const NEW_URL = "http://Mac.local:47800/?t=NEW";

const status = {
  pairing_urls: [URL1, URL2],
  phone_connected: false,
  mcp_url: "http://127.0.0.1:47801/mcp",
  stdio_command: "/Apps/SnapToCursor.app/Contents/MacOS/snaptocursor",
  launch_at_login: true,
  captures_dir: "/captures",
  problems: [] as string[],
};

let current = status;
const writeText = vi.fn(async () => {});

beforeEach(() => {
  vi.useFakeTimers();
  current = status;
  Object.assign(navigator, { clipboard: { writeText } });
  vi.mocked(invoke).mockImplementation(async (cmd: string) => {
    if (cmd === "get_status") return current;
    if (cmd === "revoke_pairing") {
      current = { ...current, pairing_urls: [NEW_URL] };
      return [NEW_URL];
    }
    return undefined;
  });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.resetAllMocks();
});

async function renderApp() {
  render(<App />);
  await act(async () => {
    await vi.advanceTimersByTimeAsync(0);
  });
}

describe("settings App", () => {
  it("renders the QR for the first URL and the URLs as text", async () => {
    await renderApp();
    expect(screen.getByText("Pair your phone")).toBeTruthy();
    const img = screen.getByAltText("Pairing QR code") as HTMLImageElement;
    expect(img.src).toBe(`data:image/png;base64,QR(${URL1})`);
    expect(screen.getByText(URL1)).toBeTruthy();
    expect(screen.getByText(URL2)).toBeTruthy();
    expect(screen.getByText("No phone connected")).toBeTruthy();
  });

  it("shows problems and phone connected", async () => {
    current = { ...status, phone_connected: true, problems: ["Agent port 47801 is in use"] };
    await renderApp();
    expect(screen.getByText("Agent port 47801 is in use")).toBeTruthy();
    expect(screen.getByText("Phone connected")).toBeTruthy();
  });

  it("copy buttons hold the exact strings", async () => {
    await renderApp();
    const cases: [string, string][] = [
      ["Copy command", "claude mcp add --transport http --scope user snaptocursor http://127.0.0.1:47801/mcp"],
      ["Copy HTTP config", '{"mcpServers":{"snaptocursor":{"url":"http://127.0.0.1:47801/mcp"}}}'],
      [
        "Copy stdio config",
        `{"mcpServers":{"snaptocursor":{"command":"${status.stdio_command}","args":["--mcp-stdio"]}}}`,
      ],
    ];
    for (const [label, text] of cases) {
      await act(async () => {
        fireEvent.click(screen.getByText(label));
      });
      expect(writeText).toHaveBeenLastCalledWith(text);
    }
    expect(
      screen.getByText(
        "Tools that only start a command use the stdio form; they launch SnapToCursor if it isn't running.",
      ),
    ).toBeTruthy();
  });

  it("launch at login toggle and open captures folder call commands", async () => {
    await renderApp();
    await act(async () => {
      fireEvent.click(screen.getByLabelText("Launch at login"));
    });
    expect(invoke).toHaveBeenCalledWith("set_launch_at_login", { enabled: false });
    await act(async () => {
      fireEvent.click(screen.getByText("Open captures folder"));
    });
    expect(invoke).toHaveBeenCalledWith("open_captures_folder");
  });

  it("Unpair asks for confirmation, then revokes and refreshes the QR", async () => {
    await renderApp();
    fireEvent.click(screen.getByText("Unpair phone"));
    expect(invoke).not.toHaveBeenCalledWith("revoke_pairing");
    expect(
      screen.getByText("Unpair phone? This makes a new code; the paired phone stops working."),
    ).toBeTruthy();
    await act(async () => {
      fireEvent.click(screen.getByText("Confirm"));
    });
    expect(invoke).toHaveBeenCalledWith("revoke_pairing");
    expect((screen.getByAltText("Pairing QR code") as HTMLImageElement).src).toBe(
      `data:image/png;base64,QR(${NEW_URL})`,
    );
    expect(screen.getByText(NEW_URL)).toBeTruthy();
  });

  it("keeps a failed revoke's error on screen across polls", async () => {
    vi.mocked(invoke).mockImplementation(async (cmd: string) => {
      if (cmd === "get_status") return current;
      if (cmd === "revoke_pairing") throw "Could not create a new pairing code: disk full";
      return undefined;
    });
    await renderApp();
    fireEvent.click(screen.getByText("Unpair phone"));
    await act(async () => {
      fireEvent.click(screen.getByText("Confirm"));
    });
    expect(screen.getByText(/disk full/)).toBeTruthy();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(screen.getByText(/disk full/)).toBeTruthy();
  });

  it("Cancel leaves pairing alone", async () => {
    await renderApp();
    fireEvent.click(screen.getByText("Unpair phone"));
    fireEvent.click(screen.getByText("Cancel"));
    expect(invoke).not.toHaveBeenCalledWith("revoke_pairing");
    expect(screen.getByText("Unpair phone")).toBeTruthy();
  });

  it("polls status every 2 seconds", async () => {
    await renderApp();
    const calls = () => vi.mocked(invoke).mock.calls.filter((c) => c[0] === "get_status").length;
    const before = calls();
    current = { ...status, phone_connected: true };
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(calls()).toBe(before + 1);
    expect(screen.getByText("Phone connected")).toBeTruthy();
  });
});
