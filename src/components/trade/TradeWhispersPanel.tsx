import { useMemo, useState } from "react";
import {
  CheckCircle2,
  MessageSquare,
  Search,
  Trash2,
  Volume2,
  VolumeX,
} from "lucide-react";
import { WhisperCard } from "@/components/trade/WhisperCard";
import { GainBadge } from "@/components/ui/GainBadge";
import { buildPurchaseDraftFromWhisper } from "@/lib/slice5";
import { useAppStore } from "@/store/useAppStore";
import { useMerchantStore } from "@/store/useMerchantStore";
import { useTradeCompanionStore } from "@/store/useTradeCompanionStore";
import type { TradeWhisperRecord } from "@/types/app";

type DirectionTab = "all" | "incoming" | "outgoing";
type StatusTab = "all" | "active" | "done" | "dismissed";

export function TradeWhispersPanel() {
  const settings = useAppStore((s) => s.settings);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const setActiveRoute = useAppStore((s) => s.setActiveRoute);

  const whispers = useTradeCompanionStore((s) => s.whispers);
  const toast = useTradeCompanionStore((s) => s.toast);
  const runSingleAction = useTradeCompanionStore((s) => s.runSingleAction);
  const setStatus = useTradeCompanionStore((s) => s.setStatus);
  const clearAll = useTradeCompanionStore((s) => s.clearAll);

  const openPurchaseBar = useMerchantStore((s) => s.openPurchaseBar);

  const [direction, setDirection] = useState<DirectionTab>("all");
  const [statusFilter, setStatusFilter] = useState<StatusTab>("all");
  const [search, setSearch] = useState("");

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return whispers.filter((w) => {
      if (direction !== "all" && w.direction !== direction) return false;
      if (statusFilter !== "all" && w.status !== statusFilter) return false;
      if (q) {
        const hay = `${w.playerName} ${w.guild} ${w.itemName} ${w.stashTab} ${w.rawMessage}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [whispers, direction, statusFilter, search]);

  const activeCount = useMemo(
    () => whispers.filter((w) => w.status === "active").length,
    [whispers],
  );
  const incomingCount = useMemo(
    () => whispers.filter((w) => w.direction === "incoming").length,
    [whispers],
  );
  const outgoingCount = useMemo(
    () => whispers.filter((w) => w.direction === "outgoing").length,
    [whispers],
  );

  const handleLogPurchaseFromWhisper = (w: TradeWhisperRecord) => {
    openPurchaseBar(null, null, buildPurchaseDraftFromWhisper(w));
  };

  return (
    <div className="flex flex-1 flex-col gap-3.5">
      {/* Controls & Filters Header */}
      <section className="flex flex-col gap-3 rounded-[4px] border border-[#2A251F] bg-[#161412] p-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="text-[14px] font-semibold text-[#EDE5D5]">
              ToS-Safe Trade Whisper Log
            </h2>
            <GainBadge variant={activeCount > 0 ? "gain" : "neutral"}>
              {activeCount} Active
            </GainBadge>
            <span className="text-[11px] text-[#857C6E] tabular-nums">
              {incomingCount} In · {outgoingCount} Out (max 500 stored)
            </span>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            {toast && (
              <GainBadge variant="gain" className="gap-1 px-2 py-0.5 text-[11px]">
                <CheckCircle2 className="h-3 w-3" />
                <span className="max-w-[260px] truncate">{toast}</span>
              </GainBadge>
            )}

            <button
              type="button"
              onClick={() =>
                void updateSettings({
                  whisperSoundEnabled: !settings.whisperSoundEnabled,
                })
              }
              title={
                settings.whisperSoundEnabled
                  ? "Mute incoming trade whisper chime"
                  : "Enable subtle incoming trade whisper chime"
              }
              className={`inline-flex items-center gap-1.5 rounded-[3px] border px-2.5 py-1 text-[11.5px] transition-colors ${
                settings.whisperSoundEnabled
                  ? "border-[#6E5D42] bg-[#3E362A]/70 text-[#EDE5D5]"
                  : "border-[#2A251F] bg-[#1F1C18] text-[#857C6E] hover:text-[#EDE5D5]"
              }`}
            >
              {settings.whisperSoundEnabled ? (
                <Volume2 className="h-3.5 w-3.5 text-[#DFC38E]" />
              ) : (
                <VolumeX className="h-3.5 w-3.5" />
              )}
              <span>{settings.whisperSoundEnabled ? "Chime On" : "Chime Muted"}</span>
            </button>

            {whispers.length > 0 && (
              <button
                type="button"
                onClick={() => void clearAll(statusFilter === "all" ? undefined : statusFilter)}
                className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#4A2B2B] bg-[#241515] px-2.5 py-1 text-[11.5px] text-[#E08A8A] hover:border-[#7A3A3A] hover:text-[#F5B0B0]"
              >
                <Trash2 className="h-3.5 w-3.5" />
                <span>Clear {statusFilter === "all" ? "All" : statusFilter}</span>
              </button>
            )}
          </div>
        </div>

        {/* Search + Direction + Status filter chips */}
        <div className="flex flex-wrap items-center gap-2.5">
          <div className="relative flex-1 min-w-[220px]">
            <Search className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-[#857C6E]" />
            <input
              type="text"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Search player, item name, stash tab..."
              className="h-[32px] w-full rounded-[3px] border border-[#2A251F] bg-[#110F0D] pr-3 pl-8 text-[12px] text-[#EDE5D5] placeholder-[#857C6E] focus:border-[#6E5D42] focus:outline-none"
            />
          </div>

          <div className="flex overflow-hidden rounded-[3px] border border-[#2A251F] bg-[#110F0D]">
            {(
              [
                { id: "all", label: "All" },
                { id: "incoming", label: "Incoming" },
                { id: "outgoing", label: "Outgoing" },
              ] as const
            ).map((d) => (
              <button
                key={d.id}
                type="button"
                onClick={() => setDirection(d.id)}
                className={`px-2.5 py-1 text-[11.5px] transition-colors ${
                  direction === d.id
                    ? "bg-[#3E362A] font-medium text-[#EDE5D5]"
                    : "text-[#857C6E] hover:text-[#C5BCB0]"
                }`}
              >
                {d.label}
              </button>
            ))}
          </div>

          <div className="flex overflow-hidden rounded-[3px] border border-[#2A251F] bg-[#110F0D]">
            {(
              [
                { id: "all", label: "All Status" },
                { id: "active", label: "Active" },
                { id: "done", label: "Done" },
                { id: "dismissed", label: "Dismissed" },
              ] as const
            ).map((st) => (
              <button
                key={st.id}
                type="button"
                onClick={() => setStatusFilter(st.id)}
                className={`px-2.5 py-1 text-[11.5px] transition-colors ${
                  statusFilter === st.id
                    ? "bg-[#3E362A] font-medium text-[#EDE5D5]"
                    : "text-[#857C6E] hover:text-[#C5BCB0]"
                }`}
              >
                {st.label}
              </button>
            ))}
          </div>
        </div>
      </section>

      {/* Whisper Cards Feed */}
      <section className="flex flex-1 flex-col gap-2 rounded-[4px] border border-[#2A251F] bg-[#161412] p-4">
        {filtered.length === 0 ? (
          <div className="flex min-h-[240px] flex-1 flex-col items-center justify-center text-center">
            <MessageSquare className="mb-2.5 h-7 w-7 text-[#4A4033]" />
            <p className="text-[13.5px] font-medium text-[#C5BCB0]">
              {whispers.length === 0
                ? "No trade whispers captured yet"
                : "No whispers match your current filter"}
            </p>
            <p className="mt-1 max-w-[460px] text-[12px] leading-relaxed text-[#857C6E]">
              Incoming and outgoing PoE 2 trade whispers stream automatically from{" "}
              <code className="text-[#C5BCB0]">Client.txt</code>. Every button performs a single
              clipboard copy (100% GGG ToS compliant).
            </p>
            <button
              type="button"
              onClick={() => setActiveRoute("settings")}
              className="mt-3.5 rounded-[3px] border border-[#4A4033] bg-[#1F1C18] px-3.5 py-1.5 text-[12px] text-[#EDE5D5] hover:border-[#6E5D42]"
            >
              Configure Client.txt &amp; Custom Regexes
            </button>
          </div>
        ) : (
          <div className="flex flex-col gap-2">
            {filtered.map((w) => (
              <WhisperCard
                key={w.id}
                whisper={w}
                variant="panel"
                onAction={async (whisper, action) => {
                  await runSingleAction(whisper, action);
                }}
                onSetStatus={setStatus}
                onLogPurchase={handleLogPurchaseFromWhisper}
              />
            ))}
          </div>
        )}
      </section>
    </div>
  );
}
