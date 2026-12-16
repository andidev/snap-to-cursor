import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("qrcode", () => ({
  default: { toDataURL: vi.fn(async (text: string) => `data:image/png;base64,QR(${text})`) },
}));
import { invoke } from "@tauri-apps/api/core";
import App from "../src/App";
import { Provider } from "../src/i18n";
import { Translator } from "@snaptocursor/i18n";
import enSettings from "../../../locales/en/settings.ftl?raw";
import { shortcutFromKey, shortcutSymbols } from "../src/screenshot/shortcut";

const TOKEN = "s3cretTok3n";
const URL1 = `http://Mac.local:47800/#p=${TOKEN}`;
const URL2 = `http://192.168.1.5:47800/#p=${TOKEN}`;
const NEW_URL = "http://Mac.local:47800/#p=NEWTOKEN";
const MASKED1 = "http://Mac.local:47800/#p=••••••";
const MASKED2 = "http://192.168.1.5:47800/#p=••••••";
const MASKED_NEW = "http://Mac.local:47800/#p=••••••";

interface Phone {
  id: string;
  label: string;
  paired_at_ms: number;
  moved_over_ms: number | null;
  last_seen_ms: number | null;
}
const T0 = new Date(2026, 11, 12, 12, 0, 0).getTime();
const IPHONE: Phone = { id: "a1", label: "iPhone · Safari", paired_at_ms: T0 - 86400000 * 3, moved_over_ms: null, last_seen_ms: T0 };
const PIXEL: Phone = { id: "b2", label: "Pixel · Chrome", paired_at_ms: T0 - 86400000 * 5, moved_over_ms: T0 - 86400000 * 2, last_seen_ms: T0 - 5 * 60000 };

