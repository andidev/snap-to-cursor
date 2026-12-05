import { describe, expect, it } from "vitest";
import { clampTrim, estimateBytes, formatRange, fmtTenths, MAX_GIF_MS } from "../src/recording/trim";

describe("clampTrim (the same rule as Rust's RecSession::set_trim)", () => {
  // Task 9's trim_keeps_one_second_and_order, on a 21 s take.
  it("keeps one second and the order", () => {
    expect(clampTrim(18_000, 3_000, 21_000)).toEqual({ start: 18_000, end: 19_000 });
    expect(clampTrim(20_500, 3_000, 21_000)).toEqual({ start: 20_000, end: 21_000 });
    expect(clampTrim(5_000, 5_200, 21_000)).toEqual({ start: 5_000, end: 6_000 });
    expect(clampTrim(0, 99_000, 21_000)).toEqual({ start: 0, end: 21_000 });
  });

  it("leaves a valid range alone and clamps to the take", () => {
    expect(clampTrim(3_100, 18_600, 21_400)).toEqual({ start: 3_100, end: 18_600 });
    expect(clampTrim(50_000, 60_000, 21_400)).toEqual({ start: 20_400, end: 21_400 });
    expect(clampTrim(-5, 400, 21_400)).toEqual({ start: 0, end: 1_000 });
  });

  it("never goes below zero on a take shorter than a second", () => {
    expect(clampTrim(0, 300, 600)).toEqual({ start: 0, end: 600 });
  });
});

describe("formatRange", () => {
  it("gives the kept range with its length, and the take's length", () => {
    expect(formatRange(3_100, 18_600, 21_400)).toEqual({ range: "0:03.1 – 0:18.6 · 15.5 s", of: "of 0:21.4" });
  });

  it("counts minutes and tenths like Rust's fmt_time", () => {
    expect(fmtTenths(2_400)).toBe("0:02.4");
    expect(fmtTenths(65_000)).toBe("1:05.0");
    expect(fmtTenths(65_049)).toBe("1:05.0");
    expect(formatRange(0, 65_000, 65_000)).toEqual({ range: "0:00.0 – 1:05.0 · 65.0 s", of: "of 1:05.0" });
  });

  it("gives the length as the shown end minus the shown start", () => {
    // The hands-on test saw "0:00.0 – 0:47.8 · 47.9 s": the end cut, the length rounded.
    expect(formatRange(0, 47_866, 47_866).range).toBe("0:00.0 – 0:47.8 · 47.8 s");
    expect(formatRange(4_950, 26_240, 26_240).range).toBe("0:04.9 – 0:26.2 · 21.3 s");
    expect(formatRange(4_990, 26_200, 26_200).range).toBe("0:04.9 – 0:26.2 · 21.3 s");
  });
});

describe("estimateBytes", () => {
  it("is 6 Mbit/s for MP4", () => {
    expect(estimateBytes("mp4", 1_000, 1120, 840)).toBe(750_000);
    expect(estimateBytes("mp4", 15_500, 1120, 840)).toBe(11_625_000);
  });

  it("is 15 fps of w × h × 0.12 bytes for GIF", () => {
    expect(estimateBytes("gif", 1_000, 100, 100)).toBeCloseTo(15 * 100 * 100 * 0.12);
    expect(estimateBytes("gif", 2_000, 1120, 840)).toBeCloseTo(30 * 1120 * 840 * 0.12);
  });

  it("caps GIFs at 30 s", () => {
    expect(MAX_GIF_MS).toBe(30_000);
  });
});
