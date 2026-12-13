import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ConnectionState, PendingRequest } from "../src/api";
import type { DeliveryResult, DeliverySettings } from "../src/errors";

vi.mock("../src/api", () => ({
  connectEvents: vi.fn(),
  uploadCapture: vi.fn(),
  uploadFreeCapture: vi.fn(),
  putDelivery: vi.fn(),
  getDelivery: vi.fn(),
  decline: vi.fn(),
}));
vi.mock("../src/session", () => ({
  wasRevoked: vi.fn(() => false),
  askToPair: vi.fn(),
  awaitPairAnswer: vi.fn(),
}));
vi.mock("../src/build", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../src/build")>()),
  reloadFor: vi.fn(),
}));
import App from "../src/App";
import { reloadFor } from "../src/build";
import { connectEvents, decline, getDelivery, putDelivery, uploadCapture, uploadFreeCapture } from "../src/api";
import { askToPair, awaitPairAnswer, wasRevoked } from "../src/session";
import { ApiError } from "../src/errors";

const photoReq: PendingRequest = {
  id: "abc12345",
  kind: "photo",
  prompt: "the whiteboard",
  max_seconds: null,
  frames: 1,
  created_at: "2026-12-01T10:00:00Z",
};
const videoReq: PendingRequest = { ...photoReq, id: "vid", kind: "video", prompt: "the error blinking", max_seconds: 10 };
const NO_FOLDER = "No Downloads folder found. Choose a folder in SnapToCursor's Settings.";
const HINT = /Send a photo, video or file to your Mac\. When an agent asks for one, it shows up here\./;

let push: (p: PendingRequest[]) => void;
let setConn: (s: ConnectionState) => void;
let setDelivery: (d: DeliverySettings) => void;
let announceBuild: (b: string) => void;

beforeEach(() => {
  vi.mocked(connectEvents).mockImplementation((onPending, onState, onDelivery, onBuild) => {
    push = onPending;
    setConn = onState;
    setDelivery = onDelivery ?? (() => {});
    announceBuild = onBuild ?? (() => {});
    return () => {};
  });
  URL.createObjectURL = vi.fn(() => "blob:preview");
  URL.revokeObjectURL = vi.fn();
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.resetAllMocks();
});

/** Renders the page connected, with these requests pending. */
function setup(pending: PendingRequest[] = []) {
  render(<App />);
  act(() => setConn("connected"));
  act(() => push(pending));
}

const input = (kind: "photo" | "video") =>
  document.querySelector(`input[type=file][accept='${kind === "photo" ? "image/*" : "video/*"}']`) as HTMLInputElement;
const photo = () => new File(["x"], "a.jpg", { type: "image/jpeg" });
function pickPhoto(file = photo()) {
  fireEvent.change(input("photo"), { target: { files: [file] } });
  return file;
}
function pickVideo() {
  const file = new File(["x"], "v.mov", { type: "video/quicktime" });
  fireEvent.change(input("video"), { target: { files: [file] } });
  return file;
}
function respond(delivery: Partial<DeliveryResult>) {
  vi.mocked(uploadFreeCapture).mockResolvedValue({
    id: "c1",
    kind: "photo",
    delivery: { mode: "paste", result: "pasted", ...delivery } as DeliveryResult,
  });
}

describe("shutter buttons", () => {
  it("are always there, open the rear camera, and carry their names", () => {
    setup();
    expect(screen.getByText(HINT)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Take photo" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Record video" })).toBeTruthy();
    expect(input("photo").getAttribute("capture")).toBe("environment");
    expect(input("video").getAttribute("capture")).toBe("environment");
    expect(input("photo").closest("label")).not.toBeNull();
  });

  it("put Photo in the middle, Video to its left, File to its right", () => {
    setup();
    const order = screen.getAllByRole("button").map((b) => b.getAttribute("aria-label"));
    expect(order.filter((n) => n && /photo|video|file/i.test(n))).toEqual(["Record video", "Take photo", "Choose file"]);
  });

  it.each(["reconnecting", "unpaired"] as const)("are off when %s", (state) => {
    render(<App />);
    act(() => setConn(state));
    for (const el of document.querySelectorAll("input[type=file]")) expect((el as HTMLInputElement).disabled).toBe(true);
  });
});

