import { afterEach, describe, expect, it } from "vitest";
import { needsReload, pageBuild } from "../src/build";

function servedAs(build: string | null) {
  document.head.querySelector('meta[name="snaptocursor-build"]')?.remove();
  if (build === null) return;
  const meta = document.createElement("meta");
  meta.name = "snaptocursor-build";
  meta.content = build;
  document.head.append(meta);
}

afterEach(() => {
  servedAs(null);
  sessionStorage.clear();
});

describe("pageBuild", () => {
  it("reads the build the computer wrote into the page", () => {
    servedAs("abc");
    expect(pageBuild()).toBe("abc");
  });

  it("is null without the tag, as on the dev server", () => {
    expect(pageBuild()).toBeNull();
  });
});

describe("needsReload", () => {
  it("reloads when the computer serves a different build", () => {
    servedAs("old");
    expect(needsReload("new")).toBe(true);
  });

  it("stays when the builds match", () => {
    servedAs("same");
    expect(needsReload("same")).toBe(false);
  });

  it("stays when the page has no build to compare", () => {
    expect(needsReload("new")).toBe(false);
  });

  it("reloads only once for a build, so a page that still differs after it can't loop", () => {
    servedAs("old");
    sessionStorage.setItem("snaptocursor-reloaded-for", "new");
    expect(needsReload("new")).toBe(false);
    expect(needsReload("newer")).toBe(true);
  });
});
