import { isTauriRuntime } from "@/lib/tauri";

export interface UpdateCheckResult {
  currentVersion: string;
  latestVersion: string;
  updateAvailable: boolean;
  releaseName: string;
  releaseNotes: string;
  releaseUrl: string;
  publishedAt: string;
  installerUrl: string | null;
  installerName: string | null;
  installerSizeBytes: number | null;
  portableUrl: string | null;
  portableName: string | null;
}

export interface UpdateDownloadProgress {
  stage: "downloading" | "launching" | "done" | string;
  downloadedBytes: number;
  totalBytes: number | null;
  percent: number | null;
}

async function tauriInvoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(command, args);
}

export async function checkForAppUpdates(): Promise<UpdateCheckResult> {
  if (isTauriRuntime()) {
    return tauriInvoke<UpdateCheckResult>("updater_check_for_updates");
  }
  return {
    currentVersion: "1.0.2",
    latestVersion: "1.0.2",
    updateAvailable: false,
    releaseName: "ExileVault II v1.0.2",
    releaseNotes: "",
    releaseUrl: "https://github.com/xDeadXD/exiled-vault2/releases",
    publishedAt: "",
    installerUrl: null,
    installerName: null,
    installerSizeBytes: null,
    portableUrl: null,
    portableName: null,
  };
}

export async function downloadAndInstallUpdate(
  installerUrl: string,
  installerName: string,
): Promise<void> {
  if (!isTauriRuntime()) return;
  await tauriInvoke("updater_download_and_install", { installerUrl, installerName });
}

export async function openReleaseUrl(url: string): Promise<void> {
  if (isTauriRuntime()) {
    await tauriInvoke("updater_open_release_url", { url });
    return;
  }
  window.open(url, "_blank", "noopener,noreferrer");
}

export async function getOverlayScreenshotMode(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return tauriInvoke<boolean>("overlay_get_screenshot_mode");
}

export async function setOverlayScreenshotMode(enabled: boolean): Promise<boolean> {
  if (!isTauriRuntime()) return enabled;
  return tauriInvoke<boolean>("overlay_set_screenshot_mode", { enabled });
}
