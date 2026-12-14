import { useEffect, useState } from "react";
import { AlertTriangle, Check, Code2, Copy, Download, Upload, X } from "lucide-react";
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
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Raw PoE 2 Trade JSON Import and Export"
        className="flex w-full max-w-[680px] flex-col overflow-hidden rounded-[4px] border border-[#6E5D42] bg-[#141210] shadow-[0_24px_56px_rgba(0,0,0,0.9)]"
      >
        {/* Header */}
        <div className="flex items-center justify-between border-b border-[#2A251F] bg-[#12100E] px-4 py-3">
          <div className="flex items-center gap-2">
            <Code2 className="h-4 w-4 text-[#C2A677]" />
            <h2 className="font-display text-[15px] font-semibold text-[#EDE5D5]">
              Raw PoE 2 Trade JSON — Import / Export
            </h2>
          </div>
          <button
            type="button"
            aria-label="Close raw JSON modal"
            onClick={onClose}
            className="rounded p-1 text-[#857C6E] hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Body */}
        <div className="flex flex-col gap-2.5 p-4">
          <p className="text-[12px] leading-relaxed text-[#857C6E]">
            Paste any official <code className="text-[#C5BCB0]">pathofexile.com/trade2</code>{" "}
            search JSON payload below to load its filters &amp; stat groups directly into the
            builder, or copy/export the active query.
          </p>

          <textarea
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            rows={15}
            spellCheck={false}
            className="w-full rounded-[3px] border border-[#2A251F] bg-[#0D0C0A] p-3 font-mono text-[11.5px] leading-relaxed text-[#EDE5D5] focus:border-[#6E5D42] focus:outline-none"
          />

          {error && (
            <div className="flex items-start gap-2 rounded-[3px] border border-[#6E2A2A] bg-[#2B1414] px-3 py-2 text-[11.5px] text-[#F0A4A4]">
              <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
              <span>{error}</span>
            </div>
          )}
        </div>

        {/* Footer */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-[#2A251F] bg-[#12100E] px-4 py-3">
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => void handleCopy()}
              className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-1.5 text-[11.5px] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
            >
              {copied ? (
                <Check className="h-3.5 w-3.5 text-[#74DF84]" />
              ) : (
                <Copy className="h-3.5 w-3.5" />
              )}
              <span>{copied ? "Copied" : "Copy JSON"}</span>
            </button>
            <button
              type="button"
              onClick={handleDownload}
              className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-1.5 text-[11.5px] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
            >
              <Download className="h-3.5 w-3.5" />
              <span>Download .json</span>
            </button>
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={onClose}
              className="rounded-[3px] border border-[#2A251F] bg-[#161412] px-3 py-1.5 text-[11.5px] text-[#857C6E] hover:text-[#EDE5D5]"
            >
              Cancel
            </button>
            <button
              type="button"
              disabled={applying}
              onClick={() => void handleApply()}
              className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#6E5D42] bg-[#3E362A] px-3.5 py-1.5 text-[11.5px] font-semibold text-[#EDE5D5] hover:bg-[#4D4233] disabled:opacity-50"
            >
              <Upload className="h-3.5 w-3.5 text-[#DFC38E]" />
              <span>{applying ? "Importing…" : "Import & Apply to Builder"}</span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
