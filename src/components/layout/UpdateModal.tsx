import { Download, ExternalLink, Loader2, Package, Sparkles, X } from "lucide-react";
import { useUpdaterStore } from "@/store/useUpdaterStore";

function formatMb(bytes: number | null): string {
  if (!bytes || bytes <= 0) return "";
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function UpdateModal() {
  const modalOpen = useUpdaterStore((s) => s.modalOpen);
  const info = useUpdaterStore((s) => s.info);
  const installing = useUpdaterStore((s) => s.installing);
  const progress = useUpdaterStore((s) => s.progress);
  const error = useUpdaterStore((s) => s.error);
  const closeModal = useUpdaterStore((s) => s.closeModal);
  const installUpdate = useUpdaterStore((s) => s.installUpdate);
  const openReleasesPage = useUpdaterStore((s) => s.openReleasesPage);

  if (!modalOpen || !info) return null;

  return (
    <div
      onMouseDown={(e) => {
        if (e.target === e.currentTarget && !installing) closeModal();
      }}
      className="fixed inset-0 z-[80] flex items-center justify-center bg-[#080705]/72 p-4 backdrop-blur-[2px]"
    >
      <div
        role="dialog"
        aria-label="ExileVault II Update Available"
        className="flex w-full max-w-[460px] flex-col gap-3 rounded-[4px] border border-[#6E5D42] bg-[#141210] p-4 text-[#EDE5D5] shadow-[0_22px_54px_rgba(0,0,0,0.92)]"
      >
        <div className="flex items-start justify-between gap-3 border-b border-[#2A251F] pb-2.5">
          <div className="flex items-center gap-2">
            <Sparkles className="h-4 w-4 text-[#DFC38E]" />
            <div>
              <h2 className="font-display text-[17px] font-semibold leading-tight text-[#F2E5C6]">
                {info.updateAvailable ? `Update Available — v${info.latestVersion}` : "ExileVault II is Up to Date"}
              </h2>
              <p className="text-[11px] text-[#857C6E] tabular-nums">
                Current: v{info.currentVersion} · Latest: v{info.latestVersion}
              </p>
            </div>
          </div>
          {!installing && (
            <button
              type="button"
              onClick={closeModal}
              aria-label="Close update dialog"
              className="rounded p-1 text-[#857C6E] hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
            >
              <X className="h-4 w-4" />
            </button>
          )}
        </div>

        {info.releaseNotes.trim() && (
          <div className="max-h-[180px] overflow-y-auto rounded-[3px] border border-[#24201B] bg-[#0E0D0B] p-3 text-[11.5px] leading-relaxed whitespace-pre-wrap text-[#C5BCB0]">
            {info.releaseNotes}
          </div>
        )}

        {installing && progress && (
          <div className="flex flex-col gap-1.5 rounded-[3px] border border-[#4A3D28] bg-[#1B1712] p-2.5 text-[11.5px]">
            <div className="flex items-center justify-between tabular-nums">
              <span className="inline-flex items-center gap-1.5 text-[#DFC38E]">
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
                <span>
                  {progress.stage === "launching"
                    ? "Launching installer..."
                    : "Downloading installer..."}
                </span>
              </span>
              <span className="font-semibold text-[#EDE5D5]">
                {progress.percent !== null ? `${progress.percent}%` : formatMb(progress.downloadedBytes)}
              </span>
            </div>
            <div className="h-1.5 w-full overflow-hidden rounded-full bg-[#2A251F]">
              <div
                style={{ width: `${progress.percent ?? 100}%` }}
                className="h-full bg-[#C8A86B] transition-all"
              />
            </div>
          </div>
        )}

        {error && (
          <div className="rounded-[3px] border border-[#5C2B2B] bg-[#281414] px-3 py-2 text-[11.5px] text-[#F0A4A4]">
            {error}
          </div>
        )}

        <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
          <div className="flex items-center gap-2">
            {info.updateAvailable && info.installerUrl && (
              <button
                type="button"
                disabled={installing}
                onClick={() => void installUpdate()}
                className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#8C7653] bg-[#3E362A] px-3.5 py-1.5 text-[12px] font-semibold text-[#EDE5D5] transition-colors hover:bg-[#4F4332] disabled:opacity-50"
              >
                <Download className="h-3.5 w-3.5 text-[#DFC38E]" />
                <span>
                  {installing
                    ? "Updating..."
                    : `Download & Install${info.installerSizeBytes ? ` (${formatMb(info.installerSizeBytes)})` : ""}`}
                </span>
              </button>
            )}

            {info.portableUrl && (
              <button
                type="button"
                disabled={installing}
                onClick={() => void openReleasesPage(info.portableUrl!)}
                className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#3B3328] bg-[#1F1C18] px-3 py-1.5 text-[11.5px] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5] disabled:opacity-50"
              >
                <Package className="h-3.5 w-3.5 text-[#A48B62]" />
                <span>Portable .zip</span>
              </button>
            )}
          </div>

          <button
            type="button"
            disabled={installing}
            onClick={() => void openReleasesPage(info.releaseUrl)}
            className="inline-flex items-center gap-1 text-[11.5px] text-[#A48B62] hover:text-[#EDE5D5]"
          >
            <span>GitHub Release</span>
            <ExternalLink className="h-3 w-3" />
          </button>
        </div>
      </div>
    </div>
  );
}
