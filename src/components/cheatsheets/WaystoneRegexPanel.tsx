import { PoeButton, PoePanel, PoePlate, PoeInputWell, type PoePlateTone } from "@/components/poe2";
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
    subtitle: "Ground effects, ailment avoidance, and slowdown modifiers",
    dot: "bg-[#A48B62]",
    tone: "gold",
  },
  Bonus: {
    title: "Desired Positive Modifiers (Include)",
    subtitle: "Match Waystones carrying lucrative pack size, rare monsters, or extra encounters",
    dot: "bg-[#74DF84]",
    tone: "gem",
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
      <div className="poe-inset flex flex-1 items-center justify-center border border-[#2A251F] bg-[#161412] p-10 text-[12.5px] text-[#857C6E]">
        Loading PoE 2 Waystone modifier catalog…
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-4">
      {/* Top Compiled Regex Output & 250-char Meter */}
      <PoePanel variant="recessed" className="poe-card">
        <div className="poe-strip flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-wrap items-center gap-2.5">
            <ShieldAlert className="h-4 w-4 text-[#DFC38E]" />
            <h2 className="font-display text-[16px] font-semibold text-[#EDE5D5]">
              PoE 2 Stash Search Regex
            </h2>
            <PoePlate tone={exceedsLimit ? "crimson" : charCount >= 200 ? "gold" : "iron"} className="tabular-nums">
              {charCount} / {maxChars} chars
            </PoePlate>
            {compiled && compiled.savedChars > 0 && (
              <PoePlate tone="gem" className="tabular-nums">
                Compacted −{compiled.savedChars} chars
              </PoePlate>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <PoeButton
              onClick={() => void clearSelection()}
              disabled={charCount === 0}
            >
              <RotateCcw className="h-3.5 w-3.5" />
              <span>Clear All</span>
            </PoeButton>

            <PoeButton
              variant="bronze"
              onClick={() => void handleCopyRegex()}
              disabled={!compiled?.regex}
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
            </PoeButton>
          </div>
        </div>

        {/* Monospace Output Box */}
        <div
          className={`poe-inset mt-3 border px-3 py-2.5 font-mono text-[12px] leading-relaxed select-all break-all ${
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
          <div className="h-[5px] w-full overflow-hidden bg-[#1F1C18]">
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
          <div className="poe-inset mt-2.5 flex items-center gap-2 border border-[#7A3131] bg-[#281414] px-3 py-2 text-[11.5px] text-[#F5B4B4]">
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
              <PoeButton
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
        {/* Left: Numeric Floors, Filter Bar & Grouped Modifiers */}
        <div className="flex flex-col gap-4">
          {/* Numeric Floors & Custom Tokens */}
          <PoePanel variant="recessed" className="poe-card">
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
              <div>
                <label className="mb-1 flex items-center justify-between text-[11px] font-medium text-[#C5BCB0]">
                  <span>Min Item Rarity %</span>
                  {selection.minIir !== null && (
                    <PoeButton
                      size="xs"
                      variant="ghost"
                      onClick={() => void updateSelection({ minIir: null })}
                    >
                      Clear
                    </PoeButton>
                  )}
                </label>
                <PoeInputWell
                  type="number"
                  min={0}
                  max={999}
                  step={5}
                  placeholder="e.g. 80"
                  value={selection.minIir ?? ""}
                  onChange={(e) =>
                    void updateSelection({ minIir: parseNullableInt(e.target.value) })
                  }
                  className="poe-field h-[32px] w-full tabular-nums"
                />
              </div>

              <div>
                <label className="mb-1 flex items-center justify-between text-[11px] font-medium text-[#C5BCB0]">
                  <span>Min Pack Size %</span>
                  {selection.minPackSize !== null && (
                    <PoeButton
                      size="xs"
                      variant="ghost"
                      onClick={() => void updateSelection({ minPackSize: null })}
                    >
                      Clear
                    </PoeButton>
                  )}
                </label>
                <PoeInputWell
                  type="number"
                  min={0}
                  max={999}
                  step={5}
                  placeholder="e.g. 25"
                  value={selection.minPackSize ?? ""}
                  onChange={(e) =>
                    void updateSelection({ minPackSize: parseNullableInt(e.target.value) })
                  }
                  className="poe-field h-[32px] w-full tabular-nums"
                />
              </div>

              <div>
                <label className="mb-1 flex items-center justify-between text-[11px] font-medium text-[#C5BCB0]">
                  <span>Min Waystone Drop %</span>
                  {selection.minWaystoneChance !== null && (
                    <PoeButton
                      size="xs"
                      variant="ghost"
                      onClick={() => void updateSelection({ minWaystoneChance: null })}
                    >
                      Clear
                    </PoeButton>
                  )}
                </label>
                <PoeInputWell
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
                  className="poe-field h-[32px] w-full tabular-nums"
                />
              </div>
            </div>

            <div className="mt-3 grid grid-cols-1 gap-3 border-t border-[#2A251F] pt-3 sm:grid-cols-2">
              <div>
                <label className="mb-1 block text-[11px] font-medium text-[#C5BCB0]">
                  Custom Exclude Tokens <span className="text-[#857C6E]">(separated by | or ,)</span>
                </label>
                <PoeInputWell
                  type="text"
                  placeholder="e.g. temporal|burning"
                  value={selection.customExclude}
                  onChange={(e) => void updateSelection({ customExclude: e.target.value })}
                  className="poe-field h-[30px] w-full font-mono"
                />
              </div>

              <div>
                <label className="mb-1 block text-[11px] font-medium text-[#C5BCB0]">
                  Custom Include Tokens <span className="text-[#857C6E]">(separated by | or ,)</span>
                </label>
                <PoeInputWell
                  type="text"
                  placeholder="e.g. breach|delirium"
                  value={selection.customInclude}
                  onChange={(e) => void updateSelection({ customInclude: e.target.value })}
                  className="poe-field h-[30px] w-full font-mono"
                />
              </div>
            </div>
          </PoePanel>

          {/* Search & Category Filter */}
          <div className="flex flex-wrap items-center gap-2.5">
            <div className="relative min-w-[220px] flex-1">
              <Search className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-[#857C6E]" />
              <PoeInputWell
                type="text"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder="Search Waystone mods (penetration, curse, recovery)..."
                className="poe-field h-[32px] w-full pr-8 pl-8"
              />
              {searchQuery && (
                <PoeButton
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
                    size="xs"
                    variant={active ? "gold" : "iron"}
                    key={cat}
                    onClick={() => setCategoryFilter(cat)}
                  >
                    {cat}
                  </PoeButton>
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
              <PoePanel
                variant="recessed"
                key={severity}
                className="poe-card"
              >
                <div className="poe-strip mb-2.5 flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <div className="flex items-center gap-2">
                      <span className={`h-2 w-2 ${meta.dot}`} />
                      <h3 className="text-[13px] font-semibold text-[#EDE5D5]">
                        {meta.title}
                      </h3>
                      <PoePlate tone={meta.tone} className="tabular-nums">
                        {selectedInGroup} / {mods.length}
                      </PoePlate>
                    </div>
                    <p className="mt-0.5 text-[11px] text-[#857C6E]">{meta.subtitle}</p>
                  </div>

                  <div className="flex items-center gap-2 text-[11px]">
                    <PoeButton
                      size="xs"
                      variant="ghost"
                      onClick={() => handleBatchSeverity(severity, true)}
                    >
                      Select all
                    </PoeButton>
                    <span className="text-[#4A4033]">·</span>
                    <PoeButton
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
                        key={mod.id}
                        size="xs"
                        variant={selected ? "bronze" : "iron"}
                        aria-pressed={selected}
                        onClick={() => void toggleAvoidMod(mod.id)}
                        title={`${mod.description} — Regex token: "${mod.regexToken}"`}
                        className="poe-waystone-mod"
                      >
                        <span className="font-medium">{mod.label}</span>
                        <span className="font-mono text-[10px] opacity-65">
                          {mod.regexToken}
                        </span>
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
                      key={mod.id}
                      size="xs"
                      variant={selected ? "gold" : "iron"}
                      aria-pressed={selected}
                      onClick={() => void toggleWantMod(mod.id)}
                      title={`${mod.description} — Regex token: "${mod.regexToken}"`}
                      className="poe-waystone-mod"
                    >
                      <span className="font-medium">{mod.label}</span>
                      <span className="font-mono text-[10px] opacity-65">
                        {mod.regexToken}
                      </span>
                    </PoeButton>
                  );
                })}
              </div>
            </PoePanel>
          )}
        </div>

        {/* Right Sidebar: Saved SQLite Presets */}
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
              value={presetNameDraft}
              onChange={(e) => setPresetNameDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void handleSavePreset(null);
              }}
              placeholder="Preset name (e.g. T15 Breach Safe)..."
              className="poe-field h-[32px] w-full"
            />
            <div className="flex items-center gap-2">
              <PoeButton
                variant="bronze"
                onClick={() => void handleSavePreset(null)}
                className="flex-1"
              >
                <Save className="h-3.5 w-3.5 text-[#DFC38E]" />
                <span>Save New</span>
              </PoeButton>
              {activePreset && (
                <PoeButton
                  onClick={() => void handleSavePreset(activePreset.id)}
                  title={`Overwrite "${activePreset.name}"`}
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
                              if (e.key === "Enter") void handleCommitRename(preset.id);
                              if (e.key === "Escape") setEditingPresetId(null);
                            }}
                            autoFocus
                            className="poe-field h-[24px] min-w-0 flex-1"
                          />
                          <PoeButton
                            size="xs"
                            onClick={() => void handleCommitRename(preset.id)}
                            aria-label="Confirm rename"
                            className="poe-icon-action"
                          >
                            <Check className="h-3.5 w-3.5" />
                          </PoeButton>
                          <PoeButton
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

                      <PoePlate tone={preset.charCount > 250 ? "crimson" : "currency"} className="shrink-0 tabular-nums">
                        {preset.charCount}/250
                      </PoePlate>
                    </div>

                    <div className="flex items-center gap-2 text-[10.5px] text-[#857C6E] tabular-nums">
                      <span>{preset.avoidModIds.length} avoid</span>
                      <span>·</span>
                      <span>{preset.wantModIds.length} want</span>
                      {preset.minIir ? <span>· ≥{preset.minIir}% IIR</span> : null}
                      {preset.minPackSize ? <span>· ≥{preset.minPackSize}% Pack</span> : null}
                    </div>

                    {preset.generatedRegex && (
                      <div className="truncate bg-[#110F0D] px-2 py-1 font-mono text-[10.5px] text-[#A49B8E]">
                        {preset.generatedRegex}
                      </div>
                    )}

                    <div className="mt-0.5 flex items-center justify-between gap-1.5">
                      <PoeButton
                        size="xs"
                        onClick={() => void loadSavedPreset(preset)}
                      >
                        Load
                      </PoeButton>
                      <div className="flex items-center gap-1">
                        <PoeButton
                          size="xs"
                          onClick={() => void handleCopyPresetRegex(preset)}
                          title="Copy preset regex"
                        >
                          {copiedPresetId === preset.id ? (
                            <span className="text-[#74DF84]">Copied</span>
                          ) : (
                            "Copy"
                          )}
                        </PoeButton>
                        <PoeButton
                          size="xs"
                          onClick={() => {
                            setEditingPresetId(preset.id);
                            setEditingPresetName(preset.name);
                          }}
                          title="Rename preset"
                          className="poe-icon-action"
                        >
                          <Edit3 className="h-3 w-3" />
                        </PoeButton>
                        <PoeButton
                          size="xs"
                          variant="crimson"
                          onClick={() => void removePreset(preset.id)}
                          title="Delete preset"
                          className="poe-icon-action"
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