describe("an agent's request", () => {
  it("shows the prompt and a video length hint; the matching button answers it", () => {
    setup([videoReq]);
    expect(screen.getByText("the error blinking")).toBeTruthy();
    expect(screen.getByText(/about 10 s/)).toBeTruthy();
    expect(screen.getByText("Answer")).toBeTruthy();
    expect(screen.getByText("Photo")).toBeTruthy();
  });

  it("picking a photo sends it to the request at once, with progress", async () => {
    let report: (pct: number) => void = () => {};
    let finish: () => void = () => {};
    vi.mocked(uploadCapture).mockImplementation(
      (_id, _file, onProgress) =>
        new Promise<void>((resolve) => {
          report = onProgress;
          finish = resolve;
        }),
    );
    setup([photoReq]);
    const file = pickPhoto();
    expect(screen.queryByRole("button", { name: "Send" })).toBeNull();
    expect(uploadCapture).toHaveBeenCalledWith("abc12345", file, expect.any(Function), expect.any(AbortSignal), expect.any(Function));
    expect(uploadFreeCapture).not.toHaveBeenCalled();
    expect(screen.getByRole("img").getAttribute("src")).toBe("blob:preview");
    expect(screen.getByRole("button", { name: "Cancel" })).toBeTruthy();
    act(() => report(42));
    expect(screen.getByText("Sending… 42%")).toBeTruthy();
    act(() => finish());
    await waitFor(() => expect(screen.getByText("Sent to the agent")).toBeTruthy());
    expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
  });

  it("the other buttons answer it too", async () => {
    setup([photoReq]);
    const file = pickVideo();
    expect(uploadCapture).toHaveBeenCalledWith("abc12345", file, expect.any(Function), expect.any(AbortSignal), expect.any(Function));
    expect(uploadFreeCapture).not.toHaveBeenCalled();
    await waitFor(() => expect(screen.getByText("Sent to the agent")).toBeTruthy());
  });

  it("still shows Sent to the agent when SSE drops the request before the upload resolves", async () => {
    let finish: () => void = () => {};
    vi.mocked(uploadCapture).mockImplementation(() => new Promise<void>((r) => (finish = r)));
    setup([photoReq]);
    pickPhoto();
    act(() => push([]));
    act(() => finish());
    await waitFor(() => expect(screen.getByText("Sent to the agent")).toBeTruthy());
  });

  it("Cancel aborts and puts the request back", async () => {
    let signal: AbortSignal | undefined;
    let report: (pct: number) => void = () => {};
    let fail: (e: unknown) => void = () => {};
    vi.mocked(uploadCapture).mockImplementation(
      (_id, _file, onProgress, s) =>
        new Promise<void>((_resolve, reject) => {
          signal = s;
          report = onProgress;
          fail = reject;
        }),
    );
    setup([photoReq]);
    pickPhoto();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(signal?.aborted).toBe(true);
    // The aborted XHR still settles and may report late; neither may disturb the reset page.
    act(() => report(80));
    await act(async () => fail(new DOMException("Upload cancelled", "AbortError")));
    expect(screen.getByRole("button", { name: "Take photo" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Decline" })).toBeTruthy();
    expect(screen.queryByText(/Sending…/)).toBeNull();
    expect(screen.queryByRole("img")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(URL.revokeObjectURL).toHaveBeenCalledWith("blob:preview");
  });

  it("a failed upload offers Try again, and Retake on the button", async () => {
    vi.mocked(uploadCapture).mockRejectedValueOnce(new ApiError({ network: true })).mockResolvedValueOnce();
    setup([photoReq]);
    const file = pickPhoto();
    await waitFor(() => expect(screen.getByRole("alert").textContent).toMatch("Can't reach your Mac"));
    expect(screen.getByText("Retake")).toBeTruthy();
    expect(screen.getByText("the whiteboard")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(screen.getByText("Sent to the agent")).toBeTruthy());
    expect(uploadCapture).toHaveBeenCalledTimes(2);
    expect(vi.mocked(uploadCapture).mock.calls[1][1]).toBe(file);
  });

  it("while the computer is out of reach it says sending waits, and goes on", async () => {
    let report: (pct: number) => void = () => {};
    let wait: (waiting: boolean) => void = () => {};
    let finish: () => void = () => {};
    vi.mocked(uploadCapture).mockImplementation(
      (_id, _file, onProgress, _signal, onWaiting) =>
        new Promise<void>((resolve) => {
          report = onProgress;
          wait = onWaiting!;
          finish = resolve;
        }),
    );
    setup([photoReq]);
    pickPhoto();
    act(() => report(40));
    act(() => wait(true));
    expect(screen.getByText("Waiting for the network…")).toBeTruthy();
    expect(screen.getByText("40% is already on your Mac. Sending continues on its own.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Cancel" })).toBeTruthy();
    act(() => wait(false));
    expect(screen.queryByText("Waiting for the network…")).toBeNull();
    expect(screen.getByText("Sending… 40%")).toBeTruthy();
    act(() => finish());
    await waitFor(() => expect(screen.getByText("Sent to the agent")).toBeTruthy());
  });

  it("after 10 minutes out of reach it offers Send again, from the same file", async () => {
    vi.mocked(uploadCapture).mockRejectedValueOnce(new ApiError({ expired: true })).mockResolvedValueOnce();
    setup([photoReq]);
    const file = pickPhoto();
    await waitFor(() => expect(screen.getByRole("alert").textContent).toBe("Couldn't finish sending"));
    expect(screen.getByText("Your Mac was out of reach for more than 10 minutes.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Send again" }));
    await waitFor(() => expect(screen.getByText("Sent to the agent")).toBeTruthy());
    expect(uploadCapture).toHaveBeenCalledTimes(2);
    expect(vi.mocked(uploadCapture).mock.calls[1][1]).toBe(file);
  });

  it("shows the 409 copy when the request was already answered", async () => {
    vi.mocked(uploadCapture).mockRejectedValue(new ApiError({ status: 409 }));
    setup([photoReq]);
    pickPhoto();
    await waitFor(() => expect(screen.getByText("This request was already answered.")).toBeTruthy());
  });

  it("an over-limit file never uploads", () => {
    setup([photoReq]);
    const big = new File(["x"], "big.jpg", { type: "image/jpeg" });
    Object.defineProperty(big, "size", { value: 1_073_741_825 });
    pickPhoto(big);
    expect(screen.getByText("That file is too big (limit 1 GB).")).toBeTruthy();
    expect(uploadCapture).not.toHaveBeenCalled();
    expect(screen.queryByText(/Sending…/)).toBeNull();
  });

  it("Decline opens a reason field; confirming calls decline(id, reason)", async () => {
    vi.mocked(decline).mockResolvedValue();
    setup([photoReq]);
    expect(screen.queryByLabelText("Reason (optional)")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Decline" }));
    expect(decline).not.toHaveBeenCalled();
    fireEvent.change(screen.getByLabelText("Reason (optional)"), { target: { value: "not now" } });
    fireEvent.click(screen.getByRole("button", { name: "Decline" }));
    await waitFor(() => expect(decline).toHaveBeenCalledWith("abc12345", "not now"));
    await waitFor(() => expect(screen.getByText("Declined")).toBeTruthy());
  });

  it("a touch on Decline declines on release, once, even with the click that follows", async () => {
    vi.mocked(decline).mockResolvedValue();
    setup([photoReq]);
    fireEvent.click(screen.getByRole("button", { name: "Decline" }));
    const confirm = screen.getByRole("button", { name: "Decline" });
    fireEvent.pointerUp(confirm, { pointerType: "touch" });
    fireEvent.click(confirm);
    await waitFor(() => expect(screen.getByText("Declined")).toBeTruthy());
    expect(decline).toHaveBeenCalledTimes(1);
  });

  it("the capture buttons step aside while a reason is typed", () => {
    setup([photoReq]);
    fireEvent.click(screen.getByRole("button", { name: "Decline" }));
    const field = screen.getByLabelText("Reason (optional)");
    act(() => field.focus());
    expect(screen.queryByRole("button", { name: "Take photo" })).toBeNull();
    act(() => field.blur());
    expect(screen.getByRole("button", { name: "Take photo" })).toBeTruthy();
  });

  it("Enter in the reason field declines", async () => {
    vi.mocked(decline).mockResolvedValue();
    setup([photoReq]);
    fireEvent.click(screen.getByRole("button", { name: "Decline" }));
    const field = screen.getByLabelText("Reason (optional)");
    fireEvent.change(field, { target: { value: "blurry" } });
    fireEvent.submit(field.closest("form")!);
    await waitFor(() => expect(decline).toHaveBeenCalledWith("abc12345", "blurry"));
  });

  it("Keep closes the reason field without declining", () => {
    setup([photoReq]);
    fireEvent.click(screen.getByRole("button", { name: "Decline" }));
    fireEvent.click(screen.getByRole("button", { name: "Keep" }));
    expect(screen.queryByLabelText("Reason (optional)")).toBeNull();
    expect(decline).not.toHaveBeenCalled();
  });

  it("decline after a failed upload leaves only Declined", async () => {
    vi.mocked(uploadCapture).mockRejectedValue(new ApiError({ network: true }));
    vi.mocked(decline).mockResolvedValue(undefined);
    setup([photoReq]);
    pickPhoto();
    await waitFor(() => expect(screen.getByRole("button", { name: "Try again" })).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "Decline" }));
    fireEvent.click(screen.getByRole("button", { name: "Decline" }));
    await waitFor(() => expect(screen.getByText("Declined")).toBeTruthy());
    expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
    expect(screen.queryByRole("img")).toBeNull();
    expect(URL.revokeObjectURL).toHaveBeenCalledWith("blob:preview");
  });

  it("a request whose upload failed, dropped from pending, shows the 404 copy", async () => {
    vi.mocked(uploadCapture).mockRejectedValue(new ApiError({ network: true }));
    setup([photoReq]);
    pickPhoto();
    await waitFor(() => expect(screen.getByRole("button", { name: "Try again" })).toBeTruthy());
    act(() => push([]));
    expect(screen.getByText("This request is gone — the agent may have stopped waiting.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(screen.getByText(HINT)).toBeTruthy();
  });

  it("the capture buttons come back when the request goes away while a reason is typed", () => {
    // WebKit fires no blur when a focused field is removed, so the page cannot wait for one.
    setup([photoReq, videoReq]);
    fireEvent.click(screen.getByRole("button", { name: "Decline" }));
    act(() => screen.getByLabelText("Reason (optional)").focus());
    expect(screen.queryByRole("button", { name: "Take photo" })).toBeNull();
    act(() => push([videoReq]));
    expect(screen.queryByLabelText("Reason (optional)")).toBeNull();
    expect(screen.getByRole("button", { name: "Take photo" })).toBeTruthy();
  });

  it("the Decline and Keep buttons scroll above the keyboard while a reason is typed", () => {
    // iOS scrolls only the focused field above the keyboard, which left the buttons under it
    // (and under Chrome's keyboard toolbar, whose card button a tap there opens).
    const listeners: Record<string, () => void> = {};
    const vv = {
      height: 800,
      offsetTop: 0,
      addEventListener: (type: string, fn: () => void) => (listeners[type] = fn),
      removeEventListener: (type: string) => delete listeners[type],
    };
    vi.stubGlobal("visualViewport", vv);
    const scrollBy = vi.fn();
    vi.stubGlobal("scrollBy", scrollBy);
    try {
      setup([photoReq]);
      fireEvent.click(screen.getByRole("button", { name: "Decline" }));
      const keep = screen.getByRole("button", { name: "Keep" });
      const row = keep.parentElement!;
      row.getBoundingClientRect = () => ({ top: 359, bottom: 404 }) as DOMRect;
      act(() => screen.getByLabelText("Reason (optional)").focus());
      expect(scrollBy).not.toHaveBeenCalled(); // the buttons fit: nothing to do
      vv.height = 354; // the keyboard comes up
      act(() => listeners.resize());
      expect(scrollBy).toHaveBeenCalledWith({ top: 404 + 12 - 354 });
      act(() => screen.getByLabelText("Reason (optional)").blur());
      expect(listeners.resize).toBeUndefined();
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("the reason field asks the browser not to offer saved cards or addresses", () => {
    setup([photoReq]);
    fireEvent.click(screen.getByRole("button", { name: "Decline" }));
    expect(screen.getByLabelText("Reason (optional)").getAttribute("autocomplete")).toBe("off");
  });

  it("shows how many requests wait", () => {
    setup([photoReq, videoReq]);
    expect(screen.getByText("1 of 2")).toBeTruthy();
    expect(screen.getByText("the whiteboard")).toBeTruthy();
    expect(screen.queryByText("the error blinking")).toBeNull();
  });
});

describe("captures you send", () => {
  it("a photo with no request goes to /api/captures", async () => {
    respond({});
    setup();
    pickPhoto();
    await waitFor(() => expect(uploadFreeCapture).toHaveBeenCalledTimes(1));
    expect(vi.mocked(uploadFreeCapture).mock.calls[0][0].name).toBe("a.jpg");
    expect(uploadCapture).not.toHaveBeenCalled();
  });

  it.each([
    [{ result: "pasted", app: "Cursor" }, "Pasted into Cursor"],
    [
      { result: "copied", reason: "not_trusted" },
      "Copied on your Mac. Press ⌘V to paste it, or allow Accessibility on your Mac, click where it goes, and tap Paste again.",
    ],
    [{ result: "copied", reason: "no_target" }, "Copied on your Mac. Press ⌘V to paste."],
    [{ result: "copied", reason: "locked" }, "Copied on your Mac. Unlock it and press ⌘V to paste."],
    [{ mode: "folder", result: "saved", folder: "Downloads" }, "Saved to Downloads"],
    [{ mode: "folder", result: "copied", folder: "Downloads" }, "Saved to Downloads and copied"],
  ] as [Partial<DeliveryResult>, string][])("shows what the Mac did: %o", async (delivery, copy) => {
    respond(delivery);
    setup();
    pickPhoto();
    await waitFor(() => expect(screen.getByText(copy)).toBeTruthy());
  });

  it.each([
    [{ result: "failed", message: "Permission denied." }, "Permission denied."],
    [{ mode: "folder", result: "failed", message: NO_FOLDER }, NO_FOLDER],
  ] as [Partial<DeliveryResult>, string][])(
    "a failed delivery shows the Mac's words and Try again, which sends it again: %o",
    async (delivery, copy) => {
      respond(delivery);
      setup();
      pickPhoto();
      await waitFor(() => expect(screen.getByRole("alert").textContent).toBe(copy));
      expect(screen.queryByText(/captures folder/)).toBeNull();
      respond({ mode: "folder", result: "saved", folder: "Downloads" });
      fireEvent.click(screen.getByRole("button", { name: "Try again" }));
      await waitFor(() => expect(screen.getByText("Saved to Downloads")).toBeTruthy());
      expect(uploadFreeCapture).toHaveBeenCalledTimes(2);
    },
  );

  it("clears the confirmation after 4 s", async () => {
    vi.useFakeTimers();
    respond({ result: "pasted", app: "Cursor" });
    setup();
    pickPhoto();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(screen.getByText("Pasted into Cursor")).toBeTruthy();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(4000);
    });
    expect(screen.queryByText("Pasted into Cursor")).toBeNull();
    expect(screen.getByText(HINT)).toBeTruthy();
  });

  it("keeps a result that asks for action until OK is tapped", async () => {
    vi.useFakeTimers();
    respond({ result: "copied", reason: "no_target" });
    setup();
    pickPhoto();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(60_000);
    });
    const text = "Copied on your Mac. Press ⌘V to paste.";
    expect(screen.getByText(text)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "OK" }));
    expect(screen.queryByText(text)).toBeNull();
    expect(screen.getByText(HINT)).toBeTruthy();
  });

  it("Paste again sends the same photo once Accessibility is allowed", async () => {
    respond({ result: "copied", reason: "not_trusted" });
    setup();
    pickPhoto();
    const again = await screen.findByRole("button", { name: "Paste again" });
    expect(screen.getByRole("button", { name: "OK" })).toBeTruthy();
    respond({ result: "pasted", app: "Cursor" });
    fireEvent.click(again);
    await waitFor(() => expect(screen.getByText("Pasted into Cursor")).toBeTruthy());
    expect(uploadFreeCapture).toHaveBeenCalledTimes(2);
    expect(vi.mocked(uploadFreeCapture).mock.calls[1][0]).toBe(vi.mocked(uploadFreeCapture).mock.calls[0][0]);
  });

  it("other copied results have no Paste again", async () => {
    respond({ result: "copied", reason: "no_target" });
    setup();
    pickPhoto();
    await screen.findByRole("button", { name: "OK" });
    expect(screen.queryByRole("button", { name: "Paste again" })).toBeNull();
  });

  it("keeps a paste with a note, and a plain paste has no OK", async () => {
    vi.useFakeTimers();
    respond({ result: "pasted", app: "Notepad", message: "It went as a file." });
    setup();
    pickPhoto();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10_000);
    });
    expect(screen.getByText("Pasted into Notepad. It went as a file.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "OK" })).toBeTruthy();
  });

  it("a new capture during the confirmation is not cut short by its timer", async () => {
    vi.useFakeTimers();
    respond({ result: "pasted", app: "Cursor" });
    setup();
    pickPhoto();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(3000);
    });
    let finish: (v: unknown) => void = () => {};
    vi.mocked(uploadFreeCapture).mockImplementation(() => new Promise((r) => (finish = r)));
    pickPhoto();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(screen.getByText("Sending… 0%")).toBeTruthy();
    finish({ id: "c2", kind: "photo", delivery: { mode: "paste", result: "pasted", app: "Cursor" } });
  });

  it("offers Try again after a failed upload", async () => {
    vi.mocked(uploadFreeCapture).mockRejectedValueOnce(new ApiError({ network: true }));
    respond({ result: "pasted", app: "Cursor" });
    setup();
    pickPhoto();
    await waitFor(() => expect(screen.getByRole("button", { name: "Try again" })).toBeTruthy());
    expect(screen.getByText("Retake")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(screen.getByText("Pasted into Cursor")).toBeTruthy());
  });

  it("shows the free-upload 415 copy", async () => {
    vi.mocked(uploadFreeCapture).mockRejectedValue(new ApiError({ status: 415 }));
    setup();
    pickPhoto();
    await waitFor(() => expect(screen.getByRole("alert").textContent).toBe("That's not a photo or video."));
  });

  it("the other button waits while one capture sends", () => {
    vi.mocked(uploadFreeCapture).mockImplementation(() => new Promise(() => {}));
    setup();
    pickPhoto();
    expect(input("video").disabled).toBe(true);
  });
});

