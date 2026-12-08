import { useState } from "react";
import {
  ArrowDownLeft,
  ArrowUpRight,
  Check,
  Clock,
  Copy,
  Handshake,
  LogOut,
  MessageSquare,
  RotateCcw,
  ShoppingBag,
  ThumbsUp,
  UserPlus,
  X,
} from "lucide-react";
import { CurrencyGlyph, type CurrencyKind } from "@/components/ui/CurrencyPill";
import { formatCompactNumber } from "@/lib/formatPrice";
import type { TradeWhisperAction, TradeWhisperRecord } from "@/types/app";

function resolveCurrencyGlyph(slug: string): CurrencyKind | null {
  const s = slug.trim().toLowerCase();
  if (s === "divine" || s === "div") return "divine";
  if (s === "exalt" || s === "exalted" || s === "ex") return "exalt";
  if (s === "chaos" || s === "c") return "chaos";
  if (s === "annul") return "annul";
  if (s === "mirror") return "mirror";
  return null;
}

function formatRelTime(tsSec: number): string {
  const diff = Math.max(0, Math.floor(Date.now() / 1000) - tsSec);
  if (diff < 60) return `${diff}s`;
  const m = Math.floor(diff / 60);
  if (m < 60) return `${m}m`;
  const h = Math.floor(m / 60);
  if (h < 24) return `${h}h`;
  return `${Math.floor(h / 24)}d`;
}

interface WhisperCardProps {
  whisper: TradeWhisperRecord;
  variant?: "hud" | "dock" | "panel";
  onAction: (whisper: TradeWhisperRecord, action: TradeWhisperAction) => Promise<void> | void;
  onSetStatus: (id: number, status: "active" | "done" | "dismissed") => Promise<void> | void;
  onLogPurchase?: (whisper: TradeWhisperRecord) => void;
}

