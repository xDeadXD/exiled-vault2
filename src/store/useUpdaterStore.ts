import { create } from "zustand";
import { sanitizeUserError } from "@/lib/errors";
import {
  checkForAppUpdates,
  downloadAndInstallUpdate,
  openReleaseUrl,
  type UpdateCheckResult,
  type UpdateDownloadProgress,
} from "@/lib/updater";

interface UpdaterStoreState {
  checking: boolean;
  installing: boolean;
  modalOpen: boolean;
  info: UpdateCheckResult | null;
  progress: UpdateDownloadProgress | null;
  error: string | null;
  lastCheckedAt: number | null;

  openModal: () => void;
  closeModal: () => void;
  setProgressDirect: (p: UpdateDownloadProgress | null) => void;
  checkForUpdates: (silent?: boolean) => Promise<UpdateCheckResult | null>;
  installUpdate: () => Promise<void>;
  openReleasesPage: (url?: string) => Promise<void>;
}

export const useUpdaterStore = create<UpdaterStoreState>((set, get) => ({
  checking: false,
  installing: false,
  modalOpen: false,
  info: null,
  progress: null,
  error: null,
  lastCheckedAt: null,

  openModal: () => set({ modalOpen: true }),
  closeModal: () => set({ modalOpen: false }),
  setProgressDirect: (p) => set({ progress: p }),

  checkForUpdates: async (silent = false) => {
    if (get().checking) return get().info;
    set({ checking: true, error: silent ? get().error : null });
    try {
      const res = await checkForAppUpdates();
      set({
        checking: false,
        info: res,
        error: null,
        lastCheckedAt: Math.floor(Date.now() / 1000),
      });
      return res;
    } catch (err) {
      const msg = sanitizeUserError(err, "Could not check for updates right now.");
      set({
        checking: false,
        error: silent ? null : msg,
      });
      return null;
    }
  },

  installUpdate: async () => {
    const info = get().info;
    if (!info?.installerUrl || !info.installerName) {
      if (info?.releaseUrl) await openReleaseUrl(info.releaseUrl);
      return;
    }
    set({ installing: true, error: null, progress: { stage: "downloading", downloadedBytes: 0, totalBytes: info.installerSizeBytes, percent: 0 } });
    try {
      await downloadAndInstallUpdate();
    } catch (err) {
      set({
        installing: false,
        progress: null,
        error: sanitizeUserError(err, "Update download failed."),
      });
    }
  },

  openReleasesPage: async (url) => {
    const target =
      url || get().info?.releaseUrl || "https://github.com/xDeadXD/exiled-vault2/releases";
    await openReleaseUrl(target);
  },
}));