const fileInput = () => screen.getByRole("button", { name: "Choose file" }).querySelector("input[type=file]") as HTMLInputElement;
const pdf = () => new File(["x"], "report.pdf", { type: "application/pdf" });

describe("the File button", () => {
  it("opens the picker, not the camera", () => {
    setup();
    expect(screen.getByRole("button", { name: "Choose file" })).toBeTruthy();
    expect(screen.getByText("File")).toBeTruthy();
    expect(fileInput().hasAttribute("accept")).toBe(false);
    expect(fileInput().hasAttribute("capture")).toBe(false);
    expect(input("photo").getAttribute("accept")).toBe("image/*");
    expect(input("photo").getAttribute("capture")).toBe("environment");
    expect(input("video").getAttribute("accept")).toBe("video/*");
    expect(input("video").getAttribute("capture")).toBe("environment");
  });

  it("sends a PDF to /api/captures, shows its name, and is the button that cancels", async () => {
    vi.mocked(uploadFreeCapture).mockImplementation(() => new Promise(() => {}));
    setup();
    fireEvent.change(fileInput(), { target: { files: [pdf()] } });
    expect(uploadFreeCapture).toHaveBeenCalled();
    expect(screen.getByText("report.pdf")).toBeTruthy();
    expect(screen.getAllByRole("button", { name: "Cancel" })).toHaveLength(1);
    expect(screen.queryByRole("button", { name: "Choose file" })).toBeNull();
    expect(input("photo").disabled).toBe(true);
    expect(input("video").disabled).toBe(true);
  });

  it("answers an open request, e.g. with a screenshot taken earlier", () => {
    vi.mocked(uploadCapture).mockImplementation(() => new Promise(() => {}));
    setup([photoReq]);
    const shot = new File(["x"], "shot.png", { type: "image/png" });
    fireEvent.change(fileInput(), { target: { files: [shot] } });
    expect(uploadCapture).toHaveBeenCalledWith("abc12345", shot, expect.any(Function), expect.any(AbortSignal), expect.any(Function));
    expect(uploadFreeCapture).not.toHaveBeenCalled();
  });
});

