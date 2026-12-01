import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { RequestCard } from "../src/RequestCard";
import { ApiError } from "../src/errors";
import type { PendingRequest } from "../src/api";

vi.mock("../src/api", () => ({ uploadCapture: vi.fn(), decline: vi.fn() }));
import { decline, uploadCapture } from "../src/api";

const photo: PendingRequest = {
  id: "abc12345",
  kind: "photo",
  prompt: "the whiteboard",
  max_seconds: null,
  frames: 1,
  created_at: "2026-12-01T10:00:00Z",
};
const video: PendingRequest = { ...photo, id: "vid", kind: "video", prompt: "the error blinking", max_seconds: 10 };

function pick(file: File) {
  const input = document.querySelector("input[type=file]") as HTMLInputElement;
  fireEvent.change(input, { target: { files: [file] } });
}

beforeEach(() => {
  URL.createObjectURL = vi.fn(() => "blob:preview");
  URL.revokeObjectURL = vi.fn();
});
afterEach(() => {
  cleanup();
  vi.resetAllMocks();
});

describe("RequestCard", () => {
  it("shows the prompt and a video length hint", () => {
    render(<RequestCard request={video} />);
    expect(screen.getByText("the error blinking")).toBeTruthy();
    expect(screen.getByText(/about 10 s/)).toBeTruthy();
    const input = document.querySelector("input[type=file]") as HTMLInputElement;
    expect(input.accept).toBe("video/*");
    expect(input.getAttribute("capture")).toBe("environment");
    expect(input.closest("label")).not.toBeNull();
  });

  it("photo request uses an image input", () => {
    render(<RequestCard request={photo} />);
    expect((document.querySelector("input[type=file]") as HTMLInputElement).accept).toBe("image/*");
  });

  it("picking_a_file_starts_upload", async () => {
    let report: (pct: number) => void = () => {};
    let finish: () => void = () => {};
    vi.mocked(uploadCapture).mockImplementation(
      (_id, _file, onProgress) =>
        new Promise<void>((resolve) => {
          report = onProgress;
          finish = resolve;
        }),
    );
    render(<RequestCard request={photo} />);
    const file = new File(["x"], "a.jpg", { type: "image/jpeg" });
    pick(file);
    expect(screen.queryByRole("button", { name: "Send" })).toBeNull();
    expect(uploadCapture).toHaveBeenCalledTimes(1);
    expect(uploadCapture).toHaveBeenCalledWith("abc12345", file, expect.any(Function), expect.any(AbortSignal));
    expect(screen.getByRole("img").getAttribute("src")).toBe("blob:preview");
    expect(screen.getByRole("button", { name: "Cancel" })).toBeTruthy();
    expect(screen.getByText(/Sending… 0%/)).toBeTruthy();
    act(() => report(42));
    expect(screen.getByText(/Sending… 42%/)).toBeTruthy();
    act(() => finish());
    await waitFor(() => expect(screen.getByText("Sent to the agent")).toBeTruthy());
    expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
  });

  it("cancel_aborts_and_resets", async () => {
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
    render(<RequestCard request={photo} />);
    pick(new File(["x"], "a.jpg", { type: "image/jpeg" }));
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(signal?.aborted).toBe(true);
    // The aborted XHR still settles and may report late; neither may disturb the reset card.
    act(() => report(80));
    await act(async () => fail(new DOMException("Upload cancelled", "AbortError")));
    expect(screen.getByText("Take photo")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Decline" })).toBeTruthy();
    expect(screen.queryByText(/Sending…/)).toBeNull();
    expect(screen.queryByRole("img")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.queryByText("Sent to the agent")).toBeNull();
    expect(URL.revokeObjectURL).toHaveBeenCalledWith("blob:preview");
  });

  it("failed_upload_offers_try_again", async () => {
    vi.mocked(uploadCapture).mockRejectedValueOnce(new ApiError({ network: true })).mockResolvedValueOnce();
    render(<RequestCard request={photo} />);
    const file = new File(["x"], "a.jpg", { type: "image/jpeg" });
    pick(file);
    await waitFor(() => expect(screen.getByRole("alert").textContent).toMatch("Can't reach your Mac"));
    expect(screen.getByRole("img").getAttribute("src")).toBe("blob:preview");
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(screen.getByText("Sent to the agent")).toBeTruthy());
    expect(uploadCapture).toHaveBeenCalledTimes(2);
    expect(vi.mocked(uploadCapture).mock.calls[1][1]).toBe(file);
  });

  it("shows the 409 copy when the request was already answered", async () => {
    vi.mocked(uploadCapture).mockRejectedValue(new ApiError({ status: 409 }));
    render(<RequestCard request={photo} />);
    pick(new File(["x"], "a.jpg", { type: "image/jpeg" }));
    await waitFor(() => expect(screen.getByText("This request was already answered.")).toBeTruthy());
  });

  it("over_limit_file_never_uploads", () => {
    render(<RequestCard request={photo} />);
    const big = new File(["x"], "big.mov", { type: "video/quicktime" });
    Object.defineProperty(big, "size", { value: 1_073_741_825 });
    pick(big);
    expect(screen.getByText("That file is too big (limit 1 GB).")).toBeTruthy();
    expect(uploadCapture).not.toHaveBeenCalled();
    expect(screen.queryByText(/Sending…/)).toBeNull();
    expect(screen.getByText("Take photo")).toBeTruthy();
  });

  it("Decline with a typed reason calls decline(id, reason)", async () => {
    vi.mocked(decline).mockResolvedValue();
    render(<RequestCard request={photo} />);
    fireEvent.change(screen.getByLabelText("Reason (optional)"), { target: { value: "not now" } });
    fireEvent.click(screen.getByRole("button", { name: "Decline" }));
    await waitFor(() => expect(decline).toHaveBeenCalledWith("abc12345", "not now"));
    await waitFor(() => expect(screen.getByText("Declined")).toBeTruthy());
  });

  it("decline after a failed upload leaves only Declined", async () => {
    vi.mocked(uploadCapture).mockRejectedValue(new ApiError({ network: true }));
    vi.mocked(decline).mockResolvedValue(undefined);
    render(<RequestCard request={photo} />);
    pick(new File(["x"], "a.jpg", { type: "image/jpeg" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Try again" })).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "Decline" }));
    await waitFor(() => expect(screen.getByText("Declined")).toBeTruthy());
    expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Retake" })).toBeNull();
    expect(screen.queryByAltText("Preview of your photo")).toBeNull();
    expect(URL.revokeObjectURL).toHaveBeenCalledWith("blob:preview");
  });
});
