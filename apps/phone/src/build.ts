/**
 * Keeps a page left open (above all the Home Screen app, which iOS resumes rather than reloads)
 * on the build the computer serves. The computer writes the build it served into the page and
 * announces its current build first on the event stream; when they differ, the page reloads.
 */

const RELOADED_FOR = "snaptocursor-reloaded-for";

/** The build this page was served as; null without the tag (dev server, tests, older apps). */
export function pageBuild(doc: Document = document): string | null {
  return doc.querySelector('meta[name="snaptocursor-build"]')?.getAttribute("content") || null;
}

/** Whether `latest` is a build this page should reload into. Once per build, so a page that
 * still differs after reloading (a cache in the way) doesn't reload forever. */
export function needsReload(latest: string, doc: Document = document): boolean {
  const served = pageBuild(doc);
  if (!served || served === latest) return false;
  return sessionStorage.getItem(RELOADED_FOR) !== latest;
}

/** Reloads into `latest`, noting it so `needsReload` won't ask for it again this session. */
export function reloadFor(latest: string): void {
  sessionStorage.setItem(RELOADED_FOR, latest);
  window.location.reload();
}
