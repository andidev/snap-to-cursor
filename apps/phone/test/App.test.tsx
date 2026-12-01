import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { PendingRequest } from "../src/api";

vi.mock("../src/api", () => ({
  connectEvents: vi.fn(),
  uploadCapture: vi.fn(),
  uploadFreeCapture: vi.fn(),
  putDelivery: vi.fn(),
  getDelivery: vi.fn(),
  decline: vi.fn(),
  tokenWasPresented: vi.fn(() => false),
}));
import App from "../src/App";
import { connectEvents, tokenWasPresented, uploadCapture, uploadFreeCapture } from "../src/api";
import type { ConnectionState } from "../src/api";
import { ApiError } from "../src/errors";

const req: PendingRequest = {
  id: "abc12345",
  kind: "photo",
  prompt: "the whiteboard",
  max_seconds: null,
  frames: 1,
  created_at: "2026-12-01T10:00:00Z",
};

let push: (p: PendingRequest[]) => void;
let setConn: (s: ConnectionState) => void;

beforeEach(() => {
  vi.mocked(connectEvents).mockImplementation((onPending, onState) => {
    push = onPending;
    setConn = onState;
    return () => {};
  });
  URL.createObjectURL = vi.fn(() => "blob:preview");
  URL.revokeObjectURL = vi.fn();
});
afterEach(() => {
  cleanup();
  vi.resetAllMocks();
});

function pick() {
  const input = document.querySelector("input[type=file]") as HTMLInputElement;
  fireEvent.change(input, { target: { files: [new File(["x"], "a.jpg", { type: "image/jpeg" })] } });
}

describe("App", () => {
  it("shows the empty state", () => {
    render(<App />);
    act(() => push([]));
    expect(screen.getByText(/No requests right now/)).toBeTruthy();
  });

  it("still shows Sent to the agent when SSE drops the request before the upload resolves", async () => {
    let finish: () => void = () => {};
    vi.mocked(uploadCapture).mockImplementation(() => new Promise<void>((r) => (finish = r)));
    render(<App />);
    act(() => push([req]));
    pick();
    act(() => push([]));
    act(() => finish());
    await waitFor(() => expect(screen.getByText("Sent to the agent")).toBeTruthy());
  });

  it("a card whose upload failed, dropped from pending, shows the 404 copy", async () => {
    vi.mocked(uploadCapture).mockRejectedValue(new ApiError({ network: true }));
    render(<App />);
    act(() => push([req]));
    pick();
    await waitFor(() => expect(screen.getByRole("button", { name: "Try again" })).toBeTruthy());
    act(() => push([]));
    expect(screen.getByText("This request is gone — the agent may have stopped waiting.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(screen.getByText(/No requests right now/)).toBeTruthy();
  });

  it("free_upload_independent_of_request_card", async () => {
    let finishCard: () => void = () => {};
    let progressCard: (p: number) => void = () => {};
    let progressFree: (p: number) => void = () => {};
    vi.mocked(uploadCapture).mockImplementation((_id, _f, onProgress) => {
      progressCard = onProgress;
      return new Promise<void>((r) => (finishCard = r));
    });
    vi.mocked(uploadFreeCapture).mockImplementation((_f, onProgress) => {
      progressFree = onProgress;
      return new Promise(() => {});
    });
    render(<App />);
    act(() => setConn("connected"));
    act(() => push([req]));
    const inputs = document.querySelectorAll("input[type=file]");
    expect(inputs).toHaveLength(3);
    const file = () => new File(["x"], "a.jpg", { type: "image/jpeg" });
    fireEvent.change(inputs[0], { target: { files: [file()] } });
    fireEvent.change(inputs[1], { target: { files: [file()] } });
    act(() => progressCard(30));
    act(() => progressFree(70));
    expect(screen.getByText("Sending… 30%")).toBeTruthy();
    expect(screen.getByText("Sending… 70%")).toBeTruthy();
    act(() => finishCard());
    await waitFor(() => expect(screen.getByText("Sent to the agent")).toBeTruthy());
    expect(screen.getByText("Sending… 70%")).toBeTruthy();
  });

  it("old_pairing_message_when_token_rejected", () => {
    vi.mocked(tokenWasPresented).mockReturnValue(true);
    render(<App />);
    act(() => setConn("unpaired"));
    expect(
      screen.getByText("This link is from an old pairing. Scan the new QR code in SnapToCursor's Settings."),
    ).toBeTruthy();
  });

  it("no_token_shows_generic_unpaired", () => {
    vi.mocked(tokenWasPresented).mockReturnValue(false);
    render(<App />);
    act(() => setConn("unpaired"));
    expect(screen.getByText(/This phone isn't paired/)).toBeTruthy();
    expect(screen.queryByText(/old pairing/)).toBeNull();
  });
});
