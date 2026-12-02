/**
 * Which computer serves this page, from the `snaptocursor-platform` meta tag it writes in.
 * Absent (dev, tests, or an app from before Windows support) means a Mac.
 */
export type HostPlatform = "mac" | "windows";

export function hostPlatform(doc: Document = document): HostPlatform {
  const value = doc.querySelector('meta[name="snaptocursor-platform"]')?.getAttribute("content");
  return value === "windows" ? "windows" : "mac";
}

/** What the page calls the computer: "Mac" or "PC". */
export function computer(doc: Document = document): string {
  return hostPlatform(doc) === "windows" ? "PC" : "Mac";
}

/** The paste keys on that computer: "⌘V" or "Ctrl+V". */
export function pasteKeys(doc: Document = document): string {
  return hostPlatform(doc) === "windows" ? "Ctrl+V" : "⌘V";
}
