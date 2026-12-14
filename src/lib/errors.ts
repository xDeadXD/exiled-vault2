let developerModeActive = false;

export function setErrorDeveloperMode(enabled: boolean): void {
  developerModeActive = enabled;
}

export function extractRawErrorText(err: unknown): string {
  if (typeof err === "string") return err.trim();
  if (err instanceof Error && err.message) return err.message.trim();
  if (err && typeof err === "object") {
    const rec = err as Record<string, unknown>;
    if (typeof rec.message === "string" && rec.message.trim()) return rec.message.trim();
    if (typeof rec.error === "string" && rec.error.trim()) return rec.error.trim();
    for (const val of Object.values(rec)) {
      if (typeof val === "string" && val.trim()) return val.trim();
      if (val && typeof val === "object") {
        const innerMsg = (val as Record<string, unknown>).message;
        if (typeof innerMsg === "string" && innerMsg.trim()) return innerMsg.trim();
      }
    }
  }
  return "";
}

/**
 * Extracts and sanitizes Tauri v2 string/object/Error rejections for player UI.
 * When `developerMode === false`, maps internal SQLite/Win32/DPAPI/reqwest jargon
 * to concise player-friendly messages while preserving actionable PoE/GGG feedback.
 */
export function sanitizeUserError(
  err: unknown,
  fallback: string,
  developerMode: boolean = developerModeActive,
): string {
  const raw = extractRawErrorText(err);
  if (!raw) return fallback;

  const cleaned = raw.replace(/^(?:Network|Api|Trade|Auth|Io|Database|StateLock|Window|Crypto)\s+error:\s*/i, "").trim();
  if (!cleaned) return fallback;

  if (developerMode) {
    return cleaned;
  }

  const low = cleaned.toLowerCase();

  if (
    low.includes("sqlite") ||
    low.includes("rusqlite") ||
    low.includes("unique constraint") ||
    low.includes("database is locked") ||
    low.includes("no such table") ||
    low.includes("no such column")
  ) {
    return "Could not save local app data right now. Please retry in a moment.";
  }

  if (low.includes("dpapi") || low.includes("cryptunprotect") || low.includes("cryptprotect")) {
    return "Saved Windows credentials could not be unlocked. Please re-enter them in Settings.";
  }

  if (
    low.includes("bitblt") ||
    low.includes("getdc") ||
    low.includes("getdibits") ||
    low.includes("hwnd") ||
    low.includes("win32") ||
    low.includes("setwindowdisplayaffinity")
  ) {
    return "Screen capture is temporarily unavailable. Ensure Path of Exile 2 is in Windowed Fullscreen mode.";
  }

  if (
    low.includes("error sending request") ||
    low.includes("dns error") ||
    low.includes("failed to lookup address") ||
    low.includes("connection refused") ||
    low.includes("connection reset") ||
    low.includes("broken pipe")
  ) {
    return "Network request failed. Check your internet connection and try again.";
  }

  if (low.includes("timed out") || low.includes("timeout")) {
    return "The request timed out. Please try again in a moment.";
  }

  if (low.includes("state lock") || low.includes("poisoned")) {
    return fallback;
  }

  // Strip trailing verbose Rust/reqwest debug chains (`: error sending request for url (...)`)
  const withoutVerboseUrl = cleaned
    .replace(/:\s*error sending request for url\s*\([^)]*\).*$/i, ".")
    .replace(/\s*\(os error \d+\)/gi, "")
    .trim();

  return withoutVerboseUrl || fallback;
}