export function WhisperCard({
  whisper,
  variant = "dock",
  onAction,
  onSetStatus,
  onLogPurchase,
}: WhisperCardProps) {
  const [recentAction, setRecentAction] = useState<TradeWhisperAction | null>(null);
  const isIncoming = whisper.direction === "incoming";
  const glyph = resolveCurrencyGlyph(whisper.priceCurrency);
  const isCompact = variant === "hud" || variant === "dock";

  const triggerAction = async (action: TradeWhisperAction) => {
    await onAction(whisper, action);
    setRecentAction(action);
    setTimeout(() => {
      setRecentAction((cur) => (cur === action ? null : cur));
    }, 1400);
  };

  const btnBase = isCompact
    ? "inline-flex items-center gap-1 rounded-[2px] border px-1.5 py-0.5 text-[10px] font-medium transition-colors"
    : "inline-flex items-center gap-1 rounded-[3px] border px-2 py-1 text-[11px] font-medium transition-colors";

  const actionBtnClass = (action: TradeWhisperAction, accent = false) =>
    `${btnBase} ${
      recentAction === action
        ? "border-[#294D33] bg-[#1A3020] text-[#74DF84]"
        : accent
          ? "border-[#6E5D42] bg-[#3E362A]/75 text-[#EDE5D5] hover:bg-[#4E4333]"
          : "border-[#362F26] bg-[#1F1C18] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
    }`;

  return (
    <div
      className={`rounded-[4px] border transition-colors ${
        whisper.inHideout
          ? "border-[#2F593A] bg-[#161C17]"
          : whisper.status === "active"
            ? "border-[#3B3328] bg-[#191613]"
            : "border-[#2A251F] bg-[#141210]/85 opacity-80"
      } ${variant === "hud" ? "px-2.5 py-2" : variant === "dock" ? "px-2.5 py-2" : "px-3.5 py-2.5"}`}
    >
      {/* Top Row: Direction Pill + Player + Guild + In-Hideout Dot + Price + Age */}
      <div className="flex items-center justify-between gap-2">
        <div className="flex min-w-0 items-center gap-1.5">
          <span
            className={`inline-flex shrink-0 items-center gap-0.5 rounded-[2px] border px-1 py-0.2 text-[9px] font-bold tracking-wider uppercase ${
              isIncoming
                ? "border-[#294D33] bg-[#1A3020] text-[#74DF84]"
                : "border-[#594722] bg-[#261E10] text-[#DFC38E]"
            }`}
          >
            {isIncoming ? (
              <ArrowDownLeft className="h-2.5 w-2.5" />
            ) : (
              <ArrowUpRight className="h-2.5 w-2.5" />
            )}
            <span>{isIncoming ? "IN" : "OUT"}</span>
          </span>

          <span
            title={
              whisper.guild
                ? `${whisper.playerName} <${whisper.guild}>`
                : whisper.playerName
            }
            className="truncate text-[12px] font-semibold text-[#EDE5D5]"
          >
            {whisper.playerName}
          </span>

          {whisper.guild && !isCompact && (
            <span className="hidden truncate text-[10px] text-[#857C6E] sm:inline">
              &lt;{whisper.guild}&gt;
            </span>
          )}

          {whisper.inHideout && variant !== "dock" && (
            <span
              title={`${whisper.playerName} joined your area`}
              className="inline-flex shrink-0 items-center gap-1 rounded-full border border-[#294D33] bg-[#1A3020] px-1.5 py-0.2 text-[9.5px] font-semibold text-[#74DF84]"
            >
              <span className="h-1.5 w-1.5 rounded-full bg-[#74DF84] animate-pulse" />
              <span>In Hideout</span>
            </span>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-1.5 tabular-nums">
          {whisper.priceAmount !== null && (
            <span className="inline-flex items-center gap-1 text-[12px] font-semibold text-[#EDE5D5]">
              <span>{formatCompactNumber(whisper.priceAmount)}</span>
              {glyph ? (
                <CurrencyGlyph kind={glyph} size={13} />
              ) : (
                <span className="text-[10px] font-normal text-[#A48B62]">
                  {whisper.priceCurrency}
                </span>
              )}
            </span>
          )}
          <span className="text-[10px] text-[#857C6E]">{formatRelTime(whisper.receivedAt)}</span>
          {isCompact && whisper.status === "active" && (
            <div className="ml-0.5 flex items-center gap-0.5">
              <button
                type="button"
                title="Mark trade done"
                onClick={() => void onSetStatus(whisper.id, "done")}
                className="rounded-[2px] border border-[#294D33] bg-[#1A3020]/80 p-0.5 text-[#74DF84] hover:bg-[#24422C]"
              >
                <Check className="h-2.5 w-2.5" />
              </button>
              <button
                type="button"
                title="Dismiss whisper"
                onClick={() => void onSetStatus(whisper.id, "dismissed")}
                className="rounded-[2px] border border-[#362F26] bg-[#1F1C18] p-0.5 text-[#857C6E] hover:border-[#6E2A2A] hover:text-[#E05A5A]"
              >
                <X className="h-2.5 w-2.5" />
              </button>
            </div>
          )}
        </div>
      </div>

      {/* Item Row + Stash Tab Coordinates (+ Dock In-Hideout Badge to preserve player name room) */}
      <div className="mt-1 flex flex-wrap items-center justify-between gap-x-2 gap-y-1 text-[11.5px]">
        <span className="min-w-0 truncate font-medium text-[#DFC38E]" title={whisper.itemName}>
          {whisper.itemName}
        </span>

        <div className="flex shrink-0 items-center gap-1">
          {whisper.inHideout && variant === "dock" && (
            <span
              title={`${whisper.playerName} joined your area`}
              className="inline-flex shrink-0 items-center gap-1 rounded-full border border-[#294D33] bg-[#1A3020] px-1.5 py-0.2 text-[9px] font-semibold text-[#74DF84]"
            >
              <span className="h-1.5 w-1.5 rounded-full bg-[#74DF84] animate-pulse" />
              <span>In Hideout</span>
            </span>
          )}
          {whisper.stashTab && (
            <span className="shrink-0 rounded-[2px] border border-[#2A251F] bg-[#110F0D] px-1.5 py-0.2 text-[10px] text-[#C5BCB0] tabular-nums">
              {whisper.stashTab}
              {whisper.stashX !== null && whisper.stashY !== null
                ? ` (${whisper.stashX}, ${whisper.stashY})`
                : ""}
            </span>
          )}
        </div>
      </div>

      {/* Single-Action ToS-Safe Buttons (1 manual clipboard copy per click) */}
      <div className="mt-2 flex flex-wrap items-center justify-between gap-1.5">
        <div className="flex flex-wrap items-center gap-1">
          {isIncoming ? (
            <>
              <button
                type="button"
                title={`Copy "/invite ${whisper.playerName}"`}
                onClick={() => void triggerAction("invite")}
                className={actionBtnClass("invite", true)}
              >
                {recentAction === "invite" ? (
                  <Check className="h-2.5 w-2.5" />
                ) : (
                  <UserPlus className="h-2.5 w-2.5 text-[#DFC38E]" />
                )}
                <span>Invite</span>
              </button>
              <button
                type="button"
                title={`Copy "/tradewith ${whisper.playerName}"`}
                onClick={() => void triggerAction("trade")}
                className={actionBtnClass("trade")}
              >
                {recentAction === "trade" ? (
                  <Check className="h-2.5 w-2.5" />
                ) : (
                  <Handshake className="h-2.5 w-2.5 text-[#C2A677]" />
                )}
                <span>Trade</span>
              </button>
              <button
                type="button"
                title={`Copy "@${whisper.playerName} 1 min, in map"`}
                onClick={() => void triggerAction("busy")}
                className={actionBtnClass("busy")}
              >
                {recentAction === "busy" ? (
                  <Check className="h-2.5 w-2.5" />
                ) : (
                  <Clock className="h-2.5 w-2.5 text-[#D99B38]" />
                )}
                <span>Busy</span>
              </button>
              <button
                type="button"
                title={`Copy "@${whisper.playerName} Thanks, gl!"`}
                onClick={() => void triggerAction("thanks")}
                className={actionBtnClass("thanks")}
              >
                {recentAction === "thanks" ? (
                  <Check className="h-2.5 w-2.5" />
                ) : (
                  <ThumbsUp className="h-2.5 w-2.5 text-[#74DF84]" />
                )}
                <span>Thanks</span>
              </button>
              <button
                type="button"
                title={`Copy "/kick ${whisper.playerName}"`}
                onClick={() => void triggerAction("kick")}
                className={actionBtnClass("kick")}
              >
                {recentAction === "kick" ? (
                  <Check className="h-2.5 w-2.5" />
                ) : (
                  <LogOut className="h-2.5 w-2.5 text-[#E05A5A]" />
                )}
                <span>Kick</span>
              </button>
              <button
                type="button"
                title={`Copy item name "${whisper.itemName}" for stash search`}
                onClick={() => void triggerAction("item")}
                className={actionBtnClass("item")}
              >
                {recentAction === "item" ? (
                  <Check className="h-2.5 w-2.5" />
                ) : (
                  <Copy className="h-2.5 w-2.5 text-[#A48B62]" />
                )}
                <span>Item</span>
              </button>
            </>
          ) : (
            <>
              <button
                type="button"
                title={`Copy "@${whisper.playerName} ${whisper.rawMessage}"`}
                onClick={() => void triggerAction("re_whisper")}
                className={actionBtnClass("re_whisper", true)}
              >
                {recentAction === "re_whisper" ? (
                  <Check className="h-2.5 w-2.5" />
                ) : (
                  <MessageSquare className="h-2.5 w-2.5 text-[#DFC38E]" />
                )}
                <span>Re-Whisper</span>
              </button>
              <button
                type="button"
                title={`Copy "@${whisper.playerName} Thanks, gl!"`}
                onClick={() => void triggerAction("thanks")}
                className={actionBtnClass("thanks")}
              >
                {recentAction === "thanks" ? (
                  <Check className="h-2.5 w-2.5" />
                ) : (
                  <ThumbsUp className="h-2.5 w-2.5 text-[#74DF84]" />
                )}
                <span>Thanks</span>
              </button>
              {onLogPurchase && (
                <button
                  type="button"
                  title="Open Purchase Ledger prefilled with item, price, and seller"
                  onClick={() => onLogPurchase(whisper)}
                  className={`${btnBase} border-[#294D33] bg-[#1A3020]/80 text-[#74DF84] hover:bg-[#23412B]`}
                >
                  <ShoppingBag className="h-2.5 w-2.5" />
                  <span>Log Purchase</span>
                </button>
              )}
            </>
          )}
        </div>

        {/* Done / Dismiss / Reopen controls (compact active controls live in top-right header to prevent orphan bottom row) */}
        {(!isCompact || whisper.status !== "active") && (
          <div className="flex items-center gap-1">
            {whisper.status === "active" ? (
              <>
                <button
                  type="button"
                  title="Mark trade done"
                  onClick={() => void onSetStatus(whisper.id, "done")}
                  className="rounded-[2px] border border-[#294D33] bg-[#1A3020]/70 p-1 text-[#74DF84] hover:bg-[#24422C]"
                >
                  <Check className="h-3 w-3" />
                </button>
                <button
                  type="button"
                  title="Dismiss whisper"
                  onClick={() => void onSetStatus(whisper.id, "dismissed")}
                  className="rounded-[2px] border border-[#362F26] bg-[#1F1C18] p-1 text-[#857C6E] hover:border-[#6E2A2A] hover:text-[#E05A5A]"
                >
                  <X className="h-3 w-3" />
                </button>
              </>
            ) : (
              <button
                type="button"
                title="Restore to Active"
                onClick={() => void onSetStatus(whisper.id, "active")}
                className="inline-flex items-center gap-1 rounded-[2px] border border-[#362F26] bg-[#1F1C18] px-1.5 py-0.5 text-[10px] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
              >
                <RotateCcw className="h-2.5 w-2.5" />
                <span>Reopen</span>
              </button>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
