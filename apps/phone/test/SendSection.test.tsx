import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { DeliveryResult, DeliverySettings } from "../src/errors";

vi.mock("../src/api", () => ({ uploadFreeCapture: vi.fn(), putDelivery: vi.fn(), getDelivery: vi.fn() }));
import { getDelivery, putDelivery, uploadFreeCapture } from "../src/api";
import { SendSection } from "../src/SendSection";
import { ApiError } from "../src/errors";

const NO_FOLDER = "No custom folder set. Choose one in SnapToCursor's Settings.";
const paste: DeliverySettings = { mode: "paste", folder_name: null };

function setup(over: Partial<React.ComponentProps<typeof SendSection>> = {}) {
  const onDelivery = vi.fn();
  const utils = render(<SendSection conn="connected" delivery={paste} onDelivery={onDelivery} {...over} />);
  return { onDelivery, ...utils };
}

function pickPhoto() {
  const input = document.querySelector("input[type=file][accept='image/*']") as HTMLInputElement;
  fireEvent.change(input, { target: { files: [new File(["x"], "a.jpg", { type: "image/jpeg" })] } });
}

function respond(delivery: Partial<DeliveryResult>) {
  vi.mocked(uploadFreeCapture).mockResolvedValue({
    id: "c1",
    kind: "photo",
    delivery: { mode: "paste", result: "pasted", ...delivery } as DeliveryResult,
  });
}

beforeEach(() => {
  URL.createObjectURL = vi.fn(() => "blob:preview");
  URL.revokeObjectURL = vi.fn();
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.resetAllMocks();
});