describe("Paste at cursor", () => {
  const sw = () => screen.getByRole("switch", { name: "Paste at cursor" }) as HTMLButtonElement;

  it("is a switch, on by default, saying it also saves to Downloads", () => {
    setup();
    expect(sw().getAttribute("aria-checked")).toBe("true");
    expect(screen.queryByRole("radio")).toBeNull();
    expect(screen.getByText("Pasted where your Mac's cursor is, and saved to Downloads")).toBeTruthy();
  });

  it("switches off with one tap: saved and copied", async () => {
    vi.mocked(putDelivery).mockResolvedValue({ mode: "folder", folder_name: null });
    setup();
    fireEvent.click(sw());
    await waitFor(() => expect(putDelivery).toHaveBeenCalledWith("folder"));
    await waitFor(() => expect(sw().getAttribute("aria-checked")).toBe("false"));
    expect(screen.getByText("Saved to Downloads on your Mac and copied, ready to paste")).toBeTruthy();
  });

  it("reverts and shows the error when the PUT fails", async () => {
    vi.mocked(putDelivery).mockRejectedValue(new ApiError({ network: true }));
    vi.mocked(getDelivery).mockResolvedValue({ mode: "paste", folder_name: null });
    setup();
    fireEvent.click(sw());
    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("Can't reach your Mac"));
    expect(sw().getAttribute("aria-checked")).toBe("true");
  });

  it("follows the Mac's delivery events, folder name included", () => {
    setup();
    act(() => setDelivery({ mode: "folder", folder_name: "Shots" }));
    expect(sw().getAttribute("aria-checked")).toBe("false");
    expect(screen.getByText("Saved to Shots on your Mac and copied, ready to paste")).toBeTruthy();
  });

  it("while a request is open, says everything sends to the agent, and comes back once it is gone", () => {
    setup([videoReq]);
    expect(screen.queryByRole("switch", { name: "Paste at cursor" })).toBeNull();
    expect(screen.getByText("Sends to the agent")).toBeTruthy();
    act(() => push([]));
    expect(sw()).toBeTruthy();
  });

  it("is off while the PUT is pending and while offline", async () => {
    let finish: (d: DeliverySettings) => void = () => {};
    vi.mocked(putDelivery).mockImplementation(() => new Promise((r) => (finish = r)));
    setup();
    fireEvent.click(sw());
    expect(sw().disabled).toBe(true);
    await act(async () => finish({ mode: "folder", folder_name: null }));
    expect(sw().disabled).toBe(false);
    act(() => setConn("reconnecting"));
    expect(sw().disabled).toBe(true);
  });
});

