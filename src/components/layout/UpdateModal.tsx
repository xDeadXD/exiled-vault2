import { AppEmblem } from "@/components/ornaments/AppEmblem";
import { PoeButton, PoePanel } from "@/components/poe2";
import { Download, ExternalLink, Loader2, Package } from "lucide-react";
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
      <PoePanel
        heading="Update"
        onClose={installing ? undefined : closeModal}
        closeLabel="Close update dialog"
        role="dialog"
        aria-label="ExileVault II Update Available"
        className="poe-modal poe-update flex w-full max-w-[460px] flex-col gap-3 text-[#EDE5D5]"
      >
        <div className="poe-strip flex items-start justify-between gap-3 pb-2.5">
          <div className="flex items-center gap-2">
            <AppEmblem size={18} />
            <div>
              <p className="font-display text-[15px] font-semibold leading-tight">
                {info.updateAvailable ? `Update Available — v${info.latestVersion}` : "ExileVault II is Up to Date"}
              </p>
              <p className="text-[11px] text-[#857C6E] tabular-nums">
                Current: v{info.currentVersion} · Latest: v{info.latestVersion}
              </p>
            </div>
          </div>
        </div>

        {info.releaseNotes.trim() && (
          <div className="poe-inset max-h-[180px] overflow-y-auto border border-[#24201B] bg-[#0E0D0B] p-3 text-[11.5px] leading-relaxed whitespace-pre-wrap text-[#C5BCB0]">
            {info.releaseNotes}
          </div>
        )}

        {installing && progress && (
          <div className="poe-inset flex flex-col gap-1.5 border border-[#4A3D28] bg-[#1B1712] p-2.5 text-[11.5px]">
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
            <div className="h-1.5 w-full overflow-hidden bg-[#2A251F]">
              <div
                style={{ width: `${progress.percent ?? 100}%` }}
                className="h-full bg-[#C8A86B] transition-all"
              />
            </div>
          </div>
        )}

        {error && (
          <div className="poe-inset border border-[#5C2B2B] bg-[#281414] px-3 py-2 text-[11.5px] text-[#F0A4A4]">
            {error}
          </div>
        )}

        <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
          <div className="flex items-center gap-2">
            {info.updateAvailable && info.installerUrl && (
              <PoeButton
                variant="gold"
                disabled={installing}
                onClick={() => void installUpdate()}
              >
                <Download className="h-3.5 w-3.5 text-[#DFC38E]" />
                <span>
                  {installing
                    ? "Updating..."
                    : `Download & Install${info.installerSizeBytes ? ` (${formatMb(info.installerSizeBytes)})` : ""}`}
                </span>
              </PoeButton>
            )}

            {info.portableUrl && (
              <PoeButton
                disabled={installing}
                onClick={() => void openReleasesPage(info.portableUrl!)}
              >
                <Package className="h-3.5 w-3.5 text-[#A48B62]" />
                <span>Portable .zip</span>
              </PoeButton>
            )}
          </div>

          <PoeButton
            size="xs"
            variant="ghost"
            disabled={installing}
            onClick={() => void openReleasesPage(info.releaseUrl)}
          >
            <span>GitHub Release</span>
            <ExternalLink className="h-3 w-3" />
          </PoeButton>
        </div>
      </PoePanel>
    </div>
  );
}
