import { PoeButton, PoePanel, PoePlate, PoeInputWell, type PoePlateTone } from "@/components/poe2";
import { sanitizeUserError } from "@/lib/errors";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  Bookmark,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Copy,
  Edit3,
  FlaskConical,
  RotateCcw,
  Save,
  Search,
  ShieldAlert,
  Sparkles,
  Trash2,
  X,
  XCircle,
} from "lucide-react";
import { copyTextToClipboard } from "@/lib/priceCheck";
import { getBuiltinWaystoneExamples, testWaystoneRegex } from "@/lib/slice6";
import type { WaystoneBoundKey } from "@/lib/waystoneRegex";
import { useAppStore } from "@/store/useAppStore";
import { useSlice6Store } from "@/store/useSlice6Store";
import type {
  WaystoneModDefinition,
  WaystoneRarityFilter,
  WaystoneRegexPresetRecord,
  WaystoneTestResult,
  WaystoneTriState,
} from "@/types/app";

const SEVERITY_ORDER = ["Deadly", "Caution", "Annoying"] as const;

const SEVERITY_META: Record<
  string,
  {
    title: string;
    subtitle: string;
    dot: string;
    tone: PoePlateTone;
  }
> = {
  Deadly: {
    title: "Deadly Modifiers",
    subtitle: "Build-bricking & one-shot hazards (Elemental Penetration, Minus Max Res, Less Recovery)",
    dot: "bg-[#E05A5A]",
    tone: "crimson",
  },
  Caution: {
    title: "Caution Modifiers",
    subtitle: "High damage pressure, monster speed/crit, and dangerous map curses",
    dot: "bg-[#D99B38]",
    tone: "unique",
  },
  Annoying: {
    title: "Annoying / Utility Modifiers",
    subtitle: "Ground effects, threshold/resistance bumps, and slowdown modifiers",
    dot: "bg-[#A48B62]",
    tone: "gold",
  },
  Bonus: {
    title: "Desired Positive Modifiers (Include)",
    subtitle: "Match Waystones carrying Abyssal bonuses, extra rare modifiers, or Delirium rewards",
    dot: "bg-[#74DF84]",
    tone: "gem",
  },
};

interface PropertyFieldDef {
  key: string;
  label: string;
  unit: string;
  domainHint: string;
  minKey: WaystoneBoundKey;
  maxKey: WaystoneBoundKey;
  minPlaceholder: string;
  maxPlaceholder: string;
  supportsZeroAll: boolean;
}

const WAYSTONE_PROPERTY_FIELDS: readonly PropertyFieldDef[] = [
  {
    key: "tier",
    label: "Waystone Tier",
    unit: "",
    domainHint: "1–16",
    minKey: "minTier",
    maxKey: "maxTier",
    minPlaceholder: "15",
    maxPlaceholder: "16",
    supportsZeroAll: false,
  },
  {
    key: "revives",
    label: "Revives Available",
    unit: "",
    domainHint: "0–6",
    minKey: "minRevives",
    maxKey: "maxRevives",
    minPlaceholder: "0",
    maxPlaceholder: "6",
    supportsZeroAll: true,
  },
  {
    key: "iir",
    label: "Item Rarity %",
    unit: "%",
    domainHint: "0–999",
    minKey: "minIir",
    maxKey: "maxIir",
    minPlaceholder: "80",
    maxPlaceholder: "200",
    supportsZeroAll: true,
  },
  {
    key: "packSize",
    label: "Pack Size %",
    unit: "%",
    domainHint: "0–999",
    minKey: "minPackSize",
    maxKey: "maxPackSize",
    minPlaceholder: "20",
    maxPlaceholder: "40",
    supportsZeroAll: true,
  },
  {
    key: "monsterRarity",
    label: "Monster Rarity %",
    unit: "%",
    domainHint: "0–999",
    minKey: "minMonsterRarity",
    maxKey: "maxMonsterRarity",
    minPlaceholder: "20",
    maxPlaceholder: "100",
    supportsZeroAll: true,
  },
  {
    key: "monsterEffectiveness",
    label: "Monster Effectiveness %",
    unit: "%",
    domainHint: "0–999",
    minKey: "minMonsterEffectiveness",
    maxKey: "maxMonsterEffectiveness",
    minPlaceholder: "15",
    maxPlaceholder: "60",
    supportsZeroAll: true,
  },
  {
    key: "waystoneChance",
    label: "Waystone Drop Chance %",
    unit: "%",
    domainHint: "0–999",
    minKey: "minWaystoneChance",
    maxKey: "maxWaystoneChance",
    minPlaceholder: "80",
    maxPlaceholder: "250",
    supportsZeroAll: true,
  },
] as const;

const TRI_STATE_OPTIONS: readonly { value: WaystoneTriState; label: string }[] = [
  { value: "any", label: "Any" },
  { value: "only", label: "Only" },
  { value: "exclude", label: "Exclude" },
];

const RARITY_OPTIONS: readonly { value: WaystoneRarityFilter; label: string }[] = [
  { value: "any", label: "Any" },
  { value: "normal", label: "Normal" },
  { value: "magic", label: "Magic" },
  { value: "rare", label: "Rare" },
];

function summarizePresetBounds(preset: WaystoneRegexPresetRecord): string[] {
  const parts: string[] = [];
  const fmtRange = (label: string, lo: number | null, hi: number | null, unit = "") => {
    if (lo === null && hi === null) return;
    if (lo !== null && hi !== null) {
      parts.push(lo === hi ? `${label} ${lo}${unit}` : `${label} ${lo}–${hi}${unit}`);
    } else if (lo !== null) {
      parts.push(lo === 0 && label !== "T" ? `${label} 0+${unit}` : `${label} ≥${lo}${unit}`);
    } else if (hi !== null) {
      parts.push(`${label} ≤${hi}${unit}`);
    }
  };
  fmtRange("T", preset.minTier, preset.maxTier);
  fmtRange("Rev", preset.minRevives, preset.maxRevives);
  fmtRange("IIR", preset.minIir, preset.maxIir, "%");
  fmtRange("Pack", preset.minPackSize, preset.maxPackSize, "%");
  fmtRange("MRar", preset.minMonsterRarity, preset.maxMonsterRarity, "%");
  fmtRange("MEff", preset.minMonsterEffectiveness, preset.maxMonsterEffectiveness, "%");
  fmtRange("Drop", preset.minWaystoneChance, preset.maxWaystoneChance, "%");

  if (preset.corrupted !== "any") parts.push(preset.corrupted === "only" ? "Corrupted" : "No Corrupt");
  if (preset.unidentified !== "any") parts.push(preset.unidentified === "only" ? "Unid" : "Identified");
  if (preset.delirious !== "any") parts.push(preset.delirious === "only" ? "Delirious" : "No Delirious");
  if (preset.overrunByAbyss !== "any") parts.push(preset.overrunByAbyss === "only" ? "Overrun" : "No Overrun");
  if (preset.rarity !== "any") parts.push(preset.rarity[0].toUpperCase() + preset.rarity.slice(1));
  if (preset.wantMode === "all") parts.push("Want: ALL");
  return parts;
}

