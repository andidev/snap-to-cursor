import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

const html = readFileSync(resolve(__dirname, "../index.html"), "utf8");

describe("index.html", () => {
  // Chrome on a phone set to another language offers to translate the page, which rewrites the
  // button names the install steps point at.
  it("asks the browser not to translate the page", () => {
    expect(html).toMatch(/<html[^>]*\btranslate="no"/);
    expect(html).toMatch(/<meta name="google" content="notranslate"\s*\/?>/);
  });
});