const status = {
  pairing_urls: [URL1, URL2],
  phone_connected: false,
  phones: [] as Phone[],
  legacy_live: false,
  phone_server: { state: "on" } as { state: "off" | "on" | "failed"; message?: string },
  platform: undefined as "mac" | "windows" | "linux" | undefined,
  network_public: false,
  mcp_url: "http://127.0.0.1:47801/mcp",
  stdio_command: "/Apps/SnapToCursor.app/Contents/MacOS/snaptocursor",
  launch_at_login: true,
  cleanup_days: 7 as number | null,
  problems: [] as string[],
  delivery: { mode: "paste", folder_name: null as string | null },
  permissions: { accessibility: true, notifications: "granted" },
  pair_request: null as { code: string; device: string } | null,
  phone_name: { name: "MacBook Pro", custom: null as string | null, default: "MacBook Pro", max_chars: 30 },
  phone_seen: false,
  agent_request: null as { kind: string; prompt: string } | null,
  update: {
    current: "0.1.0",
    available: null as string | null,
    downloading: false,
  } as {
    current: string;
    available: string | null;
    downloading: boolean;
    ready?: boolean;
    self_update?: boolean;
    checking?: boolean;
    checked_at?: number | null;
    check_failed?: boolean;
  },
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

/** Renders Settings, on `tab` (its label) when given: the other tabs' rows are hidden. */
async function renderApp(tab?: string) {
  render(<App />);
  await act(async () => {
    await vi.advanceTimersByTimeAsync(0);
  });
  if (tab) fireEvent.click(screen.getByRole("tab", { name: tab }));
}

describe("settings App", () => {
  describe("phone server", () => {
    const off = { ...status, phone_server: { state: "off" as const }, pairing_urls: [] as string[] };

    it("shows a Connect a Phone button instead of the QR code while the phone server is off", async () => {
      current = off;
      await renderApp("Phone");
      expect(screen.getByRole("button", { name: "Connect a Phone…" })).toBeTruthy();
      expect(screen.queryByAltText("Pairing QR code")).toBeNull();
      expect(document.body.textContent).not.toContain("Mac.local");
      expect(document.body.textContent).toContain("to this Mac.");
    });

    it("starts the phone server from the button", async () => {
      current = off;
      vi.mocked(invoke).mockImplementation(async (cmd: string) => {
        if (cmd === "get_status") return current;
        if (cmd === "start_phone_server") current = { ...status, phone_server: { state: "on" } };
        return undefined;
      });
      await renderApp("Phone");
      await act(async () => {
        fireEvent.click(screen.getByRole("button", { name: "Connect a Phone…" }));
      });
      expect(invoke).toHaveBeenCalledWith("start_phone_server");
      expect(screen.getByAltText("Pairing QR code")).toBeTruthy();
    });

    it("shows the QR code once another window started the server", async () => {
      current = off;
      await renderApp("Phone");
      expect(screen.getByRole("button", { name: "Connect a Phone…" })).toBeTruthy();
      expect(screen.queryByAltText("Pairing QR code")).toBeNull();
      current = status;
      await act(async () => {
        await vi.advanceTimersByTimeAsync(3000);
      });
      expect(screen.getByAltText("Pairing QR code")).toBeTruthy();
      expect(screen.queryByRole("button", { name: "Connect a Phone…" })).toBeNull();
      expect(invoke).not.toHaveBeenCalledWith("start_phone_server");
    });

    it("shows the port error with Try Again when starting failed", async () => {
      const message = "Port 47800 is in use — change it in settings.json";
      current = { ...off, phone_server: { state: "failed", message } };
      await renderApp("Phone");
      expect(screen.getByText(message)).toBeTruthy();
      await act(async () => {
        fireEvent.click(screen.getByRole("button", { name: "Try Again" }));
      });
      expect(invoke).toHaveBeenCalledWith("start_phone_server");
    });

    it("shows a failed start once, not again as an action error", async () => {
      const message = "Port 47800 is in use — change it in settings.json";
      current = off;
      vi.mocked(invoke).mockImplementation(async (cmd: string) => {
        if (cmd === "get_status") return current;
        if (cmd === "start_phone_server") {
          current = { ...off, phone_server: { state: "failed", message } };
          throw message;
        }
        return undefined;
      });
      await renderApp("Phone");
      await act(async () => {
        fireEvent.click(screen.getByRole("button", { name: "Connect a Phone…" }));
      });
      await act(async () => {
        await vi.advanceTimersByTimeAsync(3000);
      });
      expect(screen.getAllByText(message)).toHaveLength(1);
    });

    it("shows the firewall note on Windows only", async () => {
      current = { ...off, platform: "windows" };
      await renderApp();
      expect(screen.getByText(/Windows will ask to let SnapToCursor use your network/)).toBeTruthy();
      cleanup();
      current = { ...off, platform: "mac" };
      await renderApp();
      expect(screen.queryByText(/Windows will ask to let SnapToCursor/)).toBeNull();
    });

    it("hides the Public network warning while the server is off", async () => {
      current = { ...off, platform: "windows", network_public: true };
      await renderApp();
      expect(screen.queryByText(/Windows Firewall keeps phones out/)).toBeNull();
      cleanup();
      current = { ...status, platform: "windows", network_public: true };
      await renderApp();
      expect(screen.getByText(/Windows Firewall keeps phones out/)).toBeTruthy();
    });
  });

  it("Settings renders in en-XA", async () => {
    render(
      <Provider translator={new Translator("en-XA", enSettings)}>
        <App />
      </Provider>,
    );
    await act(async () => {
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(screen.queryByText("Phone")).toBeNull();
    expect(screen.getAllByText(/^⟦.*⟧$/).length).toBeGreaterThan(20);
  });

  it("renders the QR for the first URL and the URLs as text", async () => {
    await renderApp();
    expect(screen.getByText("Phone")).toBeTruthy();
    const img = screen.getByAltText("Pairing QR code") as HTMLImageElement;
    expect(img.src).toBe(`data:image/png;base64,QR(${URL1})`);
    expect(screen.getByText(MASKED1)).toBeTruthy();
    expect(screen.getByText(MASKED2)).toBeTruthy();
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

  it("open at login toggle calls its command", async () => {
    await renderApp();
    await act(async () => {
      fireEvent.click(screen.getByLabelText("Open at login"));
    });
    expect(invoke).toHaveBeenCalledWith("set_launch_at_login", { enabled: false });
  });

  it("one save folder for every capture: Show in Finder opens it, Change… picks another", async () => {
    await renderApp();
    expect(screen.getByText("Saving")).toBeTruthy();
    expect(screen.queryByText(/also kept on this Mac/)).toBeNull();
    expect(screen.getByText("Downloads")).toBeTruthy();
    expect(screen.queryByText("Use Downloads")).toBeNull();
    await act(async () => {
      fireEvent.click(screen.getByText("Show in Finder"));
    });
    expect(invoke).toHaveBeenCalledWith("open_save_folder");
    await act(async () => {
      fireEvent.click(screen.getByText("Change…"));
    });
    expect(invoke).toHaveBeenCalledWith("choose_delivery_folder");
  });

  it("delete old captures: off by default, turning it on uses 30 days", async () => {
    await renderApp();
    const toggle = screen.getByLabelText("Delete old captures") as HTMLInputElement;
    expect(toggle.checked).toBe(false);
    expect(screen.queryByLabelText("Days to keep captures")).toBeNull();
    await act(async () => {
      fireEvent.click(toggle);
    });
    expect(invoke).toHaveBeenCalledWith("set_saved_days", { days: 30 });
  });

  it("delete old captures: on, takes another number, can be turned off", async () => {
    current = { ...status, saved_days: 7 };
    await renderApp();
    const days = screen.getByLabelText("Days to keep captures") as HTMLInputElement;
    expect(days.value).toBe("7");
    fireEvent.change(days, { target: { value: "30" } });
    await act(async () => {
      fireEvent.blur(days);
    });
    expect(invoke).toHaveBeenCalledWith("set_saved_days", { days: 30 });
    await act(async () => {
      fireEvent.click(screen.getByLabelText("Delete old captures"));
    });
    expect(invoke).toHaveBeenCalledWith("set_saved_days", { days: null });
  });

  it("delete old captures: an out-of-range number is not saved", async () => {
    current = { ...status, saved_days: 7 };
    await renderApp();
    const days = screen.getByLabelText("Days to keep captures") as HTMLInputElement;
    for (const bad of ["0", "366", "2.5", ""]) {
      fireEvent.change(days, { target: { value: bad } });
      await act(async () => {
        fireEvent.blur(days);
      });
      expect(days.value).toBe("7");
    }
    expect(invoke).not.toHaveBeenCalledWith("set_saved_days", expect.anything());
  });

  it("Unpair asks for confirmation, then revokes and refreshes the QR", async () => {
    current = { ...status, phones: [IPHONE] };
    await renderApp("Phone");
    fireEvent.click(screen.getByText("Unpair all…"));
    expect(invoke).not.toHaveBeenCalledWith("revoke_pairing");
    expect(
      screen.getByText("Unpair all phones? This makes a new code; every paired phone stops working."),
    ).toBeTruthy();
    await act(async () => {
      fireEvent.click(screen.getByText("Confirm"));
    });
    expect(invoke).toHaveBeenCalledWith("revoke_pairing");
    expect((screen.getByAltText("Pairing QR code") as HTMLImageElement).src).toBe(
      `data:image/png;base64,QR(${NEW_URL})`,
    );
    expect(screen.getByText(MASKED_NEW)).toBeTruthy();
  });

  it("opens on Capture; each tab shows only its own rows", async () => {
    await renderApp();
    expect(screen.getByRole("tab", { name: "Capture" }).getAttribute("aria-selected")).toBe("true");
    expect(screen.queryByRole("button", { name: "Copy link" })).toBeNull();
    fireEvent.click(screen.getByRole("tab", { name: "Phone" }));
    expect(screen.getByRole("button", { name: "Copy link" })).toBeTruthy();
    fireEvent.keyDown(screen.getByRole("tab", { name: "Phone" }), { key: "ArrowRight" });
    expect(screen.getByRole("tab", { name: "Agents" }).getAttribute("aria-selected")).toBe("true");
    expect(screen.getByRole("button", { name: "Copy command" })).toBeTruthy();
  });

  it("folds the QR code once a phone is paired, and shows it again on Connect another phone", async () => {
    current = { ...status, phones: [IPHONE] };
    await renderApp("Phone");
    expect(screen.queryByAltText("Pairing QR code")).toBeNull();
    expect(screen.getByText("One phone paired")).toBeTruthy();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Connect another phone…" }));
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(screen.getByAltText("Pairing QR code")).toBeTruthy();
  });

  it("folds Permissions into All allowed, and a never-asked notification is no problem", async () => {
    current = { ...status, permissions: { accessibility: true, notifications: "notdetermined" } };
    await renderApp("General");
    expect(screen.getByText("All allowed")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Open Settings" })).toBeNull();
    expect(screen.getByRole("tab", { name: "General" }).querySelector(".bg-danger")).toBeNull();
  });

  it("lists Permissions open, with a dot on General, when one is off", async () => {
    current = { ...status, permissions: { accessibility: false, notifications: "granted" } };
    await renderApp("General");
    expect(screen.queryByText("All allowed")).toBeNull();
    expect(screen.getByRole("tab", { name: "General" }).querySelector(".bg-danger")).toBeTruthy();
  });

  it("keeps a failed revoke's error on screen across polls", async () => {
    vi.mocked(invoke).mockImplementation(async (cmd: string) => {
      if (cmd === "get_status") return current;
      if (cmd === "revoke_pairing") throw "Could not create a new pairing code: disk full";
      return undefined;
    });
    current = { ...status, phones: [IPHONE] };
    await renderApp();
    fireEvent.click(screen.getByText("Unpair all…"));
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
    current = { ...status, phones: [IPHONE] };
    await renderApp();
    fireEvent.click(screen.getByText("Unpair all…"));
    fireEvent.click(screen.getByText("Cancel"));
    expect(invoke).not.toHaveBeenCalledWith("revoke_pairing");
    expect(screen.getByText("Unpair all…")).toBeTruthy();
  });

  describe("phones list", () => {
    beforeEach(() => vi.setSystemTime(T0));

    it("lists phones and removes one", async () => {
      current = { ...status, phones: [IPHONE, PIXEL] };
      vi.mocked(invoke).mockImplementation(async (cmd: string, args?: unknown) => {
        if (cmd === "get_status") return current;
        if (cmd === "remove_phone") {
          const id = (args as { id: string }).id;
          current = { ...current, phones: current.phones.filter((p) => p.id !== id), pairing_urls: [NEW_URL] };
        }
        return undefined;
      });
      await renderApp("Phone");
      expect(screen.getByText("2 phones paired")).toBeTruthy();
      expect(screen.getByText("iPhone · Safari")).toBeTruthy();
      expect(screen.getByText("Paired 9 Dec · seen now")).toBeTruthy();
      expect(screen.getByText("Paired 7 Dec · moved over 10 Dec · seen 5 minutes ago")).toBeTruthy();
      expect(
        screen.getByText("Removing a phone makes a new QR code. Your other phones keep working."),
      ).toBeTruthy();
      const row = screen.getByText("Pixel · Chrome").closest("[data-phone]") as HTMLElement;
      await act(async () => {
        fireEvent.click(within(row).getByRole("button", { name: "Remove Pixel · Chrome" }));
      });
      expect(invoke).toHaveBeenCalledWith("remove_phone", { id: "b2" });
      expect(screen.queryByText("Pixel · Chrome")).toBeNull();
      expect(screen.getByText("iPhone · Safari")).toBeTruthy();
    });

    it("the QR code changes after Remove", async () => {
      current = { ...status, phones: [IPHONE] };
      vi.mocked(invoke).mockImplementation(async (cmd: string) => {
        if (cmd === "get_status") return current;
        if (cmd === "remove_phone") current = { ...current, phones: [], pairing_urls: [NEW_URL] };
        return undefined;
      });
      await renderApp("Phone");
      await act(async () => {
        fireEvent.click(screen.getByRole("button", { name: "Remove iPhone · Safari" }));
      });
      expect((screen.getByAltText("Pairing QR code") as HTMLImageElement).src).toBe(
        `data:image/png;base64,QR(${NEW_URL})`,
      );
    });

    it("shows a failed Remove's error, and still refreshes (the phone is gone)", async () => {
      current = { ...status, phones: [IPHONE] };
      vi.mocked(invoke).mockImplementation(async (cmd: string) => {
        if (cmd === "get_status") return current;
        if (cmd === "remove_phone") {
          current = { ...current, phones: [] };
          throw "Could not remove the phone: disk full";
        }
        return undefined;
      });
      await renderApp("Phone");
      await act(async () => {
        fireEvent.click(screen.getByRole("button", { name: "Remove iPhone · Safari" }));
      });
      expect(screen.getByText(/disk full/)).toBeTruthy();
      expect(screen.queryByText("iPhone · Safari")).toBeNull();
    });

    it("hides the list and Unpair all with no phones", async () => {
      await renderApp();
      expect(screen.queryByText("Phones")).toBeNull();
      expect(screen.queryByText("Unpair all…")).toBeNull();
    });

    it("offers Unpair all with no phones while the old token still pairs", async () => {
      current = { ...status, legacy_live: true };
      await renderApp();
      expect(screen.queryByText("Phones")).toBeNull();
      expect(
        screen.queryByText("Removing a phone makes a new QR code. Your other phones keep working."),
      ).toBeNull();
      fireEvent.click(screen.getByText("Unpair all…"));
      await act(async () => {
        fireEvent.click(screen.getByText("Confirm"));
      });
      expect(invoke).toHaveBeenCalledWith("revoke_pairing");
    });

    it("names each Remove button after its phone", async () => {
      current = { ...status, phones: [IPHONE, PIXEL] };
      await renderApp("Phone");
      expect(screen.getByRole("button", { name: "Remove iPhone · Safari" })).toBeTruthy();
      expect(screen.getByRole("button", { name: "Remove Pixel · Chrome" })).toBeTruthy();
    });

    it("has exactly one Unpair all", async () => {
      current = { ...status, phones: [IPHONE, PIXEL] };
      await renderApp();
      expect(screen.getAllByText("Unpair all…")).toHaveLength(1);
    });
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

  it("masks_token_in_urls", async () => {
    await renderApp();
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    let n: Node | null;
    while ((n = walker.nextNode())) expect(n.textContent).not.toContain(TOKEN);
    expect(document.body.textContent).toContain("••••••");
    const qr = screen.getByAltText("Pairing QR code");
    expect(qr.getAttribute("alt")).toBe("Pairing QR code");
    for (const el of Array.from(document.body.querySelectorAll("*"))) {
      for (const attr of Array.from(el.attributes)) {
        if (el === qr && attr.name === "src") continue;
        expect(`${el.tagName}[${attr.name}]=${attr.value}`).not.toContain(TOKEN);
      }
    }
  });

  it("masks again when the pairing URLs change", async () => {
    await renderApp();
    fireEvent.click(screen.getByText("Show"));
    expect(screen.getByText(URL1)).toBeTruthy();
    current = { ...current, pairing_urls: [NEW_URL] };
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(screen.getByText(MASKED_NEW)).toBeTruthy();
    expect(screen.queryByText(NEW_URL)).toBeNull();
    expect(screen.getByText("Show")).toBeTruthy();
  });

  it("does not start a second poll while one is outstanding", async () => {
    vi.mocked(invoke).mockImplementation(() => new Promise(() => {}));
    render(<App />);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(6000);
    });
    expect(vi.mocked(invoke).mock.calls.filter((c) => c[0] === "get_status").length).toBe(1);
  });

  it("an older poll resolving late does not overwrite a newer state", async () => {
    const slow: ((v: unknown) => void)[] = [];
    let n = 0;
    vi.mocked(invoke).mockImplementation((cmd: string) => {
      if (cmd === "get_status") {
        n++;
        if (n === 2) return new Promise((r) => slow.push(r)); // the tick poll, stays slow
        return Promise.resolve({ ...status, launch_at_login: n === 1 });
      }
      return Promise.resolve(undefined);
    });
    await renderApp(); // poll 1: launch_at_login true
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000); // poll 2 starts and hangs
    });
    await act(async () => {
      fireEvent.click(screen.getByLabelText("Open at login")); // action -> forced poll 3: false
    });
    expect((screen.getByLabelText("Open at login") as HTMLInputElement).checked).toBe(false);
    slow[0]({ ...status, launch_at_login: true }); // stale poll 2 lands late
    await act(async () => {
      await vi.advanceTimersByTimeAsync(0);
    });
    expect((screen.getByLabelText("Open at login") as HTMLInputElement).checked).toBe(false);
  });

  it("show_reveals_token", async () => {
    await renderApp();
    fireEvent.click(screen.getByText("Show"));
    expect(screen.getByText(URL1)).toBeTruthy();
    expect(screen.getByText(URL2)).toBeTruthy();
    fireEvent.click(screen.getByText("Hide"));
    expect(screen.getByText(MASKED1)).toBeTruthy();
  });

  it("copy_link_copies_full_first_url", async () => {
    await renderApp();
    await act(async () => {
      fireEvent.click(screen.getByText("Copy link"));
    });
    expect(writeText).toHaveBeenLastCalledWith(URL1);
  });

  it("paste_at_cursor_is_a_switch_on_the_phone", async () => {
    await renderApp("Phone");
    const paste = screen.getByRole("switch", { name: "Paste at cursor" }) as HTMLInputElement;
    expect(paste.checked).toBe(true);
    expect(screen.queryByLabelText("Save to folder")).toBeNull();
    await act(async () => {
      fireEvent.click(paste);
    });
    expect(invoke).toHaveBeenCalledWith("set_delivery_mode", { mode: "folder" });
    expect(invoke).not.toHaveBeenCalledWith("choose_delivery_folder");
  });

  it("save_to_folder_without_a_folder_shows_downloads", async () => {
    current = { ...status, delivery: { mode: "folder", folder_name: null } };
    await renderApp();
    expect(screen.getByText("Downloads")).toBeTruthy();
    expect(screen.getByText("Change…")).toBeTruthy();
    expect(screen.queryByText("Use Downloads")).toBeNull();
  });

  it("choose_folder_shows_name", async () => {
    vi.mocked(invoke).mockImplementation(async (cmd: string) => {
      if (cmd === "get_status") return current;
      if (cmd === "choose_delivery_folder") {
        // Honest mock: the command itself switches the mode to folder.
        current = { ...current, delivery: { mode: "folder", folder_name: "Receipts" } };
        return "Receipts";
      }
      return undefined;
    });
    current = { ...current, delivery: { mode: "folder", folder_name: null } };
    await renderApp();
    await act(async () => {
      fireEvent.click(screen.getByText("Change…"));
    });
    expect(invoke).toHaveBeenCalledWith("choose_delivery_folder");
    expect(screen.getByText("Receipts")).toBeTruthy();
  });

  it("warning_when_accessibility_missing_in_paste_mode", async () => {
    current = { ...status, permissions: { accessibility: false, notifications: "granted" } };
    await renderApp();
    expect(screen.getByRole("alert").textContent).toContain("Accessibility");
    expect(screen.getByText("After updating SnapToCursor you may need to allow it again.")).toBeTruthy();
  });

  it("no_warning_in_folder_mode_without_accessibility", async () => {
    current = {
      ...status,
      delivery: { mode: "folder", folder_name: null },
      permissions: { accessibility: false, notifications: "granted" },
    };
    await renderApp();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("notifications_denied_shows_warning", async () => {
    current = { ...status, permissions: { accessibility: true, notifications: "denied" } };
    await renderApp();
    expect(screen.getByRole("alert").textContent).toContain("Notifications");
  });

  it("not_determined_shows_no_warning", async () => {
    current = { ...status, permissions: { accessibility: true, notifications: "notdetermined" } };
    await renderApp();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.getByText(/Not asked yet/)).toBeTruthy();
  });

  it("open_settings_button_invokes_command", async () => {
    current = { ...status, permissions: { accessibility: false, notifications: "denied" } };
    await renderApp();
    const alert = screen.getByRole("alert");
    const buttons = alert.querySelectorAll("button");
    expect(buttons.length).toBe(2);
    await act(async () => {
      fireEvent.click(buttons[0]);
    });
    expect(invoke).toHaveBeenCalledWith("open_permission_settings", { which: "accessibility" });
    await act(async () => {
      fireEvent.click(buttons[1]);
    });
    expect(invoke).toHaveBeenCalledWith("open_permission_settings", { which: "notifications" });
  });
});

describe("settings App, pair requests", () => {
  it("shows a phone's request with its code and allows it", async () => {
    current = { ...status, pair_request: { code: "4712", device: "iPhone · Safari" } };
    await renderApp();
    const dialog = screen.getByRole("alertdialog", { name: "Pair a phone?" });
    expect(dialog.textContent).toContain("iPhone · Safari");
    expect(screen.getByLabelText("Pairing code").textContent).toBe("4712");
    vi.mocked(invoke).mockImplementation(async (cmd: string) => {
      if (cmd === "get_status") return current;
      if (cmd === "answer_pair_request") current = { ...current, pair_request: null };
      return undefined;
    });
    await act(async () => {
      fireEvent.click(screen.getByText("Allow"));
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(invoke).toHaveBeenCalledWith("answer_pair_request", { code: "4712", allow: true });
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("Deny answers with allow false", async () => {
    current = { ...status, pair_request: { code: "0042", device: "iPhone" } };
    await renderApp();
    await act(async () => {
      fireEvent.click(screen.getByText("Deny"));
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(invoke).toHaveBeenCalledWith("answer_pair_request", { code: "0042", allow: false });
  });

  it("an answer that no longer applies shows its error", async () => {
    current = { ...status, pair_request: { code: "0042", device: "iPhone" } };
    await renderApp();
    vi.mocked(invoke).mockImplementation(async (cmd: string) => {
      if (cmd === "get_status") return current;
      if (cmd === "answer_pair_request") throw "That pairing request is no longer open. Ask again from the phone.";
      return undefined;
    });
    await act(async () => {
      fireEvent.click(screen.getByText("Allow"));
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(screen.getByText("That pairing request is no longer open. Ask again from the phone.")).toBeTruthy();
  });

  it("no request, no dialog", async () => {
    await renderApp();
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });
});

describe("settings App, folder mode", () => {
  it("with Paste at cursor off, the switch turns it back on and the folder stays", async () => {
    current = { ...status, delivery: { mode: "folder", folder_name: "Shots" } };
    await renderApp("Phone");
    expect(screen.getByText("Shots")).toBeTruthy();
    await act(async () => {
      fireEvent.click(screen.getByRole("switch", { name: "Paste at cursor" }));
    });
    expect(invoke).toHaveBeenCalledWith("set_delivery_mode", { mode: "paste" });
  });

  it("permission rows offer Open Settings only when off", async () => {
    await renderApp();
    expect(screen.queryByText("Open Settings")).toBeNull();
    expect(screen.queryByText("After updating SnapToCursor you may need to allow it again.")).toBeNull();
  });
});

describe("settings App, name on phone", () => {
  it("shows the Mac's own name as the placeholder and saves a typed name on Enter", async () => {
    await renderApp();
    const field = screen.getByLabelText("Name on phone") as HTMLInputElement;
    expect(field.value).toBe("");
    expect(field.placeholder).toBe("MacBook Pro");
    expect(field.maxLength).toBe(30);
    await act(async () => {
      fireEvent.change(field, { target: { value: "  Office  " } });
      fireEvent.keyDown(field, { key: "Enter" });
      fireEvent.blur(field);
    });
    expect(invoke).toHaveBeenCalledWith("set_phone_name", { name: "Office" });
  });

  it("clearing the name goes back to the Mac's own, and an unchanged name saves nothing", async () => {
    current = { ...status, phone_name: { ...status.phone_name, name: "Office", custom: "Office" } };
    await renderApp();
    const field = screen.getByLabelText("Name on phone") as HTMLInputElement;
    expect(field.value).toBe("Office");
    await act(async () => {
      fireEvent.blur(field);
    });
    expect(invoke).not.toHaveBeenCalledWith("set_phone_name", expect.anything());
    await act(async () => {
      fireEvent.change(field, { target: { value: "" } });
      fireEvent.blur(field);
    });
    expect(invoke).toHaveBeenCalledWith("set_phone_name", { name: "" });
  });

  it("shows an agent waiting only while no phone is connected", async () => {
    current = { ...status, agent_request: { kind: "photo", prompt: "Photo of the router" } };
    await renderApp();
    expect(screen.getByText("An agent wants a photo")).toBeTruthy();
    expect(screen.getByText("“Photo of the router”")).toBeTruthy();
    current = { ...current, phone_connected: true };
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(screen.queryByText("An agent wants a photo")).toBeNull();
  });

  it("points a phone that connected before at its Home Screen", async () => {
    await renderApp();
    expect(screen.getByText("Then add the page to your Home Screen to open it in one tap.")).toBeTruthy();
    current = { ...status, phone_seen: true };
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(screen.getByText("Or open SnapToCursor from your phone's Home Screen.")).toBeTruthy();
  });
});

describe("updates", () => {
  it("shows the app version", async () => {
    await renderApp();
    expect(screen.getByText("SnapToCursor 0.1.0")).toBeTruthy();
  });

  it("reports an issue from the footer", async () => {
    await renderApp();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Report an issue" }));
    });
    expect(invoke).toHaveBeenCalledWith("report_issue");
  });

  it("requests a feature from the footer", async () => {
    await renderApp();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Request a feature" }));
    });
    expect(invoke).toHaveBeenCalledWith("request_feature");
  });

  it("offers an available update", async () => {
    current = { ...status, update: { current: "0.1.0", available: "0.2.0", downloading: false } };
    await renderApp();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Update to 0.2.0" }));
    });
    expect(invoke).toHaveBeenCalledWith("install_update");
  });

  it("offers a restart for an update already downloaded", async () => {
    current = {
      ...status,
      update: { current: "0.1.0", available: "0.2.0", downloading: false, ready: true, self_update: true },
    };
    await renderApp();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Restart to update" }));
    });
    expect(invoke).toHaveBeenCalledWith("install_update");
    expect(screen.queryByRole("button", { name: "Update to 0.2.0" })).toBeNull();
  });

  it("shows a download in progress", async () => {
    current = { ...status, update: { current: "0.1.0", available: "0.2.0", downloading: true } };
    await renderApp();
    expect(screen.getByText("Downloading update…")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Update to 0.2.0" })).toBeNull();
  });

  it("a Linux package install offers the download page", async () => {
    current = {
      ...status,
      update: { current: "0.1.0", available: "0.2.0", downloading: false, self_update: false },
    };
    await renderApp();
    expect(screen.getByText("Opens the download page.")).toBeTruthy();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Get 0.2.0" }));
    });
    expect(invoke).toHaveBeenCalledWith("install_update");
  });

  it("shows the version and Check now when up to date", async () => {
    await renderApp("General");
    expect(screen.queryByRole("button", { name: /Update to/ })).toBeNull();
    expect(screen.getByText("Version 0.1.0")).toBeTruthy();
    expect(screen.getByText(/Not checked yet/)).toBeTruthy();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Check now" }));
    });
    expect(invoke).toHaveBeenCalledWith("check_for_updates");
  });

  it("says when it last checked", async () => {
    const now = Math.floor(Date.now() / 1000);
    current = {
      ...status,
      update: { current: "0.1.0", available: null, downloading: false, checked_at: now - 9 * 3600 },
    };
    await renderApp();
    expect(screen.getByText(/Checked 9 hours ago/)).toBeTruthy();
  });

  it("shows a check in progress", async () => {
    current = { ...status, update: { current: "0.1.0", available: null, downloading: false, checking: true } };
    await renderApp();
    expect(screen.getByText("Checking…")).toBeTruthy();
  });

  it("shows a failed check", async () => {
    current = {
      ...status,
      update: { current: "0.1.0", available: null, downloading: false, check_failed: true },
    };
    await renderApp();
    expect(screen.getByText("Couldn't reach GitHub. Try again.")).toBeTruthy();
  });
});

describe("settings App on Linux", () => {
  const linux = { ...status, platform: "linux" };

  it("says PC and your file manager, with no Accessibility row or Windows notes", async () => {
    current = {
      ...linux,
      delivery: { mode: "folder", folder_name: null },
      pairing_urls: [],
      network_public: true,
      permissions: { accessibility: false, notifications: "notdetermined" },
    };
    await renderApp();
    expect(screen.getByText("Show in your file manager")).toBeTruthy();
    expect(screen.getByText("No network address found. Connect this PC to Wi-Fi.")).toBeTruthy();
    expect(screen.queryByText("Accessibility")).toBeNull();
    expect(screen.queryByText("Permissions")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("explains a missing tray icon, and says nothing when the tray works", async () => {
    current = { ...linux, tray_missing: true };
    await renderApp();
    expect(
      screen.getByText(
        "Your desktop can't show SnapToCursor's icon in the top bar. On GNOME, turn on the AppIndicator extension. Everything in the menu is also here.",
      ),
    ).toBeTruthy();
    cleanup();
    current = { ...linux, tray_missing: false };
    await renderApp();
    expect(screen.queryByText(/top bar/)).toBeNull();
  });

  const wayland = (keyboard: string, mode = "paste") => ({
    ...linux,
    session: "wayland",
    delivery: { mode, folder_name: null },
    permissions: { accessibility: true, notifications: "notdetermined", keyboard },
  });

  it("shows Keyboard access on Wayland and asks through open_permission_settings", async () => {
    // Folder mode shows no warning, so the row has the only Allow button.
    current = wayland("not_asked", "folder");
    await renderApp("General");
    expect(screen.getByText("Keyboard access")).toBeTruthy();
    expect(screen.getByText("Not allowed")).toBeTruthy();
    expect(screen.queryByText("Accessibility")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Allow" }));
    });
    expect(invoke).toHaveBeenCalledWith("open_permission_settings", { which: "accessibility" });
  });

  it("explains a refused keyboard and offers to ask again", async () => {
    current = wayland("refused");
    await renderApp();
    expect(
      screen.getByText("Your desktop didn't allow it. Ask again, or press Ctrl+V yourself after each capture."),
    ).toBeTruthy();
    expect(screen.getAllByRole("button", { name: "Ask again" }).length).toBeGreaterThan(0);
  });

  it("shows a granted keyboard as Allowed, with no button or warning", async () => {
    current = wayland("granted");
    await renderApp();
    expect(screen.getByText("Keyboard access")).toBeTruthy();
    expect(screen.getByText("Allowed")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Allow" })).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("warns about the keyboard only in paste mode", async () => {
    current = wayland("not_asked");
    await renderApp();
    expect(screen.getByRole("alert").textContent).toContain("Keyboard access");
    cleanup();
    current = wayland("not_asked", "folder");
    await renderApp();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("has no Accessibility or Keyboard access row on X11", async () => {
    current = {
      ...linux,
      session: "x11",
      permissions: { accessibility: true, notifications: "notdetermined", keyboard: null },
    };
    await renderApp();
    expect(screen.queryByText("Accessibility")).toBeNull();
    expect(screen.queryByText("Keyboard access")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("has no administrator note in paste mode", async () => {
    current = { ...linux };
    await renderApp();
    expect(screen.queryByText(/administrator/)).toBeNull();
  });
});

describe("settings App on Windows", () => {
  const win = { ...status, platform: "windows" };

  it("says PC and File Explorer, and has no Accessibility row", async () => {
    current = { ...win, delivery: { mode: "folder", folder_name: null }, pairing_urls: [] };
    await renderApp();
    expect(screen.getByText("Show in File Explorer")).toBeTruthy();
    expect(screen.getByText("No network address found. Connect this PC to Wi-Fi.")).toBeTruthy();
    expect(screen.queryByText("Accessibility")).toBeNull();
    expect(screen.queryByText("Permissions")).toBeNull();
  });

  it("explains administrator apps in paste mode, with no Accessibility warning", async () => {
    current = { ...win, permissions: { accessibility: false, notifications: "notdetermined" } };
    await renderApp();
    expect(screen.getByText(/Apps running as administrator don't take it/)).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("warns about a Public network and opens the network settings", async () => {
    current = { ...win, network_public: true };
    await renderApp();
    const alert = screen.getByRole("alert");
    expect(alert.textContent).toContain("This Wi-Fi is set to Public");
    await act(async () => {
      fireEvent.click(alert.querySelector("button")!);
    });
    expect(invoke).toHaveBeenCalledWith("open_permission_settings", { which: "network" });
  });

  it("keeps the Mac wording when the app doesn't say", async () => {
    current = { ...status, delivery: { mode: "folder", folder_name: null } };
    await renderApp();
    expect(screen.getByText("Show in Finder")).toBeTruthy();
    expect(screen.queryByText(/administrator/)).toBeNull();
  });
});

describe("settings App, screenshots", () => {
  const shots = {
    supported: true,
    permission: "granted",
    shortcut: "CmdOrCtrl+Shift+1",
    shortcut_error: null as string | null,
  };
  const withShots = { ...status, screenshots: shots };
  beforeEach(() => {
    current = withShots;
  });

  it("screenshots_group_shows_the_shortcut_and_no_goes_to", async () => {
    await renderApp();
    expect(screen.getByText("Screenshots")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Shortcut ⌘⇧1" }).textContent).toBe("⌘⇧1");
    expect(screen.queryByRole("radiogroup", { name: "Screenshots go to" })).toBeNull();
  });

  it("has_no_picker_style_row", async () => {
    await renderApp();
    expect(screen.queryByRole("radiogroup", { name: "Picker style" })).toBeNull();
  });

  it("appearance_follows_the_system_until_light_or_dark_is_chosen", async () => {
    const base = vi.mocked(invoke).getMockImplementation()!;
    vi.mocked(invoke).mockImplementation(async (cmd: string, args?: unknown) =>
      cmd === "get_appearance" ? "dark" : base(cmd, args as never),
    );
    await renderApp("General");
    const group = screen.getByRole("radiogroup", { name: "Appearance" });
    const radio = (n: string) => within(group).getByRole("radio", { name: n }) as HTMLInputElement;
    expect(radio("Dark").checked).toBe(true);
    await act(async () => {
      fireEvent.click(radio("System"));
    });
    expect(radio("System").checked).toBe(true);
    expect(vi.mocked(invoke).mock.calls).toContainEqual(["set_appearance", { appearance: "system" }]);
  });

  it("Language row lists System first and saves the choice", async () => {
    const base = vi.mocked(invoke).getMockImplementation()!;
    vi.mocked(invoke).mockImplementation(async (cmd: string, args?: unknown) =>
      cmd === "get_language"
        ? { setting: "system", resolved: "en", system: "en", available: [{ tag: "en", name: "English" }] }
        : base(cmd, args as never),
    );
    await renderApp("General");
    const select = screen.getByRole("combobox", { name: "Language" }) as HTMLSelectElement;
    expect([...select.options].map((o) => o.textContent)).toEqual(["System (English)", "English"]);
    expect(select.value).toBe("system");
    await act(async () => {
      fireEvent.change(select, { target: { value: "en" } });
    });
    expect(vi.mocked(invoke).mock.calls).toContainEqual(["set_language", { language: "en" }]);
  });

  it("Language row names the OS's language for System, not the one chosen", async () => {
    const base = vi.mocked(invoke).getMockImplementation()!;
    const available = [
      { tag: "en", name: "English" },
      { tag: "sv", name: "Svenska" },
    ];
    vi.mocked(invoke).mockImplementation(async (cmd: string, args?: unknown) =>
      cmd === "get_language" ? { setting: "sv", resolved: "sv", system: "en", available } : base(cmd, args as never),
    );
    await renderApp("General");
    const select = screen.getByRole("combobox", { name: /Language|Språk/ }) as HTMLSelectElement;
    expect(select.options[0].textContent).toBe("System (English)");
    expect(select.value).toBe("sv");
  });

  it("unsupported_mac_shows_the_one_line", async () => {
    current = { ...withShots, screenshots: { ...shots, supported: false, permission: "unsupported" } };
    await renderApp();
    expect(screen.getByText("Screenshots need macOS 14 Sonoma or later.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Shortcut/ })).toBeNull();
    expect(screen.queryByRole("radiogroup", { name: "Screenshots go to" })).toBeNull();
    expect(screen.queryByText("Screen Recording")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("screen_recording_off_warns_and_opens_settings", async () => {
    current = { ...withShots, screenshots: { ...shots, permission: "denied" } };
    await renderApp();
    const alert = screen.getByRole("alert");
    expect(alert.textContent).toContain("Screen Recording is off, so SnapToCursor can't take screenshots.");
    await act(async () => {
      fireEvent.click(within(alert).getByText("Open Settings"));
    });
    expect(invoke).toHaveBeenCalledWith("open_permission_settings", { which: "screen_recording" });
    // The Permissions row says Off and opens the same pane.
    expect(screen.getByText("Screen Recording")).toBeTruthy();
    const buttons = screen.getAllByText("Open Settings");
    vi.mocked(invoke).mockClear();
    await act(async () => {
      fireEvent.click(buttons[buttons.length - 1]);
    });
    expect(invoke).toHaveBeenCalledWith("open_permission_settings", { which: "screen_recording" });
  });

  it("screen recording allowed: the row says so and nothing warns", async () => {
    await renderApp();
    expect(screen.getByText("Screen Recording")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.queryByText("Open Settings")).toBeNull();
  });

  it("recording_a_new_shortcut_calls_set_screenshot_shortcut", async () => {
    await renderApp();
    const recorder = screen.getByRole("button", { name: "Shortcut ⌘⇧1" });
    fireEvent.click(recorder);
    expect(recorder.textContent).toBe("Type a shortcut…");
    // Modifiers alone and keys without ⌘, ⌃ or ⌥ don't make a shortcut.
    fireEvent.keyDown(recorder, { key: "Meta", code: "MetaLeft", metaKey: true });
    fireEvent.keyDown(recorder, { key: "5", code: "Digit5" });
    expect(invoke).not.toHaveBeenCalledWith("set_screenshot_shortcut", expect.anything());
    await act(async () => {
      fireEvent.keyDown(recorder, { key: "%", code: "Digit5", metaKey: true, shiftKey: true });
    });
    expect(invoke).toHaveBeenCalledWith("set_screenshot_shortcut", { shortcut: "CmdOrCtrl+Shift+5" });
  });

  it("Escape stops recording without changing the shortcut", async () => {
    await renderApp();
    const recorder = screen.getByRole("button", { name: "Shortcut ⌘⇧1" });
    fireEvent.click(recorder);
    fireEvent.keyDown(recorder, { key: "Escape", code: "Escape" });
    expect(recorder.textContent).toBe("⌘⇧1");
    expect(invoke).not.toHaveBeenCalledWith("set_screenshot_shortcut", expect.anything());
  });

  it("shortcut_in_use_shows_the_error", async () => {
    // Taken at launch: the saved shortcut isn't registered.
    current = { ...withShots, screenshots: { ...shots, shortcut_error: "That shortcut is in use by another app." } };
    await renderApp();
    expect(screen.getByText("That shortcut is in use by another app.")).toBeTruthy();
    cleanup();
    // Taken when recording a new one: the old one stays, and the error shows under the row.
    current = withShots;
    vi.mocked(invoke).mockImplementation(async (cmd: string) => {
      if (cmd === "get_status") return current;
      if (cmd === "set_screenshot_shortcut") throw "That shortcut is in use by another app.";
      return undefined;
    });
    await renderApp();
    const recorder = screen.getByRole("button", { name: "Shortcut ⌘⇧1" });
    fireEvent.click(recorder);
    await act(async () => {
      fireEvent.keyDown(recorder, { key: "k", code: "KeyK", ctrlKey: true, altKey: true });
    });
    expect(invoke).toHaveBeenCalledWith("set_screenshot_shortcut", { shortcut: "Ctrl+Alt+K" });
    expect(screen.getByText("That shortcut is in use by another app.")).toBeTruthy();
    expect(recorder.textContent).toBe("⌘⇧1");
  });

  it("recording_the_same_shortcut_retries_only_after_it_failed", async () => {
    // Registered: pressing the same shortcut changes nothing.
    await renderApp();
    let recorder = screen.getByRole("button", { name: "Shortcut ⌘⇧1" });
    fireEvent.click(recorder);
    await act(async () => {
      fireEvent.keyDown(recorder, { key: "@", code: "Digit1", metaKey: true, shiftKey: true });
    });
    expect(invoke).not.toHaveBeenCalledWith("set_screenshot_shortcut", expect.anything());
    cleanup();
    // Taken at launch: the same shortcut is tried again.
    current = { ...withShots, screenshots: { ...shots, shortcut_error: "That shortcut is in use by another app." } };
    await renderApp();
    recorder = screen.getByRole("button", { name: "Shortcut ⌘⇧1" });
    fireEvent.click(recorder);
    await act(async () => {
      fireEvent.keyDown(recorder, { key: "@", code: "Digit1", metaKey: true, shiftKey: true });
    });
    expect(invoke).toHaveBeenCalledWith("set_screenshot_shortcut", { shortcut: "CmdOrCtrl+Shift+1" });
  });

  it("Linux has the Screenshots group, without Screen Recording", async () => {
    current = { ...withShots, platform: "linux" };
    await renderApp();
    expect(screen.getByText("Screenshots")).toBeTruthy();
    expect(screen.queryByText("Screen Recording")).toBeNull();
    expect(screen.queryByText(/macOS 14/)).toBeNull();
  });

  it("Linux without a desktop session says so, not macOS", async () => {
    current = { ...withShots, platform: "linux", screenshots: { ...shots, supported: false, permission: "unsupported" } };
    await renderApp();
    expect(screen.getByText("Screenshots need a desktop session.")).toBeTruthy();
    expect(screen.queryByText(/macOS 14/)).toBeNull();
  });

  it("Windows has the Screenshots group, without Screen Recording", async () => {
    current = { ...withShots, platform: "windows" };
    await renderApp();
    expect(screen.getByText("Screenshots")).toBeTruthy();
    expect(screen.queryByText("Screen Recording")).toBeNull();
    expect(screen.queryByText(/macOS 14/)).toBeNull();
  });
});

describe("settings App, screen recordings", () => {
  const rec = {
    supported: true,
    config: {
      shortcut: "CmdOrCtrl+Shift+2",
      format: "mp4",
      start: "countdown",
      countdown_s: 3,
      mic_device: null as string | null,
      last_mic_device: null as string | null,
      computer_audio: false,
      show_clicks: true,
    },
    mic_permission: "not_asked",
    mic_devices: [
      { id: "BuiltInMic", name: "MacBook Pro Microphone" },
      { id: "AirPods", name: "AirPods" },
    ],
  };
  const withRec = { ...status, recording: rec };
  beforeEach(() => {
    current = withRec;
  });

  it("recordings_group_rows", async () => {
    current = { ...withRec, delivery: { mode: "paste", folder_name: "Shots" } };
    await renderApp();
    expect(screen.getByText("Screen recordings")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Shortcut ⌘⇧2" })).toBeTruthy();
    expect(screen.queryByRole("radiogroup", { name: "Recordings go to" })).toBeNull();
    const format = screen.getByRole("radiogroup", { name: "Format" });
    expect((within(format).getByRole("radio", { name: "MP4" }) as HTMLInputElement).checked).toBe(true);
    // One menu: when, and the countdown's length.
    const start = screen.getByRole("combobox", { name: "Start recording" }) as HTMLSelectElement;
    expect(Array.from(start.options).map((o) => o.textContent)).toEqual([
      "Right away",
      "After a 3 s countdown",
      "After a 5 s countdown",
      "After a 10 s countdown",
      "On a key",
    ]);
    expect(start.value).toBe("countdown-3");
    expect(screen.getByText("Press T in the picker to switch")).toBeTruthy();
    expect(screen.getByRole("switch", { name: "Computer audio" })).toBeTruthy();
    const mic = screen.getByRole("combobox", { name: "Microphone" }) as HTMLSelectElement;
    expect(Array.from(mic.options).map((o) => o.textContent)).toEqual([
      "Off",
      "MacBook Pro Microphone",
      "AirPods",
    ]);
    expect(mic.value).toBe("");
    const clicks = screen.getByRole("switch", { name: "Show clicks" }) as HTMLInputElement;
    expect(clicks.checked).toBe(true);
    expect(screen.getByText("Draws a ring where you click into the video. Agents always get the clicks as text.")).toBeTruthy();
  });

  it("start_menu_shows_on_a_key_with_no_separate_countdown_row", async () => {
    current = { ...withRec, recording: { ...rec, config: { ...rec.config, start: "key" } } };
    await renderApp();
    expect((screen.getByRole("combobox", { name: "Start recording" }) as HTMLSelectElement).value).toBe("key");
    expect(screen.queryByText("Count down from")).toBeNull();
  });

  it("recordings_rows_save_each_change", async () => {
    await renderApp();
    const click = async (el: HTMLElement) => {
      await act(async () => {
        fireEvent.click(el);
      });
    };
    await click(within(screen.getByRole("radiogroup", { name: "Format" })).getByRole("radio", { name: "GIF" }));
    expect(invoke).toHaveBeenCalledWith("set_recording_format", { format: "gif" });
    const start = screen.getByRole("combobox", { name: "Start recording" });
    await act(async () => {
      fireEvent.change(start, { target: { value: "countdown-5" } });
    });
    expect(invoke).toHaveBeenCalledWith("set_recording_countdown", { seconds: 5 });
    expect(invoke).toHaveBeenCalledWith("set_recording_start", { start: "countdown" });
    await act(async () => {
      fireEvent.change(start, { target: { value: "key" } });
    });
    expect(invoke).toHaveBeenCalledWith("set_recording_start", { start: "key" });
    await click(screen.getByRole("switch", { name: "Computer audio" }));
    expect(invoke).toHaveBeenCalledWith("set_recording_computer_audio", { enabled: true });
    await click(screen.getByRole("switch", { name: "Show clicks" }));
    expect(invoke).toHaveBeenCalledWith("set_recording_show_clicks", { enabled: false });
    await act(async () => {
      fireEvent.change(screen.getByRole("combobox", { name: "Microphone" }), { target: { value: "AirPods" } });
    });
    expect(invoke).toHaveBeenCalledWith("set_recording_mic_device", { device: "AirPods" });
    await act(async () => {
      fireEvent.change(screen.getByRole("combobox", { name: "Microphone" }), { target: { value: "" } });
    });
    expect(invoke).toHaveBeenCalledWith("set_recording_mic_device", { device: null });
  });

  it("old_macos_shows_one_line", async () => {
    current = { ...withRec, recording: { ...rec, supported: false, mic_devices: [] } };
    await renderApp();
    expect(screen.getByText("Screen recordings")).toBeTruthy();
    expect(screen.getByText("Screen recordings need macOS 15 Sequoia or later.")).toBeTruthy();
    expect(screen.queryByRole("radiogroup", { name: "Format" })).toBeNull();
    expect(screen.queryByRole("combobox", { name: "Microphone" })).toBeNull();
    expect(screen.queryByText("Microphone")).toBeNull();
  });

  it("microphone_permission_row_states", async () => {
    await renderApp("General");
    expect(screen.getByText("Not asked yet")).toBeTruthy();
    expect(screen.getByText("Asked the first time you turn on Mic")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Open Settings" })).toBeNull();
    cleanup();

    current = { ...withRec, recording: { ...rec, mic_permission: "allowed" } };
    await renderApp();
    const labels = screen.getAllByText("Microphone");
    const permissionRow = labels[labels.length - 1].parentElement as HTMLElement;
    expect(within(permissionRow).getByText("Allowed")).toBeTruthy();
    expect(screen.queryByText("Asked the first time you turn on Mic")).toBeNull();
    cleanup();

    current = { ...withRec, recording: { ...rec, mic_permission: "denied" } };
    await renderApp("General");
    expect(screen.queryByText("Asked the first time you turn on Mic")).toBeNull();
    const buttons = screen.getAllByRole("button", { name: "Open Settings" });
    await act(async () => {
      fireEvent.click(buttons[buttons.length - 1]);
    });
    expect(invoke).toHaveBeenCalledWith("recording_open_mic_settings");
  });

  it("denied microphone with a device chosen says recordings have no voice", async () => {
    current = {
      ...withRec,
      recording: { ...rec, mic_permission: "denied", config: { ...rec.config, mic_device: "AirPods" } },
    };
    await renderApp();
    expect(screen.getByText("Microphone access is off; recordings have no voice.")).toBeTruthy();
    expect((screen.getByRole("combobox", { name: "Microphone" }) as HTMLSelectElement).value).toBe("AirPods");
  });

  it("recordings_group_shows_on_windows", async () => {
    current = { ...withRec, platform: "windows" };
    await renderApp();
    expect(screen.getByText("Screen recordings")).toBeTruthy();
    expect(screen.getByRole("switch", { name: "Computer audio" })).toBeTruthy();
    expect(screen.getByRole("combobox", { name: "Microphone" })).toBeTruthy();
    expect(screen.getAllByText("Microphone")).toHaveLength(1);
    expect(screen.queryByText("Asked the first time you turn on Mic")).toBeNull();
  });

  it("old_windows_shows_one_line", async () => {
    current = { ...withRec, platform: "windows", recording: { ...rec, supported: false, mic_devices: [] } };
    await renderApp();
    expect(screen.getByText("Screen recordings")).toBeTruthy();
    expect(screen.getByText("Screen recordings need Windows 10 version 2004 or later.")).toBeTruthy();
    expect(screen.queryByRole("radiogroup", { name: "Format" })).toBeNull();
  });

  const linuxRec = {
    ...rec,
    config: { ...rec.config, shortcut: "Alt+Shift+2" },
    mic_permission: "allowed",
    mic_devices: [{ id: "alsa_input.usb", name: "USB Microphone" }],
    shortcut_error: null as string | null,
  };

  it("recordings_group_shows_on_linux", async () => {
    current = { ...withRec, platform: "linux", recording: linuxRec };
    await renderApp();
    expect(screen.getByText("Screen recordings")).toBeTruthy();
    // The keys read as the test browser shows them (it is no Linux browser).
    expect(screen.getByRole("button", { name: /^Shortcut .*2$/ })).toBeTruthy();
    expect(screen.getByRole("radiogroup", { name: "Format" })).toBeTruthy();
    expect(screen.getByRole("switch", { name: "Computer audio" })).toBeTruthy();
    const mic = screen.getByRole("combobox", { name: "Microphone" }) as HTMLSelectElement;
    expect(Array.from(mic.options).map((o) => o.textContent)).toEqual(["Off", "USB Microphone"]);
    // No Microphone permission row: Linux asks nothing.
    expect(screen.getAllByText("Microphone")).toHaveLength(1);
    expect(screen.queryByText("Asked the first time you turn on Mic")).toBeNull();
    expect(screen.queryByText(/macOS 15/)).toBeNull();
  });

  it("format_reads_webm_without_h264", async () => {
    current = { ...withRec, platform: "linux", recording: { ...linuxRec, video_label: "WebM" } };
    await renderApp();
    const format = screen.getByRole("radiogroup", { name: "Format" });
    const webm = within(format).getByRole("radio", { name: "WebM" }) as HTMLInputElement;
    expect(webm.checked).toBe(true);
    expect(within(format).queryByRole("radio", { name: "MP4" })).toBeNull();
    expect(within(format).getByRole("radio", { name: "GIF" })).toBeTruthy();
  });

  it("linux_unsupported_shows_one_line", async () => {
    current = { ...withRec, platform: "linux", recording: { ...linuxRec, supported: false, mic_devices: [] } };
    await renderApp();
    expect(screen.getByText("Screen recordings")).toBeTruthy();
    expect(
      screen.getByText(
        "Screen recordings need the ScreenCast portal and GStreamer's PipeWire and VP8 plugins (gstreamer1.0-pipewire, gstreamer1.0-plugins-good).",
      ),
    ).toBeTruthy();
    expect(screen.queryByText(/macOS 15/)).toBeNull();
    expect(screen.queryByRole("radiogroup", { name: "Format" })).toBeNull();
    expect(screen.queryByRole("combobox", { name: "Microphone" })).toBeNull();
  });

  it("plasma_x11_says_to_log_in_to_plasma_wayland", async () => {
    const why = "KDE Plasma shares the screen only in a Wayland session: log in to Plasma (Wayland)";
    current = {
      ...withRec,
      platform: "linux",
      recording: { ...linuxRec, supported: false, mic_devices: [], unsupported_reason: why },
    };
    await renderApp();
    expect(screen.getByText(why)).toBeTruthy();
    expect(screen.queryByText(/gstreamer1.0-pipewire/)).toBeNull();
    expect(screen.queryByRole("radiogroup", { name: "Format" })).toBeNull();
  });

  it("linux_without_global_shortcuts_says_to_bind_record", async () => {
    const why =
      "This desktop gives apps no global shortcuts. Use Record Screen in the menu, or add a keyboard shortcut in your desktop's settings that runs: snaptocursor --record";
    current = { ...withRec, platform: "linux", recording: { ...linuxRec, shortcut_error: why } };
    await renderApp();
    expect(screen.getByText(why)).toBeTruthy();
  });
});

describe("shortcut text", () => {
  it("is symbols on the Mac and words on Windows", () => {
    expect(shortcutSymbols("CmdOrCtrl+Shift+1", false)).toBe("⌘⇧1");
    expect(shortcutSymbols("CmdOrCtrl+Shift+1", true)).toBe("Ctrl+Shift+1");
    expect(shortcutSymbols("Super+Alt+KeyA", true, false)).toBe("Win+Alt+A");
    expect(shortcutSymbols("Super+Alt+KeyA", true, true)).toBe("Super+Alt+A");
    expect(shortcutSymbols("Alt+Shift+1", true, true)).toBe("Alt+Shift+1");
    expect(shortcutSymbols("Ctrl+ArrowUp", false)).toBe("⌃↑");
  });

  it("records Ctrl as the main modifier on Windows", () => {
    const press = { key: "@", code: "Digit1", metaKey: false, ctrlKey: true, altKey: false, shiftKey: true };
    expect(shortcutFromKey(press, true)).toBe("CmdOrCtrl+Shift+1");
    expect(shortcutFromKey(press, false)).toBe("Ctrl+Shift+1");
    expect(shortcutFromKey({ ...press, ctrlKey: false, metaKey: true }, true)).toBe("Super+Shift+1");
    expect(shortcutFromKey({ ...press, ctrlKey: false, metaKey: true }, false)).toBe("CmdOrCtrl+Shift+1");
    expect(shortcutFromKey({ ...press, ctrlKey: false }, true)).toBeNull();
  });
});
