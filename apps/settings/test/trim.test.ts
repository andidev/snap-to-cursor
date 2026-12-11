import { describe, expect, it } from "vitest";
import { clampTrim, estimateBytes, formatEstimate, formatRange, fmtTenths, gifSize, MAX_GIF_MS } from "../src/recording/trim";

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

describe("long takes", () => {
  it("give the kept length in minutes and hours", () => {
    expect(formatRange(0, 83_500, 83_500).range).toBe("0:00.0 – 1:23.5 · 1 min 23.5 s");
    expect(formatRange(0, 4_981_300, 4_981_300)).toEqual({
      range: "0:00.0 – 1:23:01.3 · 1 h 23 min 1.3 s",
      of: "of 1:23:01.3",
    });
  });
  it("give big sizes in GB, without digit grouping", () => {
    expect(formatEstimate(1_234_000_000)).toBe("≈ 1.2 GB");
    expect(formatEstimate(999_000_000)).toBe("≈ 999 MB");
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
    expect(formatRange(0, 65_000, 65_000)).toEqual({ range: "0:00.0 – 1:05.0 · 1 min 5.0 s", of: "of 1:05.0" });
  });

  it("gives the length as the shown end minus the shown start", () => {
    // The hands-on test saw "0:00.0 – 0:47.8 · 47.9 s": the end cut, the length rounded.
    expect(formatRange(0, 47_866, 47_866).range).toBe("0:00.0 – 0:47.8 · 47.8 s");
    expect(formatRange(4_950, 26_240, 26_240).range).toBe("0:04.9 – 0:26.2 · 21.3 s");
    expect(formatRange(4_990, 26_200, 26_200).range).toBe("0:04.9 – 0:26.2 · 21.3 s");
  });
});

/** Whether `est` is within `factor` of `actual`, either way. */
const within = (est: number, actual: number, factor: number) => est <= actual * factor && est >= actual / factor;

describe("estimateBytes", () => {
  const base = { keptMs: 15_500, totalMs: 21_400, takeBytes: 0, width: 1120, height: 840 };

  it("is the take's size times the kept fraction for MP4", () => {
    expect(estimateBytes("mp4", { ...base, takeBytes: 2_140_000 })).toBeCloseTo(1_550_000);
    expect(estimateBytes("mp4", { ...base, keptMs: 21_400, takeBytes: 2_140_000 })).toBe(2_140_000);
  });

  it("falls back to 2 Mbit/s for MP4 when the take's size is unknown", () => {
    expect(estimateBytes("mp4", { ...base, keptMs: 1_000 })).toBe(250_000);
    expect(estimateBytes("mp4", { ...base, totalMs: 0, takeBytes: 5 })).toBe(15.5 * 250_000);
  });

  it("scales GIF frames to a longest edge of 960 px, like tap.rs", () => {
    expect(gifSize(3360, 2100)).toEqual({ w: 960, h: 600 });
    expect(gifSize(1000, 700)).toEqual({ w: 960, h: 672 });
    expect(gifSize(1320, 1920)).toEqual({ w: 660, h: 960 });
    expect(gifSize(640, 400)).toEqual({ w: 640, h: 400 });
  });

  it("is 15 fps of the GIF's frame size × 0.2 bytes", () => {
    expect(estimateBytes("gif", { ...base, keptMs: 1_000, width: 100, height: 100 })).toBeCloseTo(15 * 100 * 100 * 0.2);
    // 15.5 s is 233 frames (rounded up, as gif.rs counts them) of 960 × 720.
    expect(estimateBytes("gif", base)).toBeCloseTo(233 * 960 * 720 * 0.2);
  });

  // The hands-on test of 2026-12-05 (docs/checklist-results-2026-12-05-mac-recording.md).
  it("lands within 2× of the measured exports", () => {
    // MP4: a 960 × 660 pt window, 21.3 s kept of a 26.2 s take, came out at 0.9 MB (the old
    // estimate said 19.7 MB). Its take was about 0.9 × 26.2 / 21.3 ≈ 1.1 MB.
    const mp4 = estimateBytes("mp4", { keptMs: 21_300, totalMs: 26_200, takeBytes: 1_100_000, width: 1920, height: 1320 });
    expect(within(mp4, 900_000, 2)).toBe(true);
    // GIF, whole screen: 3360 × 2100 px, 9.3 s, came out at 25 MB (the old estimate: 118 MB).
    const screen = estimateBytes("gif", { keptMs: 9_300, totalMs: 9_300, takeBytes: 0, width: 3360, height: 2100 });
    expect(within(screen, 25_000_000, 2)).toBe(true);
    // GIF, a 500 × 350 pt area: 1000 × 700 px, 5.2 s, came out at 6.2 MB.
    const area = estimateBytes("gif", { keptMs: 5_200, totalMs: 5_200, takeBytes: 0, width: 1000, height: 700 });
    expect(within(area, 6_200_000, 2)).toBe(true);
  });

  it("caps GIFs at 30 s", () => {
    expect(MAX_GIF_MS).toBe(30_000);
  });
});

describe("formatEstimate", () => {
  it("shows_small_sizes_in_kb_and_never_zero", () => {
    expect(formatEstimate(2_928)).toBe("≈ 3 KB");
    expect(formatEstimate(170_576)).toBe("≈ 171 KB");
    expect(formatEstimate(120)).toBe("≈ 1 KB");
    expect(formatEstimate(949_000)).toBe("≈ 949 KB");
    expect(formatEstimate(960_000)).toBe("≈ 1.0 MB");
    expect(formatEstimate(4_200_000)).toBe("≈ 4.2 MB");
    expect(formatEstimate(123_400_000)).toBe("≈ 123 MB");
  });
});
