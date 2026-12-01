const STORAGE_KEY = "stc.token";

export const NOT_PAIRED_MESSAGE =
  "This phone isn't paired. Scan the QR code in SnapToCursor's settings on your Mac.";

/** Token from `?t=` (saved for next time), else the saved one. The URL is left untouched. */
export function getToken(): string | null {
  const fromUrl = new URLSearchParams(window.location.search).get("t");
  if (fromUrl) {
    try {
      localStorage.setItem(STORAGE_KEY, fromUrl);
    } catch {
      // Storage can be unavailable (private mode); the URL token still works.
    }
    return fromUrl;
  }
  try {
    return localStorage.getItem(STORAGE_KEY);
  } catch {
    return null;
  }
}

export function authHeader(): string | null {
  const token = getToken();
  return token ? `Bearer ${token}` : null;
}
