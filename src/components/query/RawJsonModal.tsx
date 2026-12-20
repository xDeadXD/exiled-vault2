import { PoeButton, PoeCloseButton, PoePanel } from "@/components/poe2";
import { useAppStore } from "@/store/useAppStore";
import { useEffect, useState } from "react";
import { AlertTriangle, Check, Code2, Copy, Download, Upload } from "lucide-react";
import { sanitizeUserError } from "@/lib/errors";
import { copyTextToClipboard } from "@/lib/priceCheck";

interface RawJsonModalProps {
  open: boolean;
  initialJson: string;
  queryName: string;
  onImport: (rawJson: string) => Promise<void>;
  onClose: () => void;
}

export function RawJsonModal({
  open,
  initialJson,
  queryName,
  onImport,
  onClose,
}: RawJsonModalProps) {
  const developerMode = useAppStore((s) => s.settings.developerMode);
  const [draft, setDraft] = useState(initialJson);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [applying, setApplying] = useState(false);

  useEffect(() => {
    if (open) {
      setDraft(initialJson);
      setError(null);
      setCopied(false);
    }
  }, [open, initialJson]);

  if (!open) return null;

  const handleCopy = async () => {
    try {
      await copyTextToClipboard(draft);
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
    } catch {
      // ignore
    }
  };

  const handleDownload = () => {
    const slug = (queryName || "poe2-trade-query")
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-|-$/g, "");
    const blob = new Blob([draft], { type: "application/json;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `${slug || "poe2-trade-query"}.json`;
    a.click();
    URL.revokeObjectURL(url);
  };

  const handleApply = async () => {
    setApplying(true);
    setError(null);
    try {
      await onImport(draft);
      onClose();
    } catch (err) {
      setError(sanitizeUserError(err, "Invalid Trade JSON."));
    } finally {
      setApplying(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-[#080706]/80 p-4 backdrop-blur-[2px]"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <PoePanel
        role="dialog"
        aria-modal="true"
        aria-label="Import or export a trade search"
        className="poe-modal flex w-full max-w-[680px] flex-col overflow-y-auto"
      >
        {/* Header */}
        <div className="poe-strip flex items-center justify-between px-4 py-3">
          <div className="flex items-center gap-2">
            <Code2 className="h-4 w-4 text-[#C2A677]" />
            <h2 className="font-display text-[15px] font-semibold text-[#EDE5D5]">
              {developerMode ? "Raw PoE 2 Trade JSON — Import / Export" : "Import or Export a Search"}
            </h2>
          </div>
          <PoeCloseButton aria-label="Close search import" onClick={onClose} />
        </div>

        {/* Body */}
        <div className="flex flex-col gap-2.5 p-4">
          <p className="text-[12px] leading-relaxed text-[#857C6E]">
            Paste any official <code className="text-[#C5BCB0]">pathofexile.com/trade2</code>{" "}
            search data below to load its filters &amp; stat groups directly into the
            builder, or copy/export the active query.
          </p>

          <textarea
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            rows={15}
            spellCheck={false}
            className="poe-input-well poe-field w-full font-mono"
          />

          {error && (
            <div className="poe-inset flex items-start gap-2 border border-[#6E2A2A] bg-[#2B1414] px-3 py-2 text-[11.5px] text-[#F0A4A4]">
              <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
              <span>{error}</span>
            </div>
          )}
        </div>

        {/* Footer */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-[#2A251F] bg-[#12100E] px-4 py-3">
          <div className="flex items-center gap-2">
            <PoeButton
              onClick={() => void handleCopy()}
            >
              {copied ? (
                <Check className="h-3.5 w-3.5 text-[#74DF84]" />
              ) : (
                <Copy className="h-3.5 w-3.5" />
              )}
              <span>{copied ? "Copied" : developerMode ? "Copy JSON" : "Copy Search"}</span>
            </PoeButton>
            <PoeButton
              onClick={handleDownload}
            >
              <Download className="h-3.5 w-3.5" />
              <span>{developerMode ? "Download .json" : "Download Search"}</span>
            </PoeButton>
          </div>

          <div className="flex items-center gap-2">
            <PoeButton
              onClick={onClose}
            >
              Cancel
            </PoeButton>
            <PoeButton
              variant="bronze"
              disabled={applying}
              onClick={() => void handleApply()}
            >
              <Upload className="h-3.5 w-3.5 text-[#DFC38E]" />
              <span>{applying ? "Importing…" : "Import & Apply to Builder"}</span>
            </PoeButton>
          </div>
        </div>
      </PoePanel>
    </div>
  );
}
