import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { PendingRequest } from "../src/api";

vi.mock("../src/api", () => ({ connectEvents: vi.fn(), uploadCapture: vi.fn(), decline: vi.fn() }));
import App from "../src/App";
import { connectEvents, uploadCapture } from "../src/api";

const req: PendingRequest = {
  id: "abc12345",
  kind: "photo",
  prompt: "the whiteboard",
  max_seconds: null,
  frames: 1,
  created_at: "2026-12-01T10:00:00Z",
};

let push: (p: PendingRequest[]) => void;

beforeEach(() => {
  vi.mocked(connectEvents).mockImplementation((onPending) => {
    push = onPending;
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
    fireEvent.click(screen.getByRole("button", { name: "Send" }));
    act(() => push([]));
    act(() => finish());
    await waitFor(() => expect(screen.getByText("Sent to the agent")).toBeTruthy());
  });

  it("a picked-but-unsent card dropped from pending shows the 404 copy", () => {
    render(<App />);
    act(() => push([req]));
    pick();
    act(() => push([]));
    expect(screen.getByText("This request is gone — the agent may have stopped waiting.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(screen.getByText(/No requests right now/)).toBeTruthy();
  });
});
