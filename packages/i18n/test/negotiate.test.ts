import { describe, expect, it } from "vitest";
import cases from "../../../locales/negotiation-cases.json";
import { negotiate } from "../src";

describe("negotiate", () => {
  it("matches every case in locales/negotiation-cases.json", () => {
    for (const [requested, want] of cases.cases as [string[], string][]) {
      expect(negotiate(requested, cases.available), requested.join(",")).toBe(want);
    }
  });
});
