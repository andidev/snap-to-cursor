import { describe, expect, it } from "vitest";
import { checkedAgo } from "../src/ui";

describe("checkedAgo", () => {
  it("says how long ago the last update check ran", () => {
    expect(checkedAgo(null, 1000)).toBe("Not checked yet");
    expect(checkedAgo(1000, 1030)).toBe("Checked just now");
    expect(checkedAgo(1000, 1000 + 60)).toBe("Checked 1 minute ago");
    expect(checkedAgo(1000, 1000 + 5 * 60)).toBe("Checked 5 minutes ago");
    expect(checkedAgo(1000, 1000 + 3600)).toBe("Checked 1 hour ago");
    expect(checkedAgo(1000, 1000 + 9 * 3600)).toBe("Checked 9 hours ago");
    expect(checkedAgo(1000, 1000 + 2 * 86400)).toBe("Checked 2 days ago");
  });
});
