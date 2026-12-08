import { isTauriRuntime } from "@/lib/tauri";
import type { GggAuthStatus } from "@/types/app";

async function tauriInvoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(command, args);
}

export const OFFLINE_AUTH_STATUS: GggAuthStatus = {
  connected: false,
  accountName: null,
  detectedAccountName: null,
  accountNameOverride: "",
  realm: "poe2",
  hasCfClearance: false,
  connectedAt: null,
  lastVerifiedAt: null,
  loginWindowOpen: false,
  lastError: null,
};

export async function fetchGggAuthStatus(): Promise<GggAuthStatus> {
  if (!isTauriRuntime()) return OFFLINE_AUTH_STATUS;
  return tauriInvoke<GggAuthStatus>("auth_get_status");
}

export async function openGggLoginWindow(): Promise<GggAuthStatus> {
  if (!isTauriRuntime()) {
    throw new Error(
      "Account login requires the ExileVault II desktop app.",
    );
  }
  return tauriInvoke<GggAuthStatus>("auth_open_login_window");
}

export async function openGggLoginInDefaultBrowser(): Promise<void> {
  if (isTauriRuntime()) {
    await tauriInvoke("auth_open_in_default_browser");
    return;
  }
  window.open("https://www.pathofexile.com/login", "_blank", "noopener,noreferrer");
}

export async function connectManualGggSession(input: {
  accountName: string;
  poesessid: string;
  cfClearance?: string;
}): Promise<GggAuthStatus> {
  if (!isTauriRuntime()) {
    throw new Error(
      "Secure session storage requires the ExileVault II desktop app.",
    );
  }
  return tauriInvoke<GggAuthStatus>("auth_connect_manual_session", {
    accountName: input.accountName,
    poesessid: input.poesessid,
    cfClearance: input.cfClearance?.trim() || null,
  });
}

export async function captureGggLoginNow(): Promise<GggAuthStatus> {
  if (!isTauriRuntime()) {
    throw new Error("GGG session capture requires the ExileVault II desktop runtime.");
  }
  return tauriInvoke<GggAuthStatus>("auth_capture_login_now");
}

export async function verifyGggSession(): Promise<GggAuthStatus> {
  if (!isTauriRuntime()) {
    throw new Error("GGG session verification requires the ExileVault II desktop runtime.");
  }
  return tauriInvoke<GggAuthStatus>("auth_verify_session");
}

export async function updateGggAccountNameOverride(accountName: string): Promise<GggAuthStatus> {
  if (!isTauriRuntime()) return OFFLINE_AUTH_STATUS;
  return tauriInvoke<GggAuthStatus>("auth_update_account_name", { accountName });
}

export async function disconnectGggAccount(): Promise<GggAuthStatus> {
  if (!isTauriRuntime()) return OFFLINE_AUTH_STATUS;
  return tauriInvoke<GggAuthStatus>("auth_disconnect");
}