describe("SendSection", () => {
  it("send_section_always_visible", () => {
    setup();
    expect(screen.getByRole("heading", { name: "Send to your Mac" })).toBeTruthy();
    expect(screen.getByText("Take photo")).toBeTruthy();
    expect(screen.getByText("Record video")).toBeTruthy();
    const photo = document.querySelector("input[type=file][accept='image/*']") as HTMLInputElement;
    const video = document.querySelector("input[type=file][accept='video/*']") as HTMLInputElement;
    expect(photo.getAttribute("capture")).toBe("environment");
    expect(video.getAttribute("capture")).toBe("environment");
  });

  it("picking_photo_uploads_to_captures", async () => {
    respond({});
    setup();
    pickPhoto();
    await waitFor(() => expect(uploadFreeCapture).toHaveBeenCalledTimes(1));
    expect(vi.mocked(uploadFreeCapture).mock.calls[0][0].name).toBe("a.jpg");
  });

  it("shows_pasted_copy", async () => {
    respond({ result: "pasted", app: "Cursor" });
    setup();
    pickPhoto();
    await waitFor(() => expect(screen.getByText("Pasted into Cursor")).toBeTruthy());
  });

  it("shows_copied_not_trusted_copy", async () => {
    respond({ result: "copied", reason: "not_trusted" });
    setup();
    pickPhoto();
    await waitFor(() =>
      expect(
        screen.getByText(
          "Copied on your Mac. Press ⌘V to paste. To paste automatically, allow Accessibility in SnapToCursor's Settings.",
        ),
      ).toBeTruthy(),
    );
  });

  it("shows_copied_no_target_copy", async () => {
    respond({ result: "copied", reason: "no_target" });
    setup();
    pickPhoto();
    await waitFor(() => expect(screen.getByText("Copied on your Mac. Press ⌘V to paste.")).toBeTruthy());
  });

  it("shows_saved_copy", async () => {
    respond({ mode: "downloads", result: "saved", folder: "Downloads" });
    setup();
    pickPhoto();
    await waitFor(() => expect(screen.getByText("Saved to Downloads")).toBeTruthy());
  });

  it("shows_failed_copy", async () => {
    respond({ result: "failed", message: "Permission denied." });
    setup();
    pickPhoto();
    await waitFor(() =>
      expect(screen.getByText("Permission denied. It's also in SnapToCursor's captures folder.")).toBeTruthy(),
    );
  });

  it("shows the no-folder message as is", async () => {
    respond({ mode: "folder", result: "failed", message: NO_FOLDER });
    setup();
    pickPhoto();
    await waitFor(() => expect(screen.getByText(NO_FOLDER)).toBeTruthy());
  });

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
    expect(screen.getByText("Take photo")).toBeTruthy();
  });

  it("offers Try again and Retake after a failed upload", async () => {
    vi.mocked(uploadFreeCapture).mockRejectedValueOnce(new ApiError({ network: true }));
    respond({ result: "pasted", app: "Cursor" });
    setup();
    pickPhoto();
    await waitFor(() => expect(screen.getByRole("button", { name: "Try again" })).toBeTruthy());
    expect(screen.getByRole("button", { name: "Retake" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(screen.getByText("Pasted into Cursor")).toBeTruthy());
  });

  it("goes_to_picker_puts_mode", async () => {
    vi.mocked(putDelivery).mockResolvedValue({ mode: "downloads", folder_name: null });
    const { onDelivery } = setup();
    fireEvent.change(screen.getByLabelText("Goes to"), { target: { value: "downloads" } });
    await waitFor(() => expect(putDelivery).toHaveBeenCalledWith("downloads"));
    await waitFor(() => expect(onDelivery).toHaveBeenCalledWith({ mode: "downloads", folder_name: null }));
  });

  it("reverts the picker and shows the error when the PUT fails", async () => {
    vi.mocked(putDelivery).mockRejectedValue(new ApiError({ network: true }));
    vi.mocked(getDelivery).mockResolvedValue(paste);
    setup();
    const select = screen.getByLabelText("Goes to") as HTMLSelectElement;
    fireEvent.change(select, { target: { value: "downloads" } });
    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("Can't reach your Mac"));
    expect(select.value).toBe("paste");
  });

  it("picker_reflects_sse_delivery", () => {
    const { rerender, onDelivery } = setup();
    const select = screen.getByLabelText("Goes to") as HTMLSelectElement;
    expect(select.value).toBe("paste");
    rerender(<SendSection conn="connected" delivery={{ mode: "folder", folder_name: "Shots" }} onDelivery={onDelivery} />);
    expect(select.value).toBe("folder");
    expect(screen.getByRole("option", { name: "Custom folder (Shots)" })).toBeTruthy();
    expect(screen.getByRole("option", { name: "Paste at cursor" })).toBeTruthy();
    expect(screen.getByRole("option", { name: "Downloads" })).toBeTruthy();
  });

  it("folder_option_shows_not_set", () => {
    setup();
    expect(screen.getByRole("option", { name: "Custom folder (not set)" })).toBeTruthy();
  });

  it.each(["unpaired", "reconnecting"] as const)("section_disabled_when_%s", (conn) => {
    setup({ conn });
    for (const input of document.querySelectorAll("input[type=file]")) {
      expect((input as HTMLInputElement).disabled).toBe(true);
    }
    expect((screen.getByLabelText("Goes to") as HTMLSelectElement).disabled).toBe(true);
  });

  it("is enabled when connected", () => {
    setup();
    for (const input of document.querySelectorAll("input[type=file]")) {
      expect((input as HTMLInputElement).disabled).toBe(false);
    }
  });

  it("disables the picker while the PUT is pending", async () => {
    let finish: (d: DeliverySettings) => void = () => {};
    vi.mocked(putDelivery).mockImplementation(() => new Promise((r) => (finish = r)));
    setup();
    const select = screen.getByLabelText("Goes to") as HTMLSelectElement;
    fireEvent.change(select, { target: { value: "downloads" } });
    expect(select.disabled).toBe(true);
    await act(async () => finish({ mode: "downloads", folder_name: null }));
    expect(select.disabled).toBe(false);
  });

  it("shows the free-upload 415 copy", async () => {
    vi.mocked(uploadFreeCapture).mockRejectedValue(new ApiError({ status: 415 }));
    setup();
    pickPhoto();
    await waitFor(() => expect(screen.getByRole("alert").textContent).toBe("That's not a photo or video."));
  });
});