describe("pairing", () => {
  const ticket = { id: "secret", code: "4712" };

  function unpaired(revoked: boolean) {
    vi.mocked(wasRevoked).mockReturnValue(revoked);
    render(<App />);
    act(() => setConn("unpaired"));
  }

  it("a phone the computer forgot says so and offers to ask the Mac", () => {
    unpaired(true);
    expect(screen.getByText("This phone isn't paired anymore.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Ask your Mac to pair" })).toBeTruthy();
    expect(screen.getByText(/scan the QR code in SnapToCursor's Settings/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Take photo" })).toBeNull();
  });

  it("a phone never paired says not paired yet", () => {
    unpaired(false);
    expect(screen.getByText("This phone isn't paired yet.")).toBeTruthy();
  });

  it("asking shows the code, and an allow reloads the page with the new key", async () => {
    const reload = vi.fn();
    Object.defineProperty(window, "location", { value: { ...window.location, reload }, configurable: true });
    vi.mocked(askToPair).mockResolvedValue(ticket);
    let answer!: (a: "allowed") => void;
    vi.mocked(awaitPairAnswer).mockReturnValue(new Promise((r) => (answer = r)));
    unpaired(true);
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Ask your Mac to pair" })));
    expect(screen.getByLabelText("Pairing code").textContent).toBe("4712");
    expect(awaitPairAnswer).toHaveBeenCalledWith(ticket, expect.any(AbortSignal));
    await act(async () => answer("allowed"));
    expect(screen.getByText("Paired")).toBeTruthy();
    expect(reload).toHaveBeenCalled();
  });

  it.each([
    ["denied", "Your Mac didn't allow this phone."],
    ["gone", "Nobody answered on your Mac in time."],
  ] as const)("%s offers to ask again", async (result, text) => {
    vi.mocked(askToPair).mockResolvedValue(ticket);
    vi.mocked(awaitPairAnswer).mockResolvedValue(result);
    unpaired(true);
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Ask your Mac to pair" })));
    expect(screen.getByText(text)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Ask again" })).toBeTruthy();
  });

  it("an unreachable Mac says so", async () => {
    vi.mocked(askToPair).mockRejectedValue(new ApiError({ network: true }));
    unpaired(true);
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Ask your Mac to pair" })));
    expect(screen.getByText(/Can't reach your Mac/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Ask again" })).toBeTruthy();
  });

  it("an old Mac app says to update, not that an upload failed", async () => {
    vi.mocked(askToPair).mockRejectedValue(new ApiError({ status: 405 }));
    unpaired(true);
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Ask your Mac to pair" })));
    expect(screen.getByText(/too old to pair this way/)).toBeTruthy();
    expect(screen.queryByText(/Upload failed/)).toBeNull();
  });

  it("Cancel goes back without waiting", async () => {
    vi.mocked(askToPair).mockResolvedValue(ticket);
    vi.mocked(awaitPairAnswer).mockReturnValue(new Promise(() => {}));
    unpaired(true);
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Ask your Mac to pair" })));
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.getByRole("button", { name: "Ask your Mac to pair" })).toBeTruthy();
    const signal = vi.mocked(awaitPairAnswer).mock.calls[0][1] as AbortSignal;
    expect(signal.aborted).toBe(true);
  });
});

describe("App, which Mac", () => {
  afterEach(() => document.head.querySelector('meta[name="snaptocursor-mac"]')?.remove());

  it("shows the Mac's name from the page next to the title, leaving the badge as it was", () => {
    const meta = document.createElement("meta");
    meta.name = "snaptocursor-mac";
    meta.content = "Office iMac";
    document.head.append(meta);
    render(<App />);
    act(() => setConn("connected"));
    expect(screen.getByLabelText("Mac: Office iMac").textContent).toBe("Office iMac");
    expect(screen.getByRole("status").textContent).toBe("Connected");
  });

  it("shows no name when the page carries none", () => {
    render(<App />);
    expect(screen.queryByLabelText(/^Mac:/)).toBeNull();
  });
});

describe("App, after the computer's app is updated", () => {
  beforeEach(() => {
    const meta = document.createElement("meta");
    meta.name = "snaptocursor-build";
    meta.content = "old";
    document.head.append(meta);
  });
  afterEach(() => {
    document.head.querySelector('meta[name="snaptocursor-build"]')?.remove();
    sessionStorage.clear();
  });

  it("reloads right away when nothing is in progress", () => {
    setup();
    act(() => announceBuild("new"));
    expect(reloadFor).toHaveBeenCalledWith("new");
  });

  it("stays on the build it was served", () => {
    setup();
    act(() => announceBuild("old"));
    expect(reloadFor).not.toHaveBeenCalled();
  });

  it("waits for a send to finish before reloading", async () => {
    let finish: () => void = () => {};
    vi.mocked(uploadCapture).mockImplementation(() => new Promise<void>((r) => (finish = r)));
    setup([photoReq]);
    pickPhoto();
    act(() => announceBuild("new"));
    expect(reloadFor).not.toHaveBeenCalled();
    act(() => finish());
    await waitFor(() => expect(screen.getByText("Sent to the agent")).toBeTruthy());
    expect(reloadFor).not.toHaveBeenCalled();
    // The confirmation lingers, then the card leaves; only then does the page reload.
    await waitFor(() => expect(reloadFor).toHaveBeenCalledWith("new"), { timeout: 6000 });
  });
});
