import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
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

  it("picking a file shows a preview with Send and Retake; Send shows progress then Sent", async () => {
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
    expect(screen.getByRole("img").getAttribute("src")).toBe("blob:preview");
    expect(screen.getByRole("button", { name: "Retake" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Send" }));
    report(42);
    await waitFor(() => expect(screen.getByText(/42%/)).toBeTruthy());
    finish();
    await waitFor(() => expect(screen.getByText("Sent to the agent")).toBeTruthy());
    expect(uploadCapture).toHaveBeenCalledWith("abc12345", file, expect.any(Function));
  });

  it("Retake discards the picked file", () => {
    render(<RequestCard request={photo} />);
    pick(new File(["x"], "a.jpg", { type: "image/jpeg" }));
    fireEvent.click(screen.getByRole("button", { name: "Retake" }));
    expect(screen.queryByRole("button", { name: "Send" })).toBeNull();
    expect(URL.revokeObjectURL).toHaveBeenCalledWith("blob:preview");
  });

  it("shows the 409 copy when the request was already answered", async () => {
    vi.mocked(uploadCapture).mockRejectedValue(new ApiError({ status: 409 }));
    render(<RequestCard request={photo} />);
    pick(new File(["x"], "a.jpg", { type: "image/jpeg" }));
    fireEvent.click(screen.getByRole("button", { name: "Send" }));
    await waitFor(() => expect(screen.getByText("This request was already answered.")).toBeTruthy());
  });

  it("refuses files over 1 GB without sending", () => {
    render(<RequestCard request={photo} />);
    const big = new File(["x"], "big.mov", { type: "video/quicktime" });
    Object.defineProperty(big, "size", { value: 1_073_741_825 });
    pick(big);
    expect(screen.getByText("That file is too big (limit 1 GB).")).toBeTruthy();
    expect(uploadCapture).not.toHaveBeenCalled();
  });

  it("Decline with a typed reason calls decline(id, reason)", async () => {
    vi.mocked(decline).mockResolvedValue();
    render(<RequestCard request={photo} />);
    fireEvent.change(screen.getByLabelText("Reason (optional)"), { target: { value: "not now" } });
    fireEvent.click(screen.getByRole("button", { name: "Decline" }));
    await waitFor(() => expect(decline).toHaveBeenCalledWith("abc12345", "not now"));
    await waitFor(() => expect(screen.getByText("Declined")).toBeTruthy());
  });
});
