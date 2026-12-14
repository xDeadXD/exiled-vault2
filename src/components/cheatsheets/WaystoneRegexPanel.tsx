import { sanitizeUserError } from "@/lib/errors";
import { useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  Bookmark,
  Check,
  Copy,
  Edit3,
  RotateCcw,
  Save,
  Search,
  ShieldAlert,
  Sparkles,
  Trash2,
  X,
} from "lucide-react";
import { copyTextToClipboard } from "@/lib/priceCheck";
import { useSlice6Store } from "@/store/useSlice6Store";
import type { WaystoneModDefinition, WaystoneRegexPresetRecord } from "@/types/app";

const SEVERITY_ORDER = ["Deadly", "Caution", "Annoying"] as const;

const SEVERITY_META: Record<
  string,
  {
    title: string;
    subtitle: string;
    dot: string;
    activeClass: string;
    idleClass: string;
    badgeClass: string;
  }
> = {
  Deadly: {
    title: "Deadly Modifiers",
    subtitle: "Build-bricking & one-shot hazards (Elemental Penetration, Minus Max Res, Less Recovery)",
    dot: "bg-[#E05A5A]",
    activeClass:
      "border-[#8B3838] bg-[#2D1616] text-[#F5B4B4] shadow-[inset_0_0_0_1px_rgba(224,90,90,0.22)]",
    idleClass:
      "border-[#2A251F] bg-[#161412] text-[#C5BCB0] hover:border-[#5C3131] hover:bg-[#1E1615] hover:text-[#EDE5D5]",
    badgeClass: "border-[#5C2B2B] bg-[#241313] text-[#E88D8D]",
  },
  Caution: {
    title: "Caution Modifiers",
    subtitle: "High damage pressure, monster speed/crit, and dangerous map curses",
    dot: "bg-[#D99B38]",
    activeClass:
      "border-[#7C5A25] bg-[#281E12] text-[#F3CF86] shadow-[inset_0_0_0_1px_rgba(217,155,56,0.22)]",
    idleClass:
      "border-[#2A251F] bg-[#161412] text-[#C5BCB0] hover:border-[#5E4725] hover:bg-[#1E1913] hover:text-[#EDE5D5]",
    badgeClass: "border-[#5A421E] bg-[#221A10] text-[#E6B862]",
  },
  Annoying: {
    title: "Annoying / Utility Modifiers",
    subtitle: "Ground effects, ailment avoidance, and slowdown modifiers",
    dot: "bg-[#A48B62]",
    activeClass:
      "border-[#6E5D42] bg-[#2B241A] text-[#EDE5D5] shadow-[inset_0_0_0_1px_rgba(164,139,98,0.2)]",
    idleClass:
      "border-[#2A251F] bg-[#161412] text-[#C5BCB0] hover:border-[#4A4033] hover:bg-[#1C1915] hover:text-[#EDE5D5]",
    badgeClass: "border-[#4A4033] bg-[#1F1C18] text-[#DFC38E]",
  },
  Bonus: {
    title: "Desired Positive Modifiers (Include)",
    subtitle: "Match Waystones carrying lucrative pack size, rare monsters, or extra encounters",
    dot: "bg-[#74DF84]",
    activeClass:
      "border-[#2E623C] bg-[#162C1D] text-[#8CEB9B] shadow-[inset_0_0_0_1px_rgba(116,223,132,0.22)]",
    idleClass:
      "border-[#2A251F] bg-[#161412] text-[#C5BCB0] hover:border-[#294D33] hover:bg-[#152119] hover:text-[#EDE5D5]",
    badgeClass: "border-[#294D33] bg-[#1A3020] text-[#74DF84]",
  },
};

function parseNullableInt(raw: string): number | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const n = Number.parseInt(trimmed, 10);
  if (!Number.isFinite(n) || n <= 0) return null;
  return Math.min(999, n);
}