export function WaystoneRegexPanel() {
  const gameLanguage = useAppStore((s) => s.settings.gameLanguage);
  const developerMode = useAppStore((s) => s.settings.developerMode);

  const catalog = useSlice6Store((s) => s.catalog);
  const selection = useSlice6Store((s) => s.selection);
  const boundDrafts = useSlice6Store((s) => s.boundDrafts);
  const draftErrors = useSlice6Store((s) => s.draftErrors);
  const compiled = useSlice6Store((s) => s.compiled);
  const compileRevision = useSlice6Store((s) => s.compileRevision);
  const compiling = useSlice6Store((s) => s.compiling);
  const compileError = useSlice6Store((s) => s.compileError);
  const presets = useSlice6Store((s) => s.presets);
  const activePresetId = useSlice6Store((s) => s.activePresetId);
  const loading = useSlice6Store((s) => s.waystoneLoading);

  const hydrateWaystone = useSlice6Store((s) => s.hydrateWaystone);
  const toggleAvoidMod = useSlice6Store((s) => s.toggleAvoidMod);
  const toggleWantMod = useSlice6Store((s) => s.toggleWantMod);
  const batchAvoidMods = useSlice6Store((s) => s.batchAvoidMods);
  const setBoundDraft = useSlice6Store((s) => s.setBoundDraft);
  const clearPropertyPair = useSlice6Store((s) => s.clearPropertyPair);
  const clearAllProperties = useSlice6Store((s) => s.clearAllProperties);
  const updateSelection = useSlice6Store((s) => s.updateSelection);
  const clearSelection = useSlice6Store((s) => s.clearSelection);
  const applyStarterPreset = useSlice6Store((s) => s.applyStarterPreset);
  const loadSavedPreset = useSlice6Store((s) => s.loadSavedPreset);
  const saveCurrentAsPreset = useSlice6Store((s) => s.saveCurrentAsPreset);
  const renamePreset = useSlice6Store((s) => s.renamePreset);
  const removePreset = useSlice6Store((s) => s.removePreset);

  const [searchQuery, setSearchQuery] = useState("");
  const [categoryFilter, setCategoryFilter] = useState<string>("All");
  const [showLegacyMods, setShowLegacyMods] = useState(false);
  const [copiedMain, setCopiedMain] = useState(false);
  const [copyError, setCopyError] = useState<string | null>(null);
  const [copiedPresetId, setCopiedPresetId] = useState<number | null>(null);
  const [presetNameDraft, setPresetNameDraft] = useState("");
  const [presetMessage, setPresetMessage] = useState<string | null>(null);
  const [editingPresetId, setEditingPresetId] = useState<number | null>(null);
  const [editingPresetName, setEditingPresetName] = useState("");

  // Collapsible Live Waystone Tester (collapsed by default)
  const [testerOpen, setTesterOpen] = useState(false);
  const [testerTooltip, setTesterTooltip] = useState("");
  const [testerResult, setTesterResult] = useState<WaystoneTestResult | null>(null);
  const [testerRunning, setTesterRunning] = useState(false);
  const testerReqRef = useRef(0);
  const builtinExamples = useMemo(() => getBuiltinWaystoneExamples(), []);

  useEffect(() => {
    void hydrateWaystone(gameLanguage);
  }, [hydrateWaystone, gameLanguage]);

  const categories = useMemo(() => {
    if (!catalog) return ["All"];
    const set = new Set<string>();
    for (const m of catalog.mods) {
      if (!showLegacyMods && m.availability === "legacy") continue;
      set.add(m.category);
    }
    return ["All", ...Array.from(set).sort((a, b) => a.localeCompare(b))];
  }, [catalog, showLegacyMods]);

  const filteredMods = useMemo(() => {
    if (!catalog) return [];
    const q = searchQuery.trim().toLowerCase();
    return catalog.mods.filter((m) => {
      const isSelected =
        selection.avoidModIds.includes(m.id) || selection.wantModIds.includes(m.id);
      if (!showLegacyMods && m.availability === "legacy" && !isSelected) return false;
      if (categoryFilter !== "All" && m.category !== categoryFilter) return false;
      if (!q) return true;
      return (
        m.label.toLowerCase().includes(q) ||
        m.description.toLowerCase().includes(q) ||
        m.category.toLowerCase().includes(q) ||
        (developerMode && m.regexToken.toLowerCase().includes(q))
      );
    });
  }, [catalog, searchQuery, categoryFilter, showLegacyMods, selection.avoidModIds, selection.wantModIds, developerMode]);

  const avoidBySeverity = useMemo(() => {
    const map: Record<string, WaystoneModDefinition[]> = {
      Deadly: [],
      Caution: [],
      Annoying: [],
    };
    for (const m of filteredMods) {
      if (m.kind === "avoid") {
        (map[m.severity] ?? map.Annoying).push(m);
      }
    }
    return map;
  }, [filteredMods]);

  const wantMods = useMemo(
    () => filteredMods.filter((m) => m.kind === "want"),
    [filteredMods],
  );

  const activePreset = useMemo(
    () => presets.find((p) => p.id === activePresetId) ?? null,
    [presets, activePresetId],
  );

  const compileErrorsByField = useMemo(() => {
    const map: Record<string, string> = {};
    for (const err of compiled?.errors ?? []) {
      if (!map[err.field]) map[err.field] = err.message;
    }
    return map;
  }, [compiled]);

  const hasDraftErrors = Object.keys(draftErrors).length > 0;
  const hasCompileErrors = Boolean(compileError) || (compiled?.errors.length ?? 0) > 0;
  const hasAnyError = hasDraftErrors || hasCompileErrors;

  const charCount = !hasAnyError && compiled ? compiled.charCount : 0;
  const maxChars = compiled?.maxChars ?? 250;
  const exceedsLimit = !hasAnyError && Boolean(compiled?.exceedsLimit);
  const exceedsUtf16Limit = !hasAnyError && Boolean(compiled?.exceedsUtf16Limit);
  const overLimit = exceedsLimit || exceedsUtf16Limit;
  const canCopyMain = Boolean(
    !compiling && !hasAnyError && !overLimit && compiled?.regex && compiled.regex.length > 0,
  );
  const canSavePreset = Boolean(!compiling && !hasAnyError && !overLimit && compiled);

  const hasAnyPropertyInput = WAYSTONE_PROPERTY_FIELDS.some(
    (f) => boundDrafts[f.minKey].trim() !== "" || boundDrafts[f.maxKey].trim() !== "",
  );
  const hasAnythingToClear = Boolean(
    hasAnyPropertyInput ||
      selection.avoidModIds.length > 0 ||
      selection.wantModIds.length > 0 ||
      selection.customExclude.trim() !== "" ||
      selection.customInclude.trim() !== "" ||
      selection.corrupted !== "any" ||
      selection.unidentified !== "any" ||
      selection.delirious !== "any" ||
      selection.overrunByAbyss !== "any" ||
      selection.rarity !== "any" ||
      selection.wantMode !== "any",
  );

  const pct = Math.min(100, Math.round((charCount / Math.max(1, maxChars)) * 100));
  const meterColor = overLimit
    ? "bg-[#E05A5A]"
    : charCount >= 200
      ? "bg-[#D99B38]"
      : "bg-[#74DF84]";
  const meterTextColor = overLimit
    ? "text-[#F08C8C]"
    : charCount >= 200
      ? "text-[#E6B862]"
      : "text-[#74DF84]";

  // Debounced live tester ONLY while expanded, discarding stale results across revision/query/text changes
  useEffect(() => {
    if (!testerOpen) return;
    if (!testerTooltip.trim()) {
      setTesterResult(null);
      setTesterRunning(false);
      return;
    }
    if (compiling || hasAnyError || overLimit || !compiled) {
      setTesterResult(null);
      setTesterRunning(false);
      return;
    }

    const reqId = ++testerReqRef.current;
    const expectedRevision = compileRevision;
    const expectedQuery = compiled.regex;
    const expectedTooltip = testerTooltip;
    setTesterRunning(true);

    const timer = window.setTimeout(() => {
      void testWaystoneRegex(selection, expectedTooltip, {
        catalog: catalog ?? undefined,
        gameLanguage,
      }).then((res) => {
        if (testerReqRef.current !== reqId) return;
        const latest = useSlice6Store.getState();
        if (latest.compileRevision !== expectedRevision) return;
        if ((latest.compiled?.regex ?? "") !== expectedQuery) return;
        setTesterResult(res);
        setTesterRunning(false);
      });
    }, 150);

    return () => {
      window.clearTimeout(timer);
    };
  }, [
    testerOpen,
    testerTooltip,
    compiling,
    hasAnyError,
    overLimit,
    compiled,
    compileRevision,
    selection,
    catalog,
    gameLanguage,
  ]);

  const flashPresetMessage = (msg: string) => {
    setPresetMessage(msg);
    setTimeout(() => setPresetMessage(null), 2800);
  };

  const handleCopyRegex = async () => {
    if (!canCopyMain || !compiled?.regex) return;
    setCopyError(null);
    try {
      await copyTextToClipboard(compiled.regex);
      setCopiedMain(true);
      setTimeout(() => setCopiedMain(false), 1800);
    } catch (err) {
      setCopyError(sanitizeUserError(err, "Could not copy to clipboard."));
    }
  };

  const handleCopyPresetRegex = async (preset: WaystoneRegexPresetRecord) => {
    if (preset.needsReview || !preset.generatedRegex || preset.charCount > 250) return;
    try {
      await copyTextToClipboard(preset.generatedRegex);
      setCopiedPresetId(preset.id);
      setTimeout(() => setCopiedPresetId(null), 1600);
    } catch (err) {
      flashPresetMessage(sanitizeUserError(err, "Could not copy preset search."));
    }
  };

  const handleSavePreset = async (overwriteId: number | null = null) => {
    if (!canSavePreset) {
      flashPresetMessage("Fix invalid or over-limit filters before saving.");
      return;
    }
    if (overwriteId !== null && activePreset?.needsReview) {
      flashPresetMessage("Review presets cannot be overwritten. Use Save New instead.");
      return;
    }
    const targetName =
      overwriteId !== null && activePreset
        ? presetNameDraft.trim() || activePreset.name
        : presetNameDraft.trim();
    if (!targetName) {
      flashPresetMessage("Enter a preset name first.");
      return;
    }
    try {
      await saveCurrentAsPreset(targetName, overwriteId);
      setPresetNameDraft("");
      flashPresetMessage(
        overwriteId !== null ? `Updated "${targetName}".` : `Saved "${targetName}".`,
      );
    } catch (err) {
      flashPresetMessage(sanitizeUserError(err, "Failed to save preset."));
    }
  };

  const handleCommitRename = async (id: number) => {
    const trimmed = editingPresetName.trim();
    if (!trimmed) return;
    try {
      await renamePreset(id, trimmed);
      setEditingPresetId(null);
      setEditingPresetName("");
      flashPresetMessage(`Renamed preset to "${trimmed}".`);
    } catch (err) {
      flashPresetMessage(sanitizeUserError(err, "Failed to rename preset."));
    }
  };

  const handleBatchSeverity = (severity: string, selectAll: boolean) => {
    const groupMods = avoidBySeverity[severity] ?? [];
    const groupIds = groupMods.map((m) => m.id);
    if (groupIds.length === 0) return;
    void batchAvoidMods(groupIds, selectAll);
  };

  if (loading && !catalog) {
    return (
      <div className="poe-inset flex flex-1 items-center justify-center border border-[#2A251F] bg-[#161412] p-10 text-[12.5px] text-[#857C6E]">
        Loading PoE 2 Waystone modifier catalog…
      </div>
    );
  }

  const sectionCounts = compiled?.sectionCounts ?? {
    avoid: 0,
    want: 0,
    props: 0,
    status: 0,
    custom: 0,
  };

  return (
    <div className="flex flex-col gap-4">
      {/* Top Compiled Search Output & 250-char Meter */}
      <PoePanel variant="recessed" className="poe-card">
        <div className="poe-strip flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-wrap items-center gap-2.5">
            <ShieldAlert className="h-4 w-4 text-[#DFC38E]" />
            <h2 className="font-display text-[16px] font-semibold text-[#EDE5D5]">
              PoE 2 Stash Search Filter
            </h2>
            <PoePlate
              tone={hasAnyError || overLimit ? "crimson" : charCount >= 200 ? "gold" : "iron"}
              className="tabular-nums"
            >
              {charCount} / {maxChars} chars
            </PoePlate>
            {!hasAnyError && compiled && compiled.savedChars > 0 && (
              <PoePlate tone="gem" className="tabular-nums">
                Compacted −{compiled.savedChars} chars
              </PoePlate>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <PoeButton
              type="button"
              onClick={() => void clearSelection()}
              disabled={!hasAnythingToClear}
            >
              <RotateCcw className="h-3.5 w-3.5" />
              <span>Clear All</span>
            </PoeButton>

            <PoeButton
              type="button"
              variant="bronze"
              onClick={() => void handleCopyRegex()}
              disabled={!canCopyMain}
            >
              {copiedMain ? (
                <>
                  <Check className="h-3.5 w-3.5 text-[#74DF84]" />
                  <span className="text-[#74DF84]">Copied for PoE 2 Stash</span>
                </>
              ) : (
                <>
                  <Copy className="h-3.5 w-3.5 text-[#DFC38E]" />
                  <span>Copy Search</span>
                </>
              )}
            </PoeButton>
          </div>
        </div>

        {/* Monospace Output Box */}
        <div
          data-testid="waystone-compiled-output"
          className={`poe-inset mt-3 border px-3 py-2.5 font-mono text-[12px] leading-relaxed break-all ${
            hasAnyError || overLimit
              ? "border-[#7A3131] bg-[#1E1212] text-[#F5B4B4]"
              : "border-[#2A251F] bg-[#0F0D0B] text-[#EDE5D5] select-all"
          }`}
        >
          {compiling ? (
            <span className="font-sans text-[12px] text-[#857C6E] select-none">
              Updating stash search…
            </span>
          ) : hasAnyError ? (
            <span className="font-sans text-[12px] text-[#F5B4B4] select-none">
              {compileError ||
                Object.values(draftErrors)[0] ||
                compiled?.errors[0]?.message ||
                "Fix invalid filter values below before copying."}
            </span>
          ) : compiled?.regex ? (
            compiled.regex
          ) : (
            <span className="font-sans text-[12px] text-[#857C6E] select-none">
              Pick Waystone modifiers, property Min/Max ranges, or status filters below to build a
              compact PoE 2 stash search.
            </span>
          )}
        </div>

        {/* Live 250-char Progress Bar & Per-Section Breakdown */}
        <div className="mt-2.5 flex flex-col gap-1.5">
          <div className="h-[5px] w-full overflow-hidden bg-[#1F1C18]">
            <div
              className={`h-full transition-all duration-150 ${meterColor}`}
              style={{ width: `${pct}%` }}
            />
          </div>

          <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
            <div className="flex flex-wrap items-center gap-3 text-[#857C6E] tabular-nums">
              <span>
                Avoid: <strong className="text-[#E88D8D]">{sectionCounts.avoid}</strong>
              </span>
              <span>
                Want: <strong className="text-[#74DF84]">{sectionCounts.want}</strong>
              </span>
              <span>
                Props: <strong className="text-[#DFC38E]">{sectionCounts.props}</strong>
              </span>
              <span>
                Status: <strong className="text-[#C9B38C]">{sectionCounts.status}</strong>
              </span>
              <span>
                Custom: <strong className="text-[#C5BCB0]">{sectionCounts.custom}</strong>
              </span>
              {activePreset && (
                <span className="text-[#A48B62]">
                  Preset: <strong className="text-[#EDE5D5]">{activePreset.name}</strong>
                </span>
              )}
            </div>
            <span className={`font-medium tabular-nums ${meterTextColor}`}>
              {overLimit
                ? `Over limit by +${exceedsLimit ? compiled?.overageChars ?? 0 : (compiled?.utf16Len ?? 0) - maxChars} chars`
                : `${maxChars - charCount} chars remaining`}
            </span>
          </div>
        </div>

        {copyError && (
          <div className="poe-inset mt-2 flex items-center gap-2 border border-[#7A3131] bg-[#281414] px-3 py-1.5 text-[11.5px] text-[#F5B4B4]">
            <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-[#E05A5A]" />
            <span>{copyError}</span>
          </div>
        )}

        {!hasAnyError && compiled?.warning && (
          <div className="poe-inset mt-2.5 flex items-center gap-2 border border-[#7A3131] bg-[#281414] px-3 py-2 text-[11.5px] text-[#F5B4B4]">
            <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-[#E05A5A]" />
            <span>{compiled.warning}</span>
          </div>
        )}

        {(compileErrorsByField.mods || compileErrorsByField.overrunByAbyss) && (
          <div className="poe-inset mt-2.5 flex items-center gap-2 border border-[#7A3131] bg-[#281414] px-3 py-2 text-[11.5px] text-[#F5B4B4]">
            <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-[#E05A5A]" />
            <span>{compileErrorsByField.mods ?? compileErrorsByField.overrunByAbyss}</span>
          </div>
        )}

        {/* Quick Starter Presets Strip */}
        {catalog && catalog.starterPresets.length > 0 && (
          <div className="mt-3 flex flex-wrap items-center gap-2 border-t border-[#2A251F] pt-3">
            <span className="inline-flex items-center gap-1 text-[11px] font-medium tracking-wide text-[#857C6E] uppercase">
              <Sparkles className="h-3 w-3 text-[#A48B62]" />
              Starter Presets:
            </span>
            {catalog.starterPresets.map((starter) => (
              <PoeButton
                type="button"
                size="xs"
                key={starter.id}
                title={starter.description}
                onClick={() => void applyStarterPreset(starter.id)}
              >
                {starter.name}
              </PoeButton>
            ))}
          </div>
        )}
      </PoePanel>

      {/* Main 2-Column Workspace: Builder Left + Saved Presets Right */}
      <div className="grid grid-cols-1 gap-4 xl:grid-cols-[minmax(0,1fr)_316px]">
        {/* Left: 7-Property Min/Max Grid, Statuses, Live Tester & Grouped Modifiers */}
        <div className="flex min-w-0 flex-col gap-4">
          {/* 7 PoE 2 Waystone Properties [Min] – [Max] + Status Toggles + Custom Tokens */}
          <PoePanel variant="recessed" className="poe-card">
            <div className="poe-strip mb-3 flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <h3 className="text-[13px] font-semibold text-[#EDE5D5]">
                  Waystone Properties (Min – Max)
                </h3>
                <span className="text-[11px] text-[#857C6E]">
                  Explicit 0 supported (e.g. 0 Revives or ≤0% Rarity)
                </span>
              </div>
              <PoeButton
                type="button"
                size="xs"
                variant="ghost"
                disabled={!hasAnyPropertyInput}
                onClick={() => void clearAllProperties()}
              >
                Clear Properties
              </PoeButton>
            </div>

            <div className="poe-waystone-props-grid">
              {WAYSTONE_PROPERTY_FIELDS.map((prop) => {
                const minDraft = boundDrafts[prop.minKey];
                const maxDraft = boundDrafts[prop.maxKey];
                const minVal = selection[prop.minKey];
                const maxVal = selection[prop.maxKey];
                const hasPairInput = minDraft.trim() !== "" || maxDraft.trim() !== "";
                const zeroAll =
                  prop.supportsZeroAll &&
                  !draftErrors[prop.minKey] &&
                  !draftErrors[prop.maxKey] &&
                  minVal === 0 &&
                  maxVal === null;
                const pairErr =
                  draftErrors[prop.minKey] ||
                  draftErrors[prop.maxKey] ||
                  compileErrorsByField[`${prop.key}Min`] ||
                  compileErrorsByField[`${prop.key}Max`] ||
                  compileErrorsByField[prop.key] ||
                  null;

                return (
                  <div
                    key={prop.key}
                    className={`poe-inset flex flex-col gap-1.5 border p-2 ${
                      pairErr ? "border-[#7A3131]" : "border-[#2A251F]"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-1.5">
                      <span className="truncate text-[11px] font-medium text-[#EDE5D5]">
                        {prop.label}{" "}
                        <span className="font-normal text-[#857C6E]">({prop.domainHint})</span>
                      </span>
                      <div className="flex shrink-0 items-center gap-1">
                        {zeroAll && (
                          <span className="text-[10px] text-[#A48B62]">0+ (all)</span>
                        )}
                        {hasPairInput && (
                          <PoeButton
                            type="button"
                            size="xs"
                            variant="ghost"
                            aria-label={`Clear ${prop.label}`}
                            onClick={() => void clearPropertyPair(prop.minKey, prop.maxKey)}
                            className="h-[20px] px-1 text-[10px]"
                          >
                            Clear
                          </PoeButton>
                        )}
                      </div>
                    </div>

                    <div className="flex items-center gap-1.5">
                      <PoeInputWell
                        type="text"
                        inputMode="numeric"
                        aria-label={`${prop.label} Min`}
                        placeholder={`Min (${prop.minPlaceholder})`}
                        value={minDraft}
                        onChange={(e) => void setBoundDraft(prop.minKey, e.target.value)}
                        className="poe-field h-[28px] min-w-0 flex-1 tabular-nums"
                      />
                      <span className="text-[11px] text-[#857C6E]">–</span>
                      <PoeInputWell
                        type="text"
                        inputMode="numeric"
                        aria-label={`${prop.label} Max`}
                        placeholder={`Max (${prop.maxPlaceholder})`}
                        value={maxDraft}
                        onChange={(e) => void setBoundDraft(prop.maxKey, e.target.value)}
                        className="poe-field h-[28px] min-w-0 flex-1 tabular-nums"
                      />
                    </div>

                    {pairErr && (
                      <div role="alert" className="text-[10.5px] leading-snug text-[#F08C8C]">
                        {pairErr}
                      </div>
                    )}
                  </div>
                );
              })}
            </div>

            {/* Status Toggles, Rarity & Wanted Match Mode */}
            <div className="mt-3 grid grid-cols-1 gap-2.5 border-t border-[#2A251F] pt-3 md:grid-cols-2 lg:grid-cols-3">
              {(
                [
                  ["corrupted", "Corrupted"],
                  ["unidentified", "Unidentified"],
                  ["delirious", "Delirious"],
                  ["overrunByAbyss", "Overrun by Abyss"],
                ] as const
              ).map(([field, label]) => (
                <div key={field} className="flex flex-col gap-1">
                  <span className="text-[11px] font-medium text-[#C5BCB0]">{label}</span>
                  <div
                    role="group"
                    aria-label={label}
                    className="poe-seg-group flex items-center gap-1"
                  >
                    {TRI_STATE_OPTIONS.map((opt) => {
                      const active = selection[field] === opt.value;
                      return (
                        <PoeButton
                          type="button"
                          key={opt.value}
                          size="xs"
                          variant={
                            active
                              ? opt.value === "exclude"
                                ? "crimson"
                                : opt.value === "only"
                                  ? "bronze"
                                  : "gold"
                              : "iron"
                          }
                          aria-pressed={active}
                          onClick={() => void updateSelection({ [field]: opt.value })}
                          className="flex-1 justify-center"
                        >
                          {opt.label}
                        </PoeButton>
                      );
                    })}
                  </div>
                </div>
              ))}

              <div className="flex flex-col gap-1">
                <span className="text-[11px] font-medium text-[#C5BCB0]">Rarity</span>
                <div
                  role="group"
                  aria-label="Waystone Rarity"
                  className="poe-seg-group flex items-center gap-1"
                >
                  {RARITY_OPTIONS.map((opt) => {
                    const active = selection.rarity === opt.value;
                    return (
                      <PoeButton
                        type="button"
                        key={opt.value}
                        size="xs"
                        variant={active ? "gold" : "iron"}
                        aria-pressed={active}
                        onClick={() => void updateSelection({ rarity: opt.value })}
                        className="flex-1 justify-center"
                      >
                        {opt.label}
                      </PoeButton>
                    );
                  })}
                </div>
              </div>

              <div className="flex flex-col gap-1">
                <span className="text-[11px] font-medium text-[#C5BCB0]">Wanted Mods Match</span>
                <div
                  role="group"
                  aria-label="Wanted Mods Match Mode"
                  className="poe-seg-group flex items-center gap-1"
                >
                  <PoeButton
                    type="button"
                    size="xs"
                    variant={selection.wantMode === "any" ? "bronze" : "iron"}
                    aria-pressed={selection.wantMode === "any"}
                    onClick={() => void updateSelection({ wantMode: "any" })}
                    className="flex-1 justify-center"
                  >
                    Match ANY Wanted
                  </PoeButton>
                  <PoeButton
                    type="button"
                    size="xs"
                    variant={selection.wantMode === "all" ? "bronze" : "iron"}
                    aria-pressed={selection.wantMode === "all"}
                    onClick={() => void updateSelection({ wantMode: "all" })}
                    className="flex-1 justify-center"
                  >
                    Match ALL Wanted
                  </PoeButton>
                </div>
              </div>
            </div>

            {/* Custom Exclude & Custom Include */}
            <div className="mt-3 grid grid-cols-1 gap-3 border-t border-[#2A251F] pt-3 sm:grid-cols-2">
              <div>
                <label className="mb-1 block text-[11px] font-medium text-[#C5BCB0]">
                  Custom Exclude Terms <span className="text-[#857C6E]">(separate with | or ,)</span>
                </label>
                <PoeInputWell
                  type="text"
                  aria-label="Custom Exclude Terms"
                  placeholder="e.g. temporal|burning"
                  value={selection.customExclude}
                  onChange={(e) => void updateSelection({ customExclude: e.target.value })}
                  className="poe-field h-[30px] w-full font-mono"
                />
                {compileErrorsByField.customExclude && (
                  <div role="alert" className="mt-1 text-[10.5px] text-[#F08C8C]">
                    {compileErrorsByField.customExclude}
                  </div>
                )}
              </div>

              <div>
                <label className="mb-1 block text-[11px] font-medium text-[#C5BCB0]">
                  Custom Include Terms <span className="text-[#857C6E]">(separate with | or ,)</span>
                </label>
                <PoeInputWell
                  type="text"
                  aria-label="Custom Include Terms"
                  placeholder="e.g. breach|delirium"
                  value={selection.customInclude}
                  onChange={(e) => void updateSelection({ customInclude: e.target.value })}
                  className="poe-field h-[30px] w-full font-mono"
                />
                {compileErrorsByField.customInclude && (
                  <div role="alert" className="mt-1 text-[10.5px] text-[#F08C8C]">
                    {compileErrorsByField.customInclude}
                  </div>
                )}
              </div>
            </div>
          </PoePanel>

          {/* Collapsible Live Waystone Tester (collapsed by default) */}
          <PoePanel variant="recessed" className="poe-card">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <button
                type="button"
                aria-expanded={testerOpen}
                onClick={() => setTesterOpen((v) => !v)}
                className="poe-row-action flex items-center gap-2 text-left text-[13px] font-semibold text-[#EDE5D5]"
              >
                {testerOpen ? (
                  <ChevronDown className="h-4 w-4 text-[#DFC38E]" />
                ) : (
                  <ChevronRight className="h-4 w-4 text-[#A48B62]" />
                )}
                <FlaskConical className="h-3.5 w-3.5 text-[#DFC38E]" />
                <span>Live Waystone Tester</span>
                <span className="text-[11px] font-normal text-[#857C6E]">
                  Paste a Ctrl+C Waystone or load a PoE 2 1.0 example
                </span>
              </button>

              {testerOpen && testerTooltip.trim() && (
                <PoeButton
                  type="button"
                  size="xs"
                  variant="ghost"
                  onClick={() => {
                    setTesterTooltip("");
                    setTesterResult(null);
                  }}
                >
                  Clear Sample
                </PoeButton>
              )}
            </div>

            {testerOpen && (
              <div className="mt-3 flex flex-col gap-2.5 border-t border-[#2A251F] pt-3">
                <div className="flex flex-wrap items-center gap-1.5">
                  <span className="text-[11px] text-[#857C6E]">Examples:</span>
                  {builtinExamples.map((ex) => (
                    <PoeButton
                      type="button"
                      size="xs"
                      key={ex.id}
                      title={ex.summary}
                      onClick={() => setTesterTooltip(ex.tooltip)}
                    >
                      {ex.name}
                    </PoeButton>
                  ))}
                </div>

                <textarea
                  aria-label="Paste Waystone item text to test"
                  rows={6}
                  value={testerTooltip}
                  onChange={(e) => setTesterTooltip(e.target.value)}
                  placeholder="Paste a Path of Exile 2 Waystone copied with Ctrl+C..."
                  className="poe-inset poe-scroll w-full resize-y border border-[#2A251F] bg-[#0F0D0B] p-2.5 font-mono text-[11.5px] leading-relaxed text-[#EDE5D5] placeholder:text-[#6E655A] focus:border-[#6E5D42] focus:outline-none"
                />

                {testerTooltip.trim() !== "" && (
                  <div className="poe-inset border border-[#2A251F] bg-[#12100E] p-2.5">
                    {compiling || testerRunning ? (
                      <div className="text-[11.5px] text-[#857C6E]">Testing Waystone…</div>
                    ) : hasAnyError || overLimit ? (
                      <div className="flex items-center gap-2 text-[11.5px] text-[#F08C8C]">
                        <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                        <span>
                          Resolve filter errors or character overage above before testing.
                        </span>
                      </div>
                    ) : testerResult ? (
                      <div className="flex flex-col gap-2">
                        <div className="flex flex-wrap items-center gap-2">
                          {testerResult.status === "match" ? (
                            <PoePlate tone="gem" className="inline-flex items-center gap-1">
                              <CheckCircle2 className="h-3 w-3" />
                              <span>MATCH</span>
                            </PoePlate>
                          ) : testerResult.status === "excluded" ? (
                            <PoePlate tone="crimson" className="inline-flex items-center gap-1">
                              <XCircle className="h-3 w-3" />
                              <span>EXCLUDED</span>
                            </PoePlate>
                          ) : (
                            <PoePlate tone="unique" className="inline-flex items-center gap-1">
                              <AlertTriangle className="h-3 w-3" />
                              <span>INVALID</span>
                            </PoePlate>
                          )}
                          <span className="text-[12px] text-[#EDE5D5]">{testerResult.summary}</span>
                        </div>

                        {testerResult.clauses.length > 0 && (
                          <div className="flex max-h-[180px] flex-col gap-1 overflow-y-auto border-t border-[#2A251F] pt-2">
                            {testerResult.clauses.map((c, idx) => (
                              <div
                                key={`${c.key}-${idx}`}
                                className={`flex items-start justify-between gap-2 px-2 py-1 text-[11px] ${
                                  c.passed
                                    ? "bg-[#152017] text-[#BFE5C5]"
                                    : "bg-[#261414] text-[#F5B4B4]"
                                }`}
                              >
                                <div className="min-w-0 flex-1">
                                  <span className="font-semibold">
                                    {c.passed ? "PASS" : "FAIL"} · {c.label}
                                  </span>
                                  <div className="text-[10.5px] opacity-90">{c.reason}</div>
                                </div>
                                {c.lineNumber !== null && (
                                  <span className="shrink-0 font-mono text-[10px] opacity-75 tabular-nums">
                                    Line {c.lineNumber}
                                  </span>
                                )}
                              </div>
                            ))}
                          </div>
                        )}
                      </div>
                    ) : null}
                  </div>
                )}
              </div>
            )}
          </PoePanel>

          {/* Search & Category Filter */}
          <div className="flex flex-wrap items-center gap-2.5">
            <div className="relative min-w-[220px] flex-1">
              <Search className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-[#857C6E]" />
              <PoeInputWell
                type="text"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder="Search Waystone mods (penetration, curse, abyss, recovery)..."
                className="poe-field h-[32px] w-full pr-8 pl-8"
              />
              {searchQuery && (
                <PoeButton
                  type="button"
                  size="xs"
                  variant="ghost"
                  onClick={() => setSearchQuery("")}
                  aria-label="Clear modifier search"
                  className="poe-icon-action absolute right-2"
                >
                  <X className="h-3.5 w-3.5" />
                </PoeButton>
              )}
            </div>

            <div className="flex flex-wrap items-center gap-1">
              {categories.map((cat) => {
                const active = categoryFilter === cat;
                return (
                  <PoeButton
                    type="button"
                    size="xs"
                    variant={active ? "gold" : "iron"}
                    key={cat}
                    onClick={() => setCategoryFilter(cat)}
                  >
                    {cat}
                  </PoeButton>
                );
              })}
              <PoeButton
                type="button"
                size="xs"
                variant={showLegacyMods ? "bronze" : "ghost"}
                aria-pressed={showLegacyMods}
                onClick={() => setShowLegacyMods((v) => !v)}
                title="Show older/tablet Waystone modifiers for legacy saved presets"
              >
                {showLegacyMods ? "Hide Legacy" : "Legacy"}
              </PoeButton>
            </div>
          </div>

          {/* Avoid Modifiers Grouped by Severity */}
          {SEVERITY_ORDER.map((severity) => {
            const mods = avoidBySeverity[severity] ?? [];
            if (mods.length === 0) return null;
            const meta = SEVERITY_META[severity];
            const selectedInGroup = mods.filter((m) =>
              selection.avoidModIds.includes(m.id),
            ).length;

            return (
              <PoePanel variant="recessed" key={severity} className="poe-card">
                <div className="poe-strip mb-2.5 flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <div className="flex items-center gap-2">
                      <span className={`h-2 w-2 ${meta.dot}`} />
                      <h3 className="text-[13px] font-semibold text-[#EDE5D5]">{meta.title}</h3>
                      <PoePlate tone={meta.tone} className="tabular-nums">
                        {selectedInGroup} / {mods.length}
                      </PoePlate>
                    </div>
                    <p className="mt-0.5 text-[11px] text-[#857C6E]">{meta.subtitle}</p>
                  </div>

                  <div className="flex items-center gap-2 text-[11px]">
                    <PoeButton
                      type="button"
                      size="xs"
                      variant="ghost"
                      onClick={() => handleBatchSeverity(severity, true)}
                    >
                      Select all
                    </PoeButton>
                    <span className="text-[#4A4033]">·</span>
                    <PoeButton
                      type="button"
                      size="xs"
                      variant="ghost"
                      onClick={() => handleBatchSeverity(severity, false)}
                    >
                      Clear
                    </PoeButton>
                  </div>
                </div>

                <div className="flex flex-wrap gap-1.5">
                  {mods.map((mod) => {
                    const selected = selection.avoidModIds.includes(mod.id);
                    return (
                      <PoeButton
                        type="button"
                        key={mod.id}
                        size="xs"
                        variant={selected ? "bronze" : "iron"}
                        aria-pressed={selected}
                        onClick={() => void toggleAvoidMod(mod.id)}
                        title={
                          developerMode
                            ? `${mod.description} — Token: "${mod.regexToken}"`
                            : mod.description
                        }
                        className="poe-waystone-mod"
                      >
                        <span className="font-medium">{mod.label}</span>
                        {developerMode && (
                          <span className="font-mono text-[10px] opacity-65">
                            {mod.regexToken}
                          </span>
                        )}
                      </PoeButton>
                    );
                  })}
                </div>
              </PoePanel>
            );
          })}

          {/* Positive / Want Modifiers */}
          {wantMods.length > 0 && (
            <PoePanel variant="recessed" className="poe-card">
              <div className="poe-strip mb-2.5 flex flex-wrap items-center justify-between gap-2">
                <div>
                  <div className="flex items-center gap-2">
                    <span className={`h-2 w-2 ${SEVERITY_META.Bonus.dot}`} />
                    <h3 className="text-[13px] font-semibold text-[#EDE5D5]">
                      {SEVERITY_META.Bonus.title}
                    </h3>
                    <PoePlate tone={SEVERITY_META.Bonus.tone} className="tabular-nums">
                      {wantMods.filter((m) => selection.wantModIds.includes(m.id)).length} /{" "}
                      {wantMods.length}
                    </PoePlate>
                    <PoePlate tone="iron">
                      {selection.wantMode === "all" ? "Match ALL" : "Match ANY"}
                    </PoePlate>
                  </div>
                  <p className="mt-0.5 text-[11px] text-[#857C6E]">
                    {SEVERITY_META.Bonus.subtitle}
                  </p>
                </div>
              </div>

              <div className="flex flex-wrap gap-1.5">
                {wantMods.map((mod) => {
                  const selected = selection.wantModIds.includes(mod.id);
                  return (
                    <PoeButton
                      type="button"
                      key={mod.id}
                      size="xs"
                      variant={selected ? "gold" : "iron"}
                      aria-pressed={selected}
                      onClick={() => void toggleWantMod(mod.id)}
                      title={
                        developerMode
                          ? `${mod.description} — Token: "${mod.regexToken}"`
                          : mod.description
                      }
                      className="poe-waystone-mod"
                    >
                      <span className="font-medium">{mod.label}</span>
                      {developerMode && (
                        <span className="font-mono text-[10px] opacity-65">
                          {mod.regexToken}
                        </span>
                      )}
                    </PoeButton>
                  );
                })}
              </div>
            </PoePanel>
          )}
        </div>

        {/* Right Sidebar: Saved Presets */}
        <PoePanel variant="recessed" className="poe-card flex flex-col gap-3 xl:self-start">
          <div className="flex items-center justify-between border-b border-[#2A251F] pb-2">
            <div className="flex items-center gap-2">
              <Bookmark className="h-4 w-4 text-[#A48B62]" />
              <h3 className="text-[13.5px] font-semibold text-[#EDE5D5]">Saved Presets</h3>
            </div>
            <span className="text-[11px] text-[#857C6E] tabular-nums">
              {presets.length} saved
            </span>
          </div>

          <div className="flex flex-col gap-2">
            <PoeInputWell
              type="text"
              aria-label="Preset name"
              value={presetNameDraft}
              onChange={(e) => setPresetNameDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  void handleSavePreset(null);
                }
              }}
              placeholder="Preset name (e.g. T15 Abyss Safe)..."
              className="poe-field h-[32px] w-full"
            />
            <div className="flex items-center gap-2">
              <PoeButton
                type="button"
                variant="bronze"
                disabled={!canSavePreset}
                onClick={() => void handleSavePreset(null)}
                className="flex-1"
              >
                <Save className="h-3.5 w-3.5 text-[#DFC38E]" />
                <span>Save New</span>
              </PoeButton>
              {activePreset && (
                <PoeButton
                  type="button"
                  disabled={!canSavePreset || Boolean(activePreset.needsReview)}
                  onClick={() => void handleSavePreset(activePreset.id)}
                  title={
                    activePreset.needsReview
                      ? "Review presets cannot be overwritten"
                      : `Overwrite "${activePreset.name}"`
                  }
                >
                  <span>Update</span>
                </PoeButton>
              )}
            </div>
            {presetMessage && (
              <div className="poe-inset border border-[#3B3328] bg-[#1F1C18] px-2.5 py-1.5 text-[11px] text-[#DFC38E]">
                {presetMessage}
              </div>
            )}
          </div>

          <div className="flex flex-col gap-2 border-t border-[#2A251F] pt-2.5">
            {presets.length === 0 ? (
              <div className="poe-inset border border-dashed border-[#2A251F] bg-[#12100E] px-3 py-5 text-center text-[11.5px] leading-relaxed text-[#857C6E]">
                No saved presets yet. Pick your Waystone modifiers or property bounds and save a
                reusable preset for instant stash filtering.
              </div>
            ) : (
              presets.map((preset) => {
                const isActive = preset.id === activePresetId;
                const isEditing = editingPresetId === preset.id;
                const summaryChips = summarizePresetBounds(preset);
                const presetCopyDisabled = Boolean(
                  preset.needsReview || !preset.generatedRegex || preset.charCount > 250,
                );
                return (
                  <div
                    key={preset.id}
                    className={`poe-inset flex flex-col gap-1.5 border p-2.5 transition-colors ${
                      isActive
                        ? "border-[#6E5D42] bg-[#211C16]"
                        : "border-[#2A251F] bg-[#1B1815] hover:border-[#4A4033]"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      {isEditing ? (
                        <div className="flex flex-1 items-center gap-1">
                          <PoeInputWell
                            type="text"
                            value={editingPresetName}
                            onChange={(e) => setEditingPresetName(e.target.value)}
                            onKeyDown={(e) => {
                              if (e.key === "Enter") {
                                e.preventDefault();
                                void handleCommitRename(preset.id);
                              }
                              if (e.key === "Escape") setEditingPresetId(null);
                            }}
                            autoFocus
                            className="poe-field h-[24px] min-w-0 flex-1"
                          />
                          <PoeButton
                            type="button"
                            size="xs"
                            onClick={() => void handleCommitRename(preset.id)}
                            aria-label="Confirm rename"
                            className="poe-icon-action"
                          >
                            <Check className="h-3.5 w-3.5" />
                          </PoeButton>
                          <PoeButton
                            type="button"
                            size="xs"
                            onClick={() => setEditingPresetId(null)}
                            aria-label="Cancel rename"
                            className="poe-icon-action"
                          >
                            <X className="h-3.5 w-3.5" />
                          </PoeButton>
                        </div>
                      ) : (
                        <button
                          type="button"
                          onClick={() => void loadSavedPreset(preset)}
                          className="poe-row-action min-w-0 flex-1 truncate text-left text-[12.5px] font-medium text-[#EDE5D5] hover:text-[#DFC38E]"
                        >
                          {preset.name}
                        </button>
                      )}

                      <PoePlate
                        tone={
                          preset.needsReview
                            ? "unique"
                            : preset.charCount > 250
                              ? "crimson"
                              : "currency"
                        }
                        className="shrink-0 tabular-nums"
                      >
                        {preset.needsReview ? "Review" : `${preset.charCount}/250`}
                      </PoePlate>
                    </div>

                    {preset.needsReview && preset.sidecarWarning && (
                      <div className="border border-[#6B4A23] bg-[#241A10] px-2 py-1 text-[10.5px] text-[#E6B862]">
                        {preset.sidecarWarning}
                      </div>
                    )}

                    <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[10.5px] text-[#857C6E] tabular-nums">
                      <span>{preset.avoidModIds.length} avoid</span>
                      <span>·</span>
                      <span>{preset.wantModIds.length} want</span>
                      {summaryChips.map((chip) => (
                        <span key={chip}>· {chip}</span>
                      ))}
                    </div>

                    {preset.generatedRegex && !preset.needsReview && (
                      <div className="truncate bg-[#110F0D] px-2 py-1 font-mono text-[10.5px] text-[#A49B8E]">
                        {preset.generatedRegex}
                      </div>
                    )}

                    <div className="mt-0.5 flex items-center justify-between gap-1.5">
                      <PoeButton
                        type="button"
                        size="xs"
                        onClick={() => void loadSavedPreset(preset)}
                      >
                        Load
                      </PoeButton>
                      <div className="flex items-center gap-1">
                        <PoeButton
                          type="button"
                          size="xs"
                          disabled={presetCopyDisabled}
                          onClick={() => void handleCopyPresetRegex(preset)}
                          title={
                            presetCopyDisabled
                              ? "Cannot copy preset until reviewed or under 250 chars"
                              : "Copy preset search"
                          }
                        >
                          {copiedPresetId === preset.id ? (
                            <span className="text-[#74DF84]">Copied</span>
                          ) : (
                            "Copy"
                          )}
                        </PoeButton>
                        <PoeButton
                          type="button"
                          size="xs"
                          onClick={() => {
                            setEditingPresetId(preset.id);
                            setEditingPresetName(preset.name);
                          }}
                          title="Rename preset"
                          aria-label={`Rename ${preset.name}`}
                          className="poe-icon-action"
                        >
                          <Edit3 className="h-3 w-3" />
                        </PoeButton>
                        <PoeButton
                          type="button"
                          size="xs"
                          onClick={() => void removePreset(preset.id)}
                          title="Delete preset"
                          aria-label={`Delete ${preset.name}`}
                          className="poe-icon-action text-[#E05A5A]"
                        >
                          <Trash2 className="h-3 w-3" />
                        </PoeButton>
                      </div>
                    </div>
                  </div>
                );
              })
            )}
          </div>
        </PoePanel>
      </div>
    </div>
  );
}
