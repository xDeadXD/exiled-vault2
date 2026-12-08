import { useState } from "react";
import {
  ArrowLeft,
  ArrowRight,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Clipboard,
  Copy,
  KeyRound,
  Layers,
  RotateCcw,
  SlidersHorizontal,
  Sparkles,
  X,
} from "lucide-react";
import { AssetImage } from "@/components/ui/AssetImage";
import { GainBadge } from "@/components/ui/GainBadge";
import { POE2_STASH_TAB_ICONS } from "@/lib/assets";
import { defaultSpecialtyTabConfigs, STASH_TAB_LAYOUTS } from "@/lib/stash";
import type { GggAuthStatus, StashSetupConfig, StashTabConfig } from "@/types/app";

interface StashSetupModalProps {
  setup: StashSetupConfig;
  authStatus: GggAuthStatus;
  clientTxtConfigured: boolean;
  clipboardHotkey: string;
  onConnectGgg: () => Promise<void>;
  onOpenSettings: () => void;
  onSave: (config: StashSetupConfig) => Promise<void>;
  onClose: () => void;
}

export function StashSetupModal({
  setup,
  authStatus,
  clientTxtConfigured,
  clipboardHotkey,
  onConnectGgg,
  onOpenSettings,
  onSave,
  onClose,
}: StashSetupModalProps) {
  const initialTabs: StashTabConfig[] =
    setup.tabConfigs.length === 10
      ? setup.tabConfigs.map((t) => ({ ...t }))
      : defaultSpecialtyTabConfigs(setup.league);

  const [stepIdx, setStepIdx] = useState(0);
  const [tabs, setTabs] = useState<StashTabConfig[]>(initialTabs);
  const [copied, setCopied] = useState(false);
  const [showExample, setShowExample] = useState(false);
  const [showAdvanced, setShowAdvanced] = useState(false);

  const [autoRefreshOnZone, setAutoRefreshOnZone] = useState(setup.autoRefreshOnZone);
  const [usePoe2scoutUniques, setUsePoe2scoutUniques] = useState(setup.usePoe2scoutUniques);
  const [useListedFallback, setUseListedFallback] = useState(setup.useListedPriceFallback);
  const [stashAutoDetect, setStashAutoDetect] = useState(setup.stashAutoDetect);
  const [saving, setSaving] = useState(false);

  const activeTab = tabs[stepIdx] ?? tabs[0];
  const activeLayout = STASH_TAB_LAYOUTS.find((l) => l.tabKey === activeTab.tabKey);
  const defaultTag = activeLayout?.defaultSentinelTag ?? `~price 99 waystone-${stepIdx + 1}`;
  const tabIconUrl = POE2_STASH_TAB_ICONS[activeTab.tabKey] ?? activeLayout?.iconUrl ?? "";
  const isLastStep = stepIdx === tabs.length - 1;
  const isCustomTag = activeTab.sentinelTag.trim() !== defaultTag;

  const updateActiveTab = (patch: Partial<StashTabConfig>) => {
    setTabs((prev) =>
      prev.map((t, i) => (i === stepIdx ? { ...t, ...patch } : t)),
    );
  };

  const handleCopyTag = async () => {
    const text = activeTab.sentinelTag.trim() || defaultTag;
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      // Fallback copy for non-HTTPS contexts
      const el = document.createElement("textarea");
      el.value = text;
      document.body.appendChild(el);
      el.select();
      document.execCommand("copy");
      document.body.removeChild(el);
    }
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1600);
  };

  const handleSkipCurrent = () => {
    if (activeTab.skipped) {
      updateActiveTab({ skipped: false, enabled: true, trackingMode: "quantities" });
      return;
    }
    updateActiveTab({ skipped: true, enabled: false });
    if (!isLastStep) {
      setStepIdx((i) => Math.min(tabs.length - 1, i + 1));
      setCopied(false);
    }
  };

  const persistAndClose = async (
    trackingMode: "quantities" | "unit_prices_only",
    markCompleted: boolean,
  ) => {
    setSaving(true);
    try {
      const normalizedTabs = tabs.map((t, idx) => ({
        ...t,
        league: setup.league,
        sortOrder: idx,
        sentinelTag: t.sentinelTag.trim() || defaultTag,
        trackingMode:
          trackingMode === "unit_prices_only" ? "unit_prices_only" : t.trackingMode || "quantities",
      }));

      await onSave({
        ...setup,
        trackingMode,
        sentinelFilterMode: "per_tab_sentinel",
        tabConfigs: normalizedTabs,
        autoRefreshOnZone,
        usePoe2scoutUniques,
        useListedPriceFallback: useListedFallback,
        stashAutoDetect,
        setupCompleted: markCompleted ? true : setup.setupCompleted,
      });
      onClose();
    } finally {
      setSaving(false);
    }
  };

  const handleNextOrFinish = () => {
    if (!isLastStep) {
      // Ensure non-skipped active tab stays enabled when advancing
      if (!activeTab.skipped && !activeTab.enabled) {
        updateActiveTab({ enabled: true, trackingMode: "quantities" });
      }
      setStepIdx((i) => Math.min(tabs.length - 1, i + 1));
      setCopied(false);
    } else {
      void persistAndClose("quantities", true);
    }
  };

  const handleDoLater = () => {
    void persistAndClose(
      setup.trackingMode === "unit_prices_only" ? "unit_prices_only" : "quantities",
      false,
    );
  };

  const enabledCount = tabs.filter((t) => t.enabled && !t.skipped).length;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/78 p-4 backdrop-blur-[2px]">
      <div className="flex max-h-[92vh] w-full max-w-[610px] flex-col overflow-hidden rounded-[4px] border border-[#5B4D38] bg-[#141210] shadow-[0_28px_72px_rgba(0,0,0,0.92)]">
        {/* Header matching references/stash-tabs/image.png */}
        <div className="flex items-center justify-between border-b border-[#26221C] px-6 py-4">
          <h2 className="font-display text-[21px] font-semibold tracking-wide text-[#EDE5D5]">
            Set up stash tracking
          </h2>
          <div className="flex items-center gap-2.5 pr-1.5">
            {authStatus.connected ? (
              <GainBadge variant="gain" className="gap-1 text-[10.5px]">
                <CheckCircle2 className="h-3 w-3" />
                <span>{authStatus.accountName}</span>
              </GainBadge>
            ) : (
              <button
                type="button"
                onClick={() => void onConnectGgg()}
                className="inline-flex items-center gap-1 rounded-[3px] border border-[#593E20] bg-[#241A10] px-2.5 py-1 text-[11px] font-medium text-[#E5B869] transition-colors hover:border-[#8C7653] hover:text-[#EDE5D5]"
              >
                <KeyRound className="h-3 w-3" />
                <span>Connect GGG</span>
              </button>
            )}
            <button
              type="button"
              onClick={onClose}
              aria-label="Close stash setup wizard"
              className="rounded p-1 text-[#857C6E] transition-colors hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        {/* Main Stepped Wizard Body */}
        <div className="flex flex-1 flex-col gap-5 overflow-y-auto px-6 py-5">
          <div className="flex flex-col gap-3">
            <p className="text-[13.5px] leading-relaxed text-[#D8D0C3]">
              To track item quantities, make each stash tab public and use the name shown below.
            </p>

            {/* Compact 10-step clickable progress pills */}
            <div className="flex items-center gap-1.5" role="tablist" aria-label="Specialty stash steps">
              {tabs.map((tab, idx) => {
                const isCurrent = idx === stepIdx;
                const isSkipped = tab.skipped;
                const isDone = idx < stepIdx && !isSkipped;
                return (
                  <button
                    key={tab.tabKey}
                    type="button"
                    role="tab"
                    aria-selected={isCurrent}
                    title={`${idx + 1}. ${tab.displayName}${isSkipped ? " (Skipped)" : ""}`}
                    onClick={() => {
                      setStepIdx(idx);
                      setCopied(false);
                    }}
                    className={`h-[5px] flex-1 rounded-full transition-all ${
                      isCurrent
                        ? "bg-[#C8A86B] shadow-[0_0_8px_rgba(200,168,107,0.55)]"
                        : isSkipped
                          ? "bg-[#2A251F] opacity-55"
                          : isDone
                            ? "bg-[#6E5D42]"
                            : "bg-[#2C2720] hover:bg-[#4A4033]"
                    }`}
                  />
                );
              })}
            </div>
          </div>

          {/* Active Specialty Tab Header Row (Icon + Name + "Stash X of 10" + "Skip this stash") */}
          <div className="flex items-center justify-between gap-3 pt-0.5">
            <div className="flex items-center gap-3.5">
              <div className="flex h-[36px] w-[36px] shrink-0 items-center justify-center rounded-[4px] border border-[#2D2720] bg-[#1A1713] shadow-[inset_0_2px_6px_rgba(0,0,0,0.75)]">
                <AssetImage
                  src={tabIconUrl}
                  alt={activeTab.displayName}
                  width={26}
                  height={26}
                  loading="eager"
                  className="h-[26px] w-[26px] object-contain"
                  fallback={<Layers className="h-4 w-4 text-[#A48B62]" />}
                />
              </div>
              <div>
                <div className="flex items-center gap-2">
                  <span className="text-[15px] font-semibold leading-tight text-[#EDE5D5]">
                    {activeTab.displayName}
                  </span>
                  {activeTab.skipped && (
                    <span className="rounded-[2px] border border-[#3B342B] bg-[#1F1C18] px-1.5 py-0.5 text-[10px] font-medium text-[#857C6E]">
                      Skipped
                    </span>
                  )}
                </div>
                <div className="mt-0.5 text-[12px] text-[#857C6E] tabular-nums">
                  Stash {stepIdx + 1} of {tabs.length}
                </div>
              </div>
            </div>

            <button
              type="button"
              onClick={handleSkipCurrent}
              className={`rounded-[4px] border px-4 py-1.5 text-[13px] font-medium transition-colors ${
                activeTab.skipped
                  ? "border-[#6E5D42] bg-[#292219] text-[#DFC38E] hover:bg-[#352C20]"
                  : "border-[#3A332A] bg-[#191613] text-[#EDE5D5] hover:border-[#6E5D42] hover:bg-[#221E19]"
              }`}
            >
              {activeTab.skipped ? "Unskip this stash" : "Skip this stash"}
            </button>
          </div>

          {/* Step 1: Make public */}
          <div className="flex flex-col gap-1">
            <div className="flex items-baseline gap-2 text-[14px] font-semibold text-[#EDE5D5]">
              <span className="tabular-nums">1.</span>
              <span>Make this stash tab public</span>
            </div>
            <p className="pl-5 text-[13px] text-[#9E9586]">
              Open this tab&apos;s settings in the game and enable Public.
            </p>
          </div>

          {/* Step 2: Exact Sentinel Tab Name + Copy + Custom Override */}
          <div className="flex flex-col gap-2">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-baseline gap-2 text-[14px] font-semibold text-[#EDE5D5]">
                <span className="tabular-nums">2.</span>
                <span>Use this exact tab name</span>
              </div>
              {isCustomTag && (
                <button
                  type="button"
                  onClick={() => updateActiveTab({ sentinelTag: defaultTag })}
                  className="inline-flex items-center gap-1 text-[11px] text-[#A48B62] hover:text-[#EDE5D5]"
                >
                  <RotateCcw className="h-3 w-3" />
                  <span>Reset to {defaultTag}</span>
                </button>
              )}
            </div>

            <div className="ml-5 flex items-center gap-1 rounded-[4px] border border-[#342E26] bg-[#110F0D] px-3 py-1 transition-colors focus-within:border-[#6E5D42]">
              <input
                type="text"
                aria-label={`${activeTab.displayName} stash tab name`}
                value={activeTab.sentinelTag}
                onChange={(e) =>
                  updateActiveTab({
                    sentinelTag: e.target.value,
                    skipped: false,
                    enabled: true,
                    trackingMode: "quantities",
                  })
                }
                placeholder={defaultTag}
                className="h-[34px] flex-1 bg-transparent font-mono text-[13.5px] text-[#D8D0C3] placeholder-[#6B6358] focus:outline-none"
              />
              <button
                type="button"
                onClick={() => void handleCopyTag()}
                title="Copy exact tab name to clipboard"
                className="inline-flex h-[30px] items-center gap-1.5 rounded-[3px] px-2 text-[11.5px] text-[#A49A8B] transition-colors hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
              >
                {copied ? (
                  <>
                    <Check className="h-4 w-4 text-[#74DF84]" />
                    <span className="text-[#74DF84]">Copied</span>
                  </>
                ) : (
                  <Copy className="h-4 w-4" />
                )}
              </button>
            </div>
            <p className="pl-5 text-[11.5px] text-[#7D7568]">
              Asking 99 Tier-{stepIdx + 1} Waystones keeps your items completely safe from trade
              whispers while letting ExileVault II query each tab cleanly without Merchant tab
              conflicts.
            </p>
          </div>

          {/* Collapsible "Show in-game example" matching image.png */}
          <div className="border-y border-[#26221C]">
            <button
              type="button"
              onClick={() => setShowExample((v) => !v)}
              className="flex w-full items-center justify-between py-3 text-left text-[13.5px] font-semibold text-[#EDE5D5] transition-colors hover:text-[#DFC38E]"
            >
              <span>Show in-game example</span>
              {showExample ? (
                <ChevronUp className="h-4 w-4 text-[#857C6E]" />
              ) : (
                <ChevronDown className="h-4 w-4 text-[#857C6E]" />
              )}
            </button>

            {showExample && (
              <div className="mb-3.5 rounded-[4px] border border-[#342D23] bg-[#100E0C] p-3.5">
                <div className="mx-auto max-w-[360px] rounded-[3px] border border-[#5B4D38] bg-[#191612] p-3 shadow-[0_8px_20px_rgba(0,0,0,0.75)]">
                  <div className="border-b border-[#2E2820] pb-1.5 text-center font-display text-[12px] tracking-wider text-[#DFC38E] uppercase">
                    Path of Exile 2 — Stash Tab Options
                  </div>
                  <div className="mt-2.5 flex flex-col gap-2 text-[12px]">
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-[#9E9586]">Tab Name:</span>
                      <code className="rounded-[2px] border border-[#4A4033] bg-[#0E0D0B] px-2.5 py-1 font-mono text-[11.5px] text-[#EDE5D5]">
                        {activeTab.sentinelTag.trim() || defaultTag}
                      </code>
                    </div>
                    <div className="flex items-center justify-between">
                      <span className="text-[#9E9586]">Visibility:</span>
                      <span className="inline-flex items-center gap-1.5 text-[#74DF84]">
                        <span className="flex h-3.5 w-3.5 items-center justify-center rounded-[2px] border border-[#6E5D42] bg-[#1A3020]">
                          <Check className="h-2.5 w-2.5" />
                        </span>
                        <span className="font-medium">Public</span>
                      </span>
                    </div>
                  </div>
                </div>
                <p className="mt-2.5 text-center text-[11.5px] leading-relaxed text-[#857C6E]">
                  Right-click the <strong className="text-[#C5BCB0]">{activeTab.displayName}</strong>{" "}
                  tab header in PoE 2, paste the name above, check{" "}
                  <strong className="text-[#C5BCB0]">Public</strong>, and change zones once (e.g.
                  enter Hideout) so GGG indexes the tab.
                </p>
              </div>
            )}
          </div>

          {/* Collapsible Advanced Account / Valuation / Auto-Sync Settings (keeps wizard calm & clean) */}
          <div>
            <button
              type="button"
              onClick={() => setShowAdvanced((v) => !v)}
              className="flex items-center gap-1.5 text-[12px] text-[#857C6E] transition-colors hover:text-[#EDE5D5]"
            >
              <SlidersHorizontal className="h-3.5 w-3.5 text-[#A48B62]" />
              <span>
                Advanced Sync &amp; Valuation Options ({enabledCount}/{tabs.length} tabs active)
              </span>
              {showAdvanced ? (
                <ChevronUp className="h-3.5 w-3.5" />
              ) : (
                <ChevronDown className="h-3.5 w-3.5" />
              )}
            </button>

            {showAdvanced && (
              <div className="mt-2.5 flex flex-col gap-2 rounded-[4px] border border-[#2A251F] bg-[#1A1713] p-3 text-[12px]">
                <label className="flex cursor-pointer items-center justify-between gap-2">
                  <div>
                    <div className="font-medium text-[#EDE5D5]">
                      Auto-Sync Overlay with Open Stash Tab
                    </div>
                    <div className="text-[11px] text-[#857C6E]">
                      Passive read-only screen capture switches specialty overlays automatically and
                      hides when stash closes.
                    </div>
                  </div>
                  <input
                    type="checkbox"
                    checked={stashAutoDetect}
                    onChange={(e) => setStashAutoDetect(e.target.checked)}
                    className="h-4 w-4 accent-[#8C7653]"
                  />
                </label>

                <label className="flex cursor-pointer items-center justify-between gap-2 border-t border-[#26221C] pt-2">
                  <div>
                    <div className="font-medium text-[#EDE5D5]">
                      Auto-Refresh on Zone Change (Client.txt)
                    </div>
                    <div className="text-[11px] text-[#857C6E]">
                      {clientTxtConfigured
                        ? "Refreshes 6s after area transitions (60s cooldown)."
                        : "Set Client.txt in Settings to enable automatic post-zone refreshes."}
                    </div>
                  </div>
                  <input
                    type="checkbox"
                    checked={autoRefreshOnZone}
                    onChange={(e) => setAutoRefreshOnZone(e.target.checked)}
                    className="h-4 w-4 accent-[#8C7653]"
                  />
                </label>

                <label className="flex cursor-pointer items-center justify-between gap-2 border-t border-[#26221C] pt-2">
                  <div>
                    <div className="flex items-center gap-1 font-medium text-[#EDE5D5]">
                      <Sparkles className="h-3 w-3 text-[#DF7F3B]" />
                      <span>Unique Item Market Estimate Fallback</span>
                    </div>
                    <div className="text-[11px] text-[#857C6E]">
                      Values Unique items alongside live poe.ninja exchange data.
                    </div>
                  </div>
                  <input
                    type="checkbox"
                    checked={usePoe2scoutUniques}
                    onChange={(e) => setUsePoe2scoutUniques(e.target.checked)}
                    className="h-4 w-4 accent-[#8C7653]"
                  />
                </label>

                <label className="flex cursor-pointer items-center justify-between gap-2 border-t border-[#26221C] pt-2">
                  <div>
                    <div className="font-medium text-[#EDE5D5]">
                      Use My Listed Buyout for Unpriced Rares
                    </div>
                    <div className="text-[11px] text-[#857C6E]">
                      Sentinel waystone tags are always excluded from valuation.
                    </div>
                  </div>
                  <input
                    type="checkbox"
                    checked={useListedFallback}
                    onChange={(e) => setUseListedFallback(e.target.checked)}
                    className="h-4 w-4 accent-[#8C7653]"
                  />
                </label>

                <div className="flex items-center justify-between gap-2 border-t border-[#26221C] pt-2 text-[11px] text-[#857C6E]">
                  <span className="inline-flex items-center gap-1.5">
                    <Clipboard className="h-3 w-3 text-[#A48B62]" />
                    <span>
                      Private Clipboard Scan: <code className="text-[#C5BCB0]">{clipboardHotkey}</code>
                    </span>
                  </span>
                  <button
                    type="button"
                    onClick={() => {
                      onClose();
                      onOpenSettings();
                    }}
                    className="underline hover:text-[#EDE5D5]"
                  >
                    Open Settings
                  </button>
                </div>
              </div>
            )}
          </div>
        </div>

        {/* Footer matching references/stash-tabs/image.png */}
        <div className="flex flex-wrap items-end justify-between gap-4 border-t border-[#221E19] bg-[#12100E] px-6 py-4">
          <div className="flex flex-col gap-0.5">
            <span className="text-[12.5px] text-[#9E9586]">
              Prefer not to make your stash public?
            </span>
            <button
              type="button"
              disabled={saving}
              onClick={() => void persistAndClose("unit_prices_only", true)}
              className="w-fit text-left text-[13.5px] font-medium text-[#EDE5D5] underline decoration-[#8C7653] underline-offset-4 transition-colors hover:text-[#DFC38E] disabled:opacity-50"
            >
              Continue without tracking quantities
            </button>
          </div>

          <div className="flex items-center gap-2.5 pr-1.5">
            {stepIdx > 0 && (
              <button
                type="button"
                onClick={() => {
                  setStepIdx((i) => Math.max(0, i - 1));
                  setCopied(false);
                }}
                aria-label="Previous stash"
                className="inline-flex h-[38px] items-center justify-center rounded-[4px] border border-[#2D2720] bg-[#181613] px-2.5 text-[#C5BCB0] transition-colors hover:border-[#4A4033] hover:text-[#EDE5D5]"
              >
                <ArrowLeft className="h-4 w-4" />
              </button>
            )}

            <button
              type="button"
              disabled={saving}
              onClick={handleDoLater}
              className="h-[38px] rounded-[4px] border border-[#3A332A] bg-[#181613] px-5 text-[13.5px] font-medium text-[#EDE5D5] transition-colors hover:border-[#6E5D42] hover:bg-[#221E19] disabled:opacity-50"
            >
              Do Later
            </button>

            {/* Ornate Antique-Gold Diamond-Accented Primary Button matching image.png */}
            <button
              type="button"
              disabled={saving}
              onClick={handleNextOrFinish}
              className="group relative inline-flex h-[38px] items-center gap-2 rounded-[4px] border border-[#6E5D42] bg-[#1E1A14] pr-5 pl-5 text-[13.5px] font-semibold text-[#EDE5D5] shadow-[inset_0_0_0_1px_rgba(164,139,98,0.22)] transition-colors hover:border-[#9E8458] hover:bg-[#2B241A] disabled:opacity-50"
            >
              <span>
                {saving
                  ? "Saving..."
                  : isLastStep
                    ? "Finish Setup"
                    : "Next stash"}
              </span>
              {!saving && !isLastStep && <ArrowRight className="h-4 w-4 text-[#DFC38E]" />}
              {!saving && isLastStep && <Check className="h-4 w-4 text-[#74DF84]" />}
              {/* Signature right-edge antique gold diamond ornament */}
              <span
                aria-hidden="true"
                className="pointer-events-none absolute -right-[7px] top-1/2 flex h-[13px] w-[13px] -translate-y-1/2 rotate-45 items-center justify-center border border-[#8C7653] bg-[#141210] transition-colors group-hover:border-[#C8A86B]"
              >
                <span className="h-[5px] w-[5px] bg-[#6E5D42] group-hover:bg-[#C8A86B]" />
              </span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
