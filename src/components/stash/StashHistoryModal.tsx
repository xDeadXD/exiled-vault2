import { useState } from "react";
import { ClipboardPaste, Flag, History, Trash2, X } from "lucide-react";
import { CurrencyGlyph } from "@/components/ui/CurrencyPill";
import { GainBadge } from "@/components/ui/GainBadge";
import { sanitizeUserError } from "@/lib/errors";
import { formatCompactNumber, formatSyncTimestamp } from "@/lib/formatPrice";
import type { StashClipboardItemRecord, StashSnapshotSummary } from "@/types/app";

interface StashHistoryModalProps {
  league: string;
  snapshots: StashSnapshotSummary[];
  activeSnapshotId: number | null;
  onSelectSnapshot: (id: number) => Promise<void>;
  onSetBaseline: (id: number) => Promise<void>;
  onDeleteSnapshot: (id: number) => Promise<void>;
  onClose: () => void;
}

export function StashHistoryModal({
  league,
  snapshots,
  activeSnapshotId,
  onSelectSnapshot,
  onSetBaseline,
  onDeleteSnapshot,
  onClose,
}: StashHistoryModalProps) {
  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/72 p-4 backdrop-blur-[2px]">
      <div className="flex max-h-[84vh] w-full max-w-[680px] flex-col overflow-hidden rounded-[4px] border border-[#6E5D42] bg-[#161412] shadow-[0_24px_60px_rgba(0,0,0,0.88)]">
        <div className="flex items-center justify-between border-b border-[#2A251F] bg-[#12100E] px-5 py-3.5">
          <div className="flex items-center gap-2">
            <History className="h-4 w-4 text-[#C2A677]" />
            <div>
              <h2 className="font-display text-[19px] font-semibold text-[#EDE5D5]">
                Snapshot History ({league})
              </h2>
              <p className="text-[11.5px] text-[#857C6E]">
                Inspect past stash snapshots or pin any checkpoint as your Session Baseline.
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close history"
            className="rounded p-1 text-[#857C6E] hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto p-4">
          {snapshots.length === 0 ? (
            <div className="py-10 text-center text-[12.5px] text-[#857C6E]">
              No stash snapshots captured for {league} yet.
            </div>
          ) : (
            <div className="flex flex-col gap-2">
              {snapshots.map((snap, idx) => {
                const prev = snapshots[idx + 1];
                const deltaEx = prev ? snap.totalValueExalt - prev.totalValueExalt : 0;
                const isSelected = activeSnapshotId === snap.id;
                return (
                  <div
                    key={snap.id}
                    className={`flex flex-wrap items-center justify-between gap-3 rounded-[4px] border px-3.5 py-2.5 transition-colors ${
                      isSelected
                        ? "border-[#6E5D42] bg-[#242019]"
                        : "border-[#2A251F] bg-[#1B1814] hover:border-[#4A4033]"
                    }`}
                  >
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="text-[13px] font-medium text-[#EDE5D5] tabular-nums">
                          {formatSyncTimestamp(snap.capturedAt)}
                        </span>
                        {snap.isSessionBaseline && (
                          <GainBadge variant="gain">Session Baseline</GainBadge>
                        )}
                        {isSelected && <GainBadge variant="neutral">Viewing</GainBadge>}
                      </div>
                      <div className="mt-0.5 text-[11px] text-[#857C6E] tabular-nums">
                        {snap.itemCount} {snap.itemCount === 1 ? "item" : "items"} ·{" "}
                        {snap.tabCount} {snap.tabCount === 1 ? "tab" : "tabs"} ·{" "}
                        {snap.providerSummary}
                        {snap.totalMatches > snap.fetchedCount && (
                          <span className="ml-1.5 text-[#D99B38]">
                            ({snap.fetchedCount}/{snap.totalMatches} fetched)
                          </span>
                        )}
                      </div>
                    </div>

                    <div className="flex items-center gap-3">
                      <div className="text-right tabular-nums">
                        <div className="inline-flex items-center gap-1 text-[13.5px] font-semibold text-[#EDE5D5]">
                          <span>{formatCompactNumber(snap.totalValueExalt)}</span>
                          <CurrencyGlyph kind="exalt" size={14} />
                          <span className="text-[11.5px] font-normal text-[#857C6E]">
                            ({formatCompactNumber(snap.totalValueDivine)} Div)
                          </span>
                        </div>
                        {prev && Math.abs(deltaEx) >= 0.1 && (
                          <div
                            className={`text-[11px] ${
                              deltaEx >= 0 ? "text-[#74DF84]" : "text-[#E05A5A]"
                            }`}
                          >
                            {deltaEx >= 0 ? "+" : ""}
                            {formatCompactNumber(deltaEx)} Ex vs prior
                          </div>
                        )}
                      </div>

                      <div className="flex items-center gap-1.5">
                        <button
                          type="button"
                          onClick={() =>
                            void onSelectSnapshot(snap.id).then(() => onClose())
                          }
                          className="rounded-[3px] border border-[#4A4033] bg-[#1F1C18] px-2.5 py-1 text-[11.5px] text-[#EDE5D5] hover:border-[#6E5D42]"
                        >
                          Inspect
                        </button>
                        {!snap.isSessionBaseline && (
                          <button
                            type="button"
                            onClick={() => void onSetBaseline(snap.id)}
                            title="Set as Session Start baseline"
                            className="inline-flex items-center gap-1 rounded-[3px] border border-[#2A251F] bg-[#161412] px-2 py-1 text-[11px] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
                          >
                            <Flag className="h-3 w-3 text-[#C2A677]" />
                            <span>Baseline</span>
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => void onDeleteSnapshot(snap.id)}
                          title="Delete snapshot"
                          className="rounded p-1 text-[#857C6E] hover:bg-[#3A1B1B] hover:text-[#E05A5A]"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

interface ClipboardScanModalProps {
  league: string;
  hotkey: string;
  items: StashClipboardItemRecord[];
  onScanText: (tabName: string, rawText: string) => Promise<void>;
  onDeleteItem: (id: number) => Promise<void>;
  onCreateSnapshot: () => Promise<void>;
  onClose: () => void;
}

export function ClipboardScanModal({
  league,
  hotkey,
  items,
  onScanText,
  onDeleteItem,
  onCreateSnapshot,
  onClose,
}: ClipboardScanModalProps) {
  const [tabName, setTabName] = useState("Clipboard Scan");
  const [rawText, setRawText] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const handleScan = async () => {
    setBusy(true);
    setError(null);
    try {
      await onScanText(tabName.trim() || "Clipboard Scan", rawText);
      setRawText("");
    } catch (err) {
      setError(sanitizeUserError(err, "Failed to parse clipboard item."));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/72 p-4 backdrop-blur-[2px]">
      <div className="flex max-h-[86vh] w-full max-w-[600px] flex-col overflow-hidden rounded-[4px] border border-[#6E5D42] bg-[#161412] shadow-[0_24px_60px_rgba(0,0,0,0.88)]">
        <div className="flex items-center justify-between border-b border-[#2A251F] bg-[#12100E] px-5 py-3.5">
          <div className="flex items-center gap-2">
            <ClipboardPaste className="h-4 w-4 text-[#C2A677]" />
            <div>
              <h2 className="font-display text-[19px] font-semibold text-[#EDE5D5]">
                Manual Clipboard Stash Scanner ({hotkey})
              </h2>
              <p className="text-[11.5px] text-[#857C6E]">
                Catalog private non-public items for {league} and value them live via poe.ninja +
                community market indexes.
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close clipboard scanner"
            className="rounded p-1 text-[#857C6E] hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="flex flex-1 flex-col gap-3.5 overflow-y-auto p-5">
          <div>
            <label className="mb-1 block text-[11.5px] font-medium text-[#C5BCB0]">
              Target Local Tab Name
            </label>
            <input
              type="text"
              value={tabName}
              onChange={(e) => setTabName(e.target.value)}
              className="h-[34px] w-full rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-3 text-[12.5px] text-[#EDE5D5] focus:border-[#6E5D42] focus:outline-none"
            />
          </div>

          <div>
            <label className="mb-1 block text-[11.5px] font-medium text-[#C5BCB0]">
              Paste PoE 2 Ctrl+C Item Text (or leave empty to read OS clipboard in desktop app)
            </label>
            <textarea
              rows={6}
              value={rawText}
              onChange={(e) => setRawText(e.target.value)}
              placeholder={"Item Class: Stackable Currency\nRarity: Currency\nDivine Orb\n--------\nStack Size: 5/20"}
              className="w-full resize-none rounded-[3px] border border-[#2A251F] bg-[#110F0D] p-2.5 font-mono text-[11.5px] text-[#EDE5D5] placeholder-[#857C6E] focus:border-[#6E5D42] focus:outline-none"
            />
          </div>

          {error && (
            <div className="rounded-[3px] border border-[#5C2B2B] bg-[#281414] px-3 py-2 text-[12px] text-[#E08A8A]">
              {error}
            </div>
          )}

          <div className="flex items-center justify-between">
            <span className="text-[11.5px] text-[#857C6E]">
              {items.length} scanned item{items.length === 1 ? "" : "s"} queued for {league}
            </span>
            <div className="flex items-center gap-2">
              <button
                type="button"
                disabled={busy}
                onClick={() => void handleScan()}
                className="rounded-[3px] border border-[#4A4033] bg-[#1F1C18] px-3.5 py-1.5 text-[12px] font-medium text-[#EDE5D5] hover:border-[#6E5D42] disabled:opacity-50"
              >
                {busy ? "Scanning..." : "Add Item"}
              </button>
              <button
                type="button"
                disabled={items.length === 0 || busy}
                onClick={() =>
                  void onCreateSnapshot().then(() => onClose())
                }
                className="rounded-[3px] border border-[#6E5D42] bg-[#3E362A] px-3.5 py-1.5 text-[12px] font-semibold text-[#EDE5D5] hover:bg-[#4D4232] disabled:opacity-45"
              >
                Value &amp; Capture Snapshot
              </button>
            </div>
          </div>

          {items.length > 0 && (
            <div className="mt-1 divide-y divide-[#231F1A] rounded-[3px] border border-[#2A251F] bg-[#12100E]">
              {items.map((it) => (
                <div
                  key={it.id}
                  className="flex items-center justify-between px-3 py-2 text-[12px]"
                >
                  <div>
                    <span className="font-medium text-[#EDE5D5]">
                      {it.stackSize > 1 ? `${it.stackSize}× ` : ""}
                      {it.name}
                    </span>
                    <span className="ml-2 text-[11px] text-[#857C6E]">
                      [{it.tabName}] · {it.rarity}
                    </span>
                  </div>
                  <button
                    type="button"
                    onClick={() => void onDeleteItem(it.id)}
                    aria-label={`Remove ${it.name}`}
                    className="rounded p-1 text-[#857C6E] hover:bg-[#3A1B1B] hover:text-[#E05A5A]"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
