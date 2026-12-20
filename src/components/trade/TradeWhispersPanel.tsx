import { PoeButton, PoePanel, PoeInputWell } from "@/components/poe2";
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
      <PoePanel variant="recessed" className="poe-card flex flex-col gap-3">
        <div className="poe-strip flex flex-wrap items-center justify-between gap-3">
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

            <PoeButton
              size="xs"
              variant={settings.whisperSoundEnabled ? "gold" : "iron"}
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
            >
              {settings.whisperSoundEnabled ? (
                <Volume2 className="h-3.5 w-3.5 text-[#DFC38E]" />
              ) : (
                <VolumeX className="h-3.5 w-3.5" />
              )}
              <span>{settings.whisperSoundEnabled ? "Chime On" : "Chime Muted"}</span>
            </PoeButton>

            {whispers.length > 0 && (
              <PoeButton
                size="xs"
                variant="crimson"
                onClick={() => void clearAll(statusFilter === "all" ? undefined : statusFilter)}
              >
                <Trash2 className="h-3.5 w-3.5" />
                <span>Clear {statusFilter === "all" ? "All" : statusFilter}</span>
              </PoeButton>
            )}
          </div>
        </div>

        {/* Search + Direction + Status filter chips */}
        <div className="flex flex-wrap items-center gap-2.5">
          <div className="relative flex-1 min-w-[220px]">
            <Search className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-[#857C6E]" />
            <PoeInputWell
              type="text"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Search player, item name, stash tab..."
              className="poe-field h-[32px] w-full pr-3 pl-8"
            />
          </div>

          <div className="poe-inset flex overflow-hidden border border-[#2A251F] bg-[#110F0D]">
            {(
              [
                { id: "all", label: "All" },
                { id: "incoming", label: "Incoming" },
                { id: "outgoing", label: "Outgoing" },
              ] as const
            ).map((d) => (
              <PoeButton
                size="xs"
                variant={direction === d.id ? "gold" : "iron"}
                key={d.id}
                onClick={() => setDirection(d.id)}
              >
                {d.label}
              </PoeButton>
            ))}
          </div>

          <div className="poe-inset flex overflow-hidden border border-[#2A251F] bg-[#110F0D]">
            {(
              [
                { id: "all", label: "All Status" },
                { id: "active", label: "Active" },
                { id: "done", label: "Done" },
                { id: "dismissed", label: "Dismissed" },
              ] as const
            ).map((st) => (
              <PoeButton
                size="xs"
                variant={statusFilter === st.id ? "gold" : "iron"}
                key={st.id}
                onClick={() => setStatusFilter(st.id)}
              >
                {st.label}
              </PoeButton>
            ))}
          </div>
        </div>
      </PoePanel>

      {/* Whisper Cards Feed */}
      <PoePanel variant="recessed" className="poe-card flex flex-1 flex-col gap-2">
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
            <PoeButton
              variant="bronze"
              onClick={() => setActiveRoute("settings")}
              className="mt-3.5"
            >
              {settings.developerMode ? "Configure Client.txt & Custom Regexes" : "Configure Client.txt"}
            </PoeButton>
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
      </PoePanel>
    </div>
  );
}
