import { negotiateLanguages } from "@fluent/langneg";

/** The best of `available` for the `requested` languages (most wanted first), else `fallback`. */
export function negotiate(
  requested: readonly string[],
  available: readonly string[],
  fallback = "en",
): string {
  const found = negotiateLanguages(requested, available, {
    strategy: "filtering",
    defaultLocale: fallback,
  });
  return found[0] ?? fallback;
}