export function WaystoneRegexPanel() {
  const catalog = useSlice6Store((s) => s.catalog);
  const selection = useSlice6Store((s) => s.selection);
  const compiled = useSlice6Store((s) => s.compiled);
  const presets = useSlice6Store((s) => s.presets);
  const activePresetId = useSlice6Store((s) => s.activePresetId);
  const loading = useSlice6Store((s) => s.waystoneLoading);

  const hydrateWaystone = useSlice6Store((s) => s.hydrateWaystone);
  const toggleAvoidMod = useSlice6Store((s) => s.toggleAvoidMod);
  const toggleWantMod = useSlice6Store((s) => s.toggleWantMod);
  const updateSelection = useSlice6Store((s) => s.updateSelection);
  const clearSelection = useSlice6Store((s) => s.clearSelection);
  const applyStarterPreset = useSlice6Store((s) => s.applyStarterPreset);
  const loadSavedPreset = useSlice6Store((s) => s.loadSavedPreset);
  const saveCurrentAsPreset = useSlice6Store((s) => s.saveCurrentAsPreset);
  const renamePreset = useSlice6Store((s) => s.renamePreset);
  const removePreset = useSlice6Store((s) => s.removePreset);

  const [searchQuery, setSearchQuery] = useState("");
  const [categoryFilter, setCategoryFilter] = useState<string>("All");
  const [copiedMain, setCopiedMain] = useState(false);
  const [copiedPresetId, setCopiedPresetId] = useState<number | null>(null);
  const [presetNameDraft, setPresetNameDraft] = useState("");
  const [presetMessage, setPresetMessage] = useState<string | null>(null);
  const [editingPresetId, setEditingPresetId] = useState<number | null>(null);
  const [editingPresetName, setEditingPresetName] = useState("");

  useEffect(() => {
    void hydrateWaystone();
  }, [hydrateWaystone]);

  const categories = useMemo(() => {
    if (!catalog) return ["All"];
    const set = new Set<string>();
    for (const m of catalog.mods) set.add(m.category);
    return ["All", ...Array.from(set).sort((a, b) => a.localeCompare(b))];
  }, [catalog]);

  const filteredMods = useMemo(() => {
    if (!catalog) return [];
    const q = searchQuery.trim().toLowerCase();
    return catalog.mods.filter((m) => {
      if (categoryFilter !== "All" && m.category !== categoryFilter) return false;
      if (!q) return true;
      return (
        m.label.toLowerCase().includes(q) ||
        m.description.toLowerCase().includes(q) ||
        m.category.toLowerCase().includes(q) ||
        m.regexToken.toLowerCase().includes(q)
      );
    });
  }, [catalog, searchQuery, categoryFilter]);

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

  const charCount = compiled?.charCount ?? 0;
  const maxChars = compiled?.maxChars ?? 250;
  const exceedsLimit = compiled?.exceedsLimit ?? false;
  const pct = Math.min(100, Math.round((charCount / Math.max(1, maxChars)) * 100));
  const meterColor = exceedsLimit
    ? "bg-[#E05A5A]"
    : charCount >= 200
      ? "bg-[#D99B38]"
      : "bg-[#74DF84]";
  const meterTextColor = exceedsLimit
    ? "text-[#F08C8C]"
    : charCount >= 200
      ? "text-[#E6B862]"
      : "text-[#74DF84]";

  const flashPresetMessage = (msg: string) => {
    setPresetMessage(msg);
    setTimeout(() => setPresetMessage(null), 2400);
  };

  const handleCopyRegex = async () => {
    if (!compiled?.regex) return;
    await copyTextToClipboard(compiled.regex);
    setCopiedMain(true);
    setTimeout(() => setCopiedMain(false), 1800);
  };

  const handleCopyPresetRegex = async (preset: WaystoneRegexPresetRecord) => {
    if (!preset.generatedRegex) return;
    await copyTextToClipboard(preset.generatedRegex);
    setCopiedPresetId(preset.id);
    setTimeout(() => setCopiedPresetId(null), 1600);
  };

  const handleSavePreset = async (overwriteId: number | null = null) => {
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
    await renamePreset(id, trimmed);
    setEditingPresetId(null);
    setEditingPresetName("");
    flashPresetMessage(`Renamed preset to "${trimmed}".`);
  };

  const handleBatchSeverity = (severity: string, selectAll: boolean) => {
    const groupMods = avoidBySeverity[severity] ?? [];
    const groupIds = groupMods.map((m) => m.id);
    if (groupIds.length === 0) return;
    const current = new Set(selection.avoidModIds);
    if (selectAll) {
      for (const id of groupIds) current.add(id);
    } else {
      for (const id of groupIds) current.delete(id);
    }
    void updateSelection({ avoidModIds: Array.from(current) });
  };

  if (loading && !catalog) {
    return (
      <div className="flex flex-1 items-center justify-center rounded-[4px] border border-[#2A251F] bg-[#161412] p-10 text-[12.5px] text-[#857C6E]">
        Loading PoE 2 Waystone modifier catalog…
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-4">
      {/* Top Compiled Regex Output & 250-char Meter */}
      <section className="rounded-[4px] border border-[#6E5D42]/80 bg-[#161412] p-4 shadow-[0_8px_24px_rgba(0,0,0,0.45)]">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-wrap items-center gap-2.5">
            <ShieldAlert className="h-4 w-4 text-[#DFC38E]" />
            <h2 className="font-display text-[16px] font-semibold text-[#EDE5D5]">
              PoE 2 Stash Search Regex
            </h2>
            <span
              className={`rounded-[2px] border px-2 py-0.5 text-[11px] font-semibold tabular-nums ${
                exceedsLimit
                  ? "border-[#7A3131] bg-[#2B1414] text-[#F08C8C]"
                  : charCount >= 200
                    ? "border-[#6B5022] bg-[#241A10] text-[#E6B862]"
                    : "border-[#2A251F] bg-[#1F1C18] text-[#EDE5D5]"
              }`}
            >
              {charCount} / {maxChars} chars
            </span>
            {compiled && compiled.savedChars > 0 && (
              <span className="rounded-[2px] border border-[#294D33] bg-[#1A3020] px-2 py-0.5 text-[10.5px] font-medium text-[#74DF84] tabular-nums">
                Compacted −{compiled.savedChars} chars
              </span>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={() => void clearSelection()}
              disabled={charCount === 0}
              className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-2.5 py-1.5 text-[11.5px] text-[#C5BCB0] transition-colors hover:border-[#4A4033] hover:text-[#EDE5D5] disabled:opacity-40"
            >
              <RotateCcw className="h-3.5 w-3.5" />
              <span>Clear All</span>
            </button>

            <button
              type="button"
              onClick={() => void handleCopyRegex()}
              disabled={!compiled?.regex}
              className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#6E5D42] bg-[#3E362A] px-3.5 py-1.5 text-[12px] font-medium text-[#EDE5D5] transition-colors hover:bg-[#4F4434] disabled:opacity-40"
            >
              {copiedMain ? (
                <>
                  <Check className="h-3.5 w-3.5 text-[#74DF84]" />
                  <span className="text-[#74DF84]">Copied for PoE 2 Stash</span>
                </>
              ) : (
                <>
                  <Copy className="h-3.5 w-3.5 text-[#DFC38E]" />
                  <span>Copy Regex</span>
                </>
              )}
            </button>
          </div>
        </div>

        {/* Monospace Output Box */}
        <div
          className={`mt-3 rounded-[3px] border px-3 py-2.5 font-mono text-[12px] leading-relaxed select-all break-all ${
            exceedsLimit
              ? "border-[#7A3131] bg-[#1E1212] text-[#F5B4B4]"
              : "border-[#2A251F] bg-[#0F0D0B] text-[#EDE5D5]"
          }`}
        >
          {compiled?.regex ? (
            compiled.regex
          ) : (
            <span className="font-sans text-[12px] text-[#857C6E] select-none">
              Click Deadly / Caution / Bonus Waystone modifiers below or set minimum Item Rarity /
              Pack Size to compile a compact PoE 2 stash filter.
            </span>
          )}
        </div>

        {/* Live 250-char Progress Bar & Breakdown */}
        <div className="mt-2.5 flex flex-col gap-1.5">
          <div className="h-[5px] w-full overflow-hidden rounded-full bg-[#1F1C18]">
            <div
              className={`h-full transition-all duration-150 ${meterColor}`}
              style={{ width: `${pct}%` }}
            />
          </div>

          <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
            <div className="flex flex-wrap items-center gap-3 text-[#857C6E] tabular-nums">
              <span>
                Avoid:{" "}
                <strong className="text-[#E88D8D]">{selection.avoidModIds.length}</strong>
              </span>
              <span>
                Want:{" "}
                <strong className="text-[#74DF84]">{selection.wantModIds.length}</strong>
              </span>
              <span>
                Numeric Floors:{" "}
                <strong className="text-[#DFC38E]">
                  {compiled?.numericClauses.length ?? 0}
                </strong>
              </span>
              {activePreset && (
                <span className="text-[#A48B62]">
                  Active Preset: <strong className="text-[#EDE5D5]">{activePreset.name}</strong>
                </span>
              )}
            </div>
            <span className={`font-medium tabular-nums ${meterTextColor}`}>
              {exceedsLimit
                ? `Over PoE 2 limit by +${compiled?.overageChars ?? 0} chars`
                : `${maxChars - charCount} chars remaining`}
            </span>
          </div>
        </div>

        {compiled?.warning && (
          <div className="mt-2.5 flex items-center gap-2 rounded-[3px] border border-[#7A3131] bg-[#281414] px-3 py-2 text-[11.5px] text-[#F5B4B4]">
            <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-[#E05A5A]" />
            <span>{compiled.warning}</span>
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
              <button
                key={starter.id}
                type="button"
                title={starter.description}
                onClick={() => void applyStarterPreset(starter.id)}
                className="rounded-[3px] border border-[#3B3328] bg-[#1F1C18] px-2.5 py-1 text-[11.5px] text-[#DFC38E] transition-colors hover:border-[#6E5D42] hover:bg-[#2B241A] hover:text-[#EDE5D5]"
              >
                {starter.name}
              </button>
            ))}
          </div>
        )}
      </section>

      {/* Main 2-Column Workspace: Builder Left + Saved Presets Right */}
      <div className="grid grid-cols-1 gap-4 xl:grid-cols-[minmax(0,1fr)_316px]">
        {/* Left: Numeric Floors, Filter Bar & Grouped Modifier Pills */}
        <div className="flex flex-col gap-4">
          {/* Numeric Floors & Custom Tokens */}
          <section className="rounded-[4px] border border-[#2A251F] bg-[#161412] p-3.5">
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
              <div>
                <label className="mb-1 flex items-center justify-between text-[11px] font-medium text-[#C5BCB0]">
                  <span>Min Item Rarity %</span>
                  {selection.minIir !== null && (
                    <button
                      type="button"
                      onClick={() => void updateSelection({ minIir: null })}
                      className="text-[#857C6E] hover:text-[#EDE5D5]"
                    >
                      Clear
                    </button>
                  )}
                </label>
                <input
                  type="number"
                  min={0}
                  max={999}
                  step={5}
                  placeholder="e.g. 80"
                  value={selection.minIir ?? ""}
                  onChange={(e) =>
                    void updateSelection({ minIir: parseNullableInt(e.target.value) })
                  }
                  className="h-[32px] w-full rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2.5 text-[12px] text-[#EDE5D5] placeholder-[#6B6256] tabular-nums focus:border-[#6E5D42] focus:outline-none"
                />
              </div>

              <div>
                <label className="mb-1 flex items-center justify-between text-[11px] font-medium text-[#C5BCB0]">
                  <span>Min Pack Size %</span>
                  {selection.minPackSize !== null && (
                    <button
                      type="button"
                      onClick={() => void updateSelection({ minPackSize: null })}
                      className="text-[#857C6E] hover:text-[#EDE5D5]"
                    >
                      Clear
                    </button>
                  )}
                </label>
                <input
                  type="number"
                  min={0}
                  max={999}
                  step={5}
                  placeholder="e.g. 25"
                  value={selection.minPackSize ?? ""}
                  onChange={(e) =>
                    void updateSelection({ minPackSize: parseNullableInt(e.target.value) })
                  }
                  className="h-[32px] w-full rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2.5 text-[12px] text-[#EDE5D5] placeholder-[#6B6256] tabular-nums focus:border-[#6E5D42] focus:outline-none"
                />
              </div>

              <div>
                <label className="mb-1 flex items-center justify-between text-[11px] font-medium text-[#C5BCB0]">
                  <span>Min Waystone Drop %</span>
                  {selection.minWaystoneChance !== null && (
                    <button
                      type="button"
                      onClick={() => void updateSelection({ minWaystoneChance: null })}
                      className="text-[#857C6E] hover:text-[#EDE5D5]"
                    >
                      Clear
                    </button>
                  )}
                </label>
                <input
                  type="number"
                  min={0}
                  max={999}
                  step={10}
                  placeholder="e.g. 200"
                  value={selection.minWaystoneChance ?? ""}
                  onChange={(e) =>
                    void updateSelection({
                      minWaystoneChance: parseNullableInt(e.target.value),
                    })
                  }
                  className="h-[32px] w-full rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2.5 text-[12px] text-[#EDE5D5] placeholder-[#6B6256] tabular-nums focus:border-[#6E5D42] focus:outline-none"
                />
              </div>
            </div>

            <div className="mt-3 grid grid-cols-1 gap-3 border-t border-[#2A251F] pt-3 sm:grid-cols-2">
              <div>
                <label className="mb-1 block text-[11px] font-medium text-[#C5BCB0]">
                  Custom Exclude Tokens <span className="text-[#857C6E]">(separated by | or ,)</span>
                </label>
                <input
                  type="text"
                  placeholder="e.g. temporal|burning"
                  value={selection.customExclude}
                  onChange={(e) => void updateSelection({ customExclude: e.target.value })}
                  className="h-[30px] w-full rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2.5 font-mono text-[11.5px] text-[#EDE5D5] placeholder-[#6B6256] focus:border-[#6E5D42] focus:outline-none"
                />
              </div>

              <div>
                <label className="mb-1 block text-[11px] font-medium text-[#C5BCB0]">
                  Custom Include Tokens <span className="text-[#857C6E]">(separated by | or ,)</span>
                </label>
                <input
                  type="text"
                  placeholder="e.g. breach|delirium"
                  value={selection.customInclude}
                  onChange={(e) => void updateSelection({ customInclude: e.target.value })}
                  className="h-[30px] w-full rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2.5 font-mono text-[11.5px] text-[#EDE5D5] placeholder-[#6B6256] focus:border-[#6E5D42] focus:outline-none"
                />
              </div>
            </div>
          </section>

          {/* Search & Category Filter */}
          <div className="flex flex-wrap items-center gap-2.5">
            <div className="relative min-w-[220px] flex-1">
              <Search className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-[#857C6E]" />
              <input
                type="text"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder="Search Waystone mods (penetration, curse, recovery)..."
                className="h-[32px] w-full rounded-[3px] border border-[#2A251F] bg-[#110F0D] pr-8 pl-8 text-[12px] text-[#EDE5D5] placeholder-[#857C6E] focus:border-[#6E5D42] focus:outline-none"
              />
              {searchQuery && (
                <button
                  type="button"
                  onClick={() => setSearchQuery("")}
                  aria-label="Clear modifier search"
                  className="absolute top-1/2 right-2 -translate-y-1/2 text-[#857C6E] hover:text-[#EDE5D5]"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              )}
            </div>

            <div className="flex flex-wrap items-center gap-1">
              {categories.map((cat) => {
                const active = categoryFilter === cat;
                return (
                  <button
                    key={cat}
                    type="button"
                    onClick={() => setCategoryFilter(cat)}
                    className={`rounded-[3px] border px-2 py-1 text-[11px] font-medium transition-colors ${
                      active
                        ? "border-[#6E5D42] bg-[#3E362A]/80 text-[#EDE5D5]"
                        : "border-[#2A251F] bg-[#161412] text-[#857C6E] hover:border-[#4A4033] hover:text-[#C5BCB0]"
                    }`}
                  >
                    {cat}
                  </button>
                );
              })}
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
              <section
                key={severity}
                className="rounded-[4px] border border-[#2A251F] bg-[#161412] p-3.5"
              >
                <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2 border-b border-[#2A251F] pb-2">
                  <div>
                    <div className="flex items-center gap-2">
                      <span className={`h-2 w-2 rounded-full ${meta.dot}`} />
                      <h3 className="text-[13px] font-semibold text-[#EDE5D5]">
                        {meta.title}
                      </h3>
                      <span
                        className={`rounded-[2px] border px-1.5 py-0.2 text-[10px] font-semibold tabular-nums ${meta.badgeClass}`}
                      >
                        {selectedInGroup} / {mods.length}
                      </span>
                    </div>
                    <p className="mt-0.5 text-[11px] text-[#857C6E]">{meta.subtitle}</p>
                  </div>

                  <div className="flex items-center gap-2 text-[11px]">
                    <button
                      type="button"
                      onClick={() => handleBatchSeverity(severity, true)}
                      className="text-[#A48B62] hover:text-[#EDE5D5]"
                    >
                      Select all
                    </button>
                    <span className="text-[#4A4033]">·</span>
                    <button
                      type="button"
                      onClick={() => handleBatchSeverity(severity, false)}
                      className="text-[#857C6E] hover:text-[#EDE5D5]"
                    >
                      Clear
                    </button>
                  </div>
                </div>

                <div className="flex flex-wrap gap-1.5">
                  {mods.map((mod) => {
                    const selected = selection.avoidModIds.includes(mod.id);
                    return (
                      <button
                        key={mod.id}
                        type="button"
                        onClick={() => void toggleAvoidMod(mod.id)}
                        title={`${mod.description} — Regex token: "${mod.regexToken}"`}
                        className={`inline-flex items-center gap-1.5 rounded-[3px] border px-2.5 py-1.5 text-left text-[11.5px] transition-colors ${
                          selected ? meta.activeClass : meta.idleClass
                        }`}
                      >
                        <span className="font-medium">{mod.label}</span>
                        <span className="font-mono text-[10px] opacity-65">
                          {mod.regexToken}
                        </span>
                      </button>
                    );
                  })}
                </div>
              </section>
            );
          })}

          {/* Positive / Want Modifiers */}
          {wantMods.length > 0 && (
            <section className="rounded-[4px] border border-[#2A251F] bg-[#161412] p-3.5">
              <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2 border-b border-[#2A251F] pb-2">
                <div>
                  <div className="flex items-center gap-2">
                    <span className={`h-2 w-2 rounded-full ${SEVERITY_META.Bonus.dot}`} />
                    <h3 className="text-[13px] font-semibold text-[#EDE5D5]">
                      {SEVERITY_META.Bonus.title}
                    </h3>
                    <span
                      className={`rounded-[2px] border px-1.5 py-0.2 text-[10px] font-semibold tabular-nums ${SEVERITY_META.Bonus.badgeClass}`}
                    >
                      {wantMods.filter((m) => selection.wantModIds.includes(m.id)).length} /{" "}
                      {wantMods.length}
                    </span>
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
                    <button
                      key={mod.id}
                      type="button"
                      onClick={() => void toggleWantMod(mod.id)}
                      title={`${mod.description} — Regex token: "${mod.regexToken}"`}
                      className={`inline-flex items-center gap-1.5 rounded-[3px] border px-2.5 py-1.5 text-left text-[11.5px] transition-colors ${
                        selected
                          ? SEVERITY_META.Bonus.activeClass
                          : SEVERITY_META.Bonus.idleClass
                      }`}
                    >
                      <span className="font-medium">{mod.label}</span>
                      <span className="font-mono text-[10px] opacity-65">
                        {mod.regexToken}
                      </span>
                    </button>
                  );
                })}
              </div>
            </section>
          )}
        </div>

        {/* Right Sidebar: Saved SQLite Presets */}
        <aside className="flex flex-col gap-3 rounded-[4px] border border-[#2A251F] bg-[#161412] p-3.5 xl:self-start">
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
            <input
              type="text"
              value={presetNameDraft}
              onChange={(e) => setPresetNameDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void handleSavePreset(null);
              }}
              placeholder="Preset name (e.g. T15 Breach Safe)..."
              className="h-[32px] w-full rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2.5 text-[12px] text-[#EDE5D5] placeholder-[#857C6E] focus:border-[#6E5D42] focus:outline-none"
            />
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => void handleSavePreset(null)}
                className="inline-flex flex-1 items-center justify-center gap-1.5 rounded-[3px] border border-[#6E5D42] bg-[#3E362A]/80 px-3 py-1.5 text-[11.5px] font-medium text-[#EDE5D5] transition-colors hover:bg-[#4D4232]"
              >
                <Save className="h-3.5 w-3.5 text-[#DFC38E]" />
                <span>Save New</span>
              </button>
              {activePreset && (
                <button
                  type="button"
                  onClick={() => void handleSavePreset(activePreset.id)}
                  title={`Overwrite "${activePreset.name}"`}
                  className="inline-flex items-center justify-center gap-1 rounded-[3px] border border-[#4A4033] bg-[#1F1C18] px-2.5 py-1.5 text-[11.5px] text-[#DFC38E] transition-colors hover:border-[#6E5D42] hover:text-[#EDE5D5]"
                >
                  <span>Update</span>
                </button>
              )}
            </div>
            {presetMessage && (
              <div className="rounded-[3px] border border-[#3B3328] bg-[#1F1C18] px-2.5 py-1.5 text-[11px] text-[#DFC38E]">
                {presetMessage}
              </div>
            )}
          </div>

          <div className="flex flex-col gap-2 border-t border-[#2A251F] pt-2.5">
            {presets.length === 0 ? (
              <div className="rounded-[3px] border border-dashed border-[#2A251F] bg-[#12100E] px-3 py-5 text-center text-[11.5px] leading-relaxed text-[#857C6E]">
                No saved presets yet. Pick your dangerous Waystone mods and save a reusable regex
                preset for instant stash filtering.
              </div>
            ) : (
              presets.map((preset) => {
                const isActive = preset.id === activePresetId;
                const isEditing = editingPresetId === preset.id;
                return (
                  <div
                    key={preset.id}
                    className={`flex flex-col gap-1.5 rounded-[3px] border p-2.5 transition-colors ${
                      isActive
                        ? "border-[#6E5D42] bg-[#211C16]"
                        : "border-[#2A251F] bg-[#1B1815] hover:border-[#4A4033]"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      {isEditing ? (
                        <div className="flex flex-1 items-center gap-1">
                          <input
                            type="text"
                            value={editingPresetName}
                            onChange={(e) => setEditingPresetName(e.target.value)}
                            onKeyDown={(e) => {
                              if (e.key === "Enter") void handleCommitRename(preset.id);
                              if (e.key === "Escape") setEditingPresetId(null);
                            }}
                            autoFocus
                            className="h-[24px] min-w-0 flex-1 rounded-[2px] border border-[#6E5D42] bg-[#110F0D] px-1.5 text-[11.5px] text-[#EDE5D5] focus:outline-none"
                          />
                          <button
                            type="button"
                            onClick={() => void handleCommitRename(preset.id)}
                            aria-label="Confirm rename"
                            className="p-1 text-[#74DF84] hover:text-white"
                          >
                            <Check className="h-3.5 w-3.5" />
                          </button>
                          <button
                            type="button"
                            onClick={() => setEditingPresetId(null)}
                            aria-label="Cancel rename"
                            className="p-1 text-[#857C6E] hover:text-white"
                          >
                            <X className="h-3.5 w-3.5" />
                          </button>
                        </div>
                      ) : (
                        <button
                          type="button"
                          onClick={() => void loadSavedPreset(preset)}
                          className="min-w-0 flex-1 truncate text-left text-[12.5px] font-medium text-[#EDE5D5] hover:text-[#DFC38E]"
                        >
                          {preset.name}
                        </button>
                      )}

                      <span
                        className={`shrink-0 rounded-[2px] border px-1.5 py-0.2 text-[10px] tabular-nums ${
                          preset.charCount > 250
                            ? "border-[#7A3131] bg-[#281414] text-[#F08C8C]"
                            : "border-[#2A251F] bg-[#141210] text-[#A48B62]"
                        }`}
                      >
                        {preset.charCount}/250
                      </span>
                    </div>

                    <div className="flex items-center gap-2 text-[10.5px] text-[#857C6E] tabular-nums">
                      <span>{preset.avoidModIds.length} avoid</span>
                      <span>·</span>
                      <span>{preset.wantModIds.length} want</span>
                      {preset.minIir ? <span>· ≥{preset.minIir}% IIR</span> : null}
                      {preset.minPackSize ? <span>· ≥{preset.minPackSize}% Pack</span> : null}
                    </div>

                    {preset.generatedRegex && (
                      <div className="truncate rounded-[2px] bg-[#110F0D] px-2 py-1 font-mono text-[10.5px] text-[#A49B8E]">
                        {preset.generatedRegex}
                      </div>
                    )}

                    <div className="mt-0.5 flex items-center justify-between gap-1.5">
                      <button
                        type="button"
                        onClick={() => void loadSavedPreset(preset)}
                        className="rounded-[2px] border border-[#4A4033] bg-[#161412] px-2 py-0.5 text-[10.5px] text-[#EDE5D5] hover:border-[#6E5D42]"
                      >
                        Load
                      </button>
                      <div className="flex items-center gap-1">
                        <button
                          type="button"
                          onClick={() => void handleCopyPresetRegex(preset)}
                          title="Copy preset regex"
                          className="rounded-[2px] border border-[#2A251F] bg-[#161412] px-1.5 py-0.5 text-[10.5px] text-[#C5BCB0] hover:border-[#4A4033] hover:text-[#EDE5D5]"
                        >
                          {copiedPresetId === preset.id ? (
                            <span className="text-[#74DF84]">Copied</span>
                          ) : (
                            "Copy"
                          )}
                        </button>
                        <button
                          type="button"
                          onClick={() => {
                            setEditingPresetId(preset.id);
                            setEditingPresetName(preset.name);
                          }}
                          title="Rename preset"
                          className="p-1 text-[#857C6E] hover:text-[#EDE5D5]"
                        >
                          <Edit3 className="h-3 w-3" />
                        </button>
                        <button
                          type="button"
                          onClick={() => void removePreset(preset.id)}
                          title="Delete preset"
                          className="p-1 text-[#857C6E] hover:text-[#E05A5A]"
                        >
                          <Trash2 className="h-3 w-3" />
                        </button>
                      </div>
                    </div>
                  </div>
                );
              })
            )}
          </div>
        </aside>
      </div>
    </div>
  );
}
