/**
 * Which computer serves this page, from the `snaptocursor-platform` meta tag it writes in.
 * Absent (dev, tests, or an app from before Windows support) means a Mac.
 */
export type HostPlatform = "mac" | "windows" | "linux";

export function hostPlatform(doc: Document = document): HostPlatform {
  const value = doc.querySelector('meta[name="snaptocursor-platform"]')?.getAttribute("content");
  return value === "windows" || value === "linux" ? value : "mac";
}

/** Which computer the messages name: `mac` ("Mac") or `pc` ("PC"), the `$computer` argument. */
export function computerKind(doc: Document = document): "mac" | "pc" {
  return hostPlatform(doc) === "mac" ? "mac" : "pc";
}

/** The paste keys on that computer: "⌘V" or "Ctrl+V". */
export function pasteKeys(doc: Document = document): string {
  return hostPlatform(doc) === "mac" ? "⌘V" : "Ctrl+V";
}
