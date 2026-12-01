import { beforeEach, describe, expect, it } from "vitest";
import { authHeader, getToken, NOT_PAIRED_MESSAGE } from "../src/api";

describe("getToken", () => {
  beforeEach(() => {
    localStorage.clear();
    window.history.replaceState(null, "", "/");
  });

  it("reads token from query, then from localStorage", () => {
    window.history.replaceState(null, "", "/?t=abc123");
    expect(getToken()).toBe("abc123");
    expect(localStorage.getItem("stc.token")).toBe("abc123");
    // The token stays in the URL so a bookmark or home-screen icon keeps working.
    expect(window.location.search).toBe("?t=abc123");

    window.history.replaceState(null, "", "/");
    expect(getToken()).toBe("abc123");
  });

  it("returns null when there is no token anywhere", () => {
    expect(getToken()).toBeNull();
    expect(authHeader()).toBeNull();
  });

  it("builds a bearer header", () => {
    window.history.replaceState(null, "", "/?t=xyz");
    expect(authHeader()).toBe("Bearer xyz");
    expect(NOT_PAIRED_MESSAGE).toContain("isn't paired");
  });
});
