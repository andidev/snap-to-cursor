import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { ConnectionState } from "../src/api";

vi.mock("../src/api", () => ({
  connectEvents: vi.fn(),
  uploadCapture: vi.fn(),
  uploadFreeCapture: vi.fn(),
  putDelivery: vi.fn(),
  getDelivery: vi.fn(),
  decline: vi.fn(),
  tokenWasPresented: vi.fn(() => false),
  askToPair: vi.fn(),
  awaitPairAnswer: vi.fn(),
}));
import App from "../src/App";
import { connectEvents } from "../src/api";
import { TAB_CHANNEL } from "../src/newestTab";

/** In-memory stand-in for the browser's BroadcastChannel: other tabs on one phone. */
class FakeChannel {
  static open: FakeChannel[] = [];
  onmessage: ((e: MessageEvent) => void) | null = null;
  constructor(readonly name: string) {
    FakeChannel.open.push(this);
  }
  postMessage(data: unknown) {
    for (const c of FakeChannel.open) {
      if (c !== this && c.name === this.name) c.onmessage?.({ data } as MessageEvent);
    }
  }
  close() {
    FakeChannel.open = FakeChannel.open.filter((c) => c !== this);
  }
}

const stops: ReturnType<typeof vi.fn>[] = [];
let setConn: (s: ConnectionState) => void;

beforeEach(() => {
  FakeChannel.open = [];
  vi.stubGlobal("BroadcastChannel", FakeChannel);
  vi.mocked(connectEvents).mockImplementation((_onPending, onState) => {
    setConn = onState;
    const stop = vi.fn();
    stops.push(stop);
    return stop;
  });
});
afterEach(() => {
  cleanup();
  stops.length = 0;
  vi.unstubAllGlobals();
  vi.resetAllMocks();
});

/** Another tab of the page opening on the same phone. */
function anotherTabOpens() {
  const other = new FakeChannel(TAB_CHANNEL);
  act(() => other.postMessage("opened"));
  return other;
}

describe("several tabs of the page", () => {
  it("an older tab steps aside for a newer one, and stops listening to the Mac", () => {
    render(<App />);
    act(() => setConn("connected"));
    expect(connectEvents).toHaveBeenCalledTimes(1);
    anotherTabOpens();
    expect(screen.getByText("SnapToCursor is open in another tab. You can close this one.")).toBeTruthy();
    expect(stops[0]).toHaveBeenCalled();
    expect(screen.queryByRole("button", { name: "Take photo" })).toBeNull();
  });

  it("Use this tab takes over again and tells the other tab", () => {
    render(<App />);
    const other = anotherTabOpens();
    const heard = vi.fn();
    other.onmessage = (e) => heard(e.data);
    act(() => fireEvent.click(screen.getByText("Use this tab")));
    expect(heard).toHaveBeenCalledWith("opened");
    expect(connectEvents).toHaveBeenCalledTimes(2);
    expect(screen.queryByText(/open in another tab/)).toBeNull();
  });

  it("a new tab tells the tabs already open", () => {
    const older = new FakeChannel(TAB_CHANNEL);
    const heard = vi.fn();
    older.onmessage = (e) => heard(e.data);
    render(<App />);
    expect(heard).toHaveBeenCalledWith("opened");
  });
});
