import { PoeButton, PoeHeaderBanner, PoePanel, PoePlate, PoeInputWell, type PoePlateTone } from "@/components/poe2";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  Check,
  ChevronDown,
  ChevronRight,
  Code2,
  Copy,
  ExternalLink,
  Folder,
  FolderPlus,
  Loader2,
  Pencil,
  Play,
  Plus,
  Radio,
  RefreshCw,
  RotateCcw,
  Save,
  Search,
  Settings,
  Sparkles,
  Square,
  Trash2,
  Volume2,
  VolumeX,
  X,
} from "lucide-react";
import { FilterAccordions } from "@/components/query/FilterAccordions";
import { ItemTypeCombobox } from "@/components/query/ItemTypeCombobox";
import { QueryResultsTable } from "@/components/query/QueryResultsTable";
import { RawJsonModal } from "@/components/query/RawJsonModal";
import { StatGroupEditor } from "@/components/query/StatGroupEditor";
import { SelectField } from "@/components/ui/SelectField";
import {
  buildComplexQueryTradeUrl,
  MAX_ACTIVE_LIVE_SEARCHES,
} from "@/lib/complexQuery";
import { openTradeUrlExternal } from "@/lib/priceCheck";
import { useAppStore } from "@/store/useAppStore";
import { useComplexQueryStore } from "@/store/useComplexQueryStore";
import type { LiveSearchStatusCode, SavedQueryRecord } from "@/types/app";

function isRunningStatus(status?: LiveSearchStatusCode): boolean {
  return Boolean(
    status &&
      ["connecting", "connected", "reconnecting", "polling", "rate_limited"].includes(status),
  );
}

function liveTone(status?: LiveSearchStatusCode): PoePlateTone {
  switch (status) {
    case "connected":
      return "gem";
    case "polling":
      return "gold";
    case "connecting":
    case "reconnecting":
      return "unique";
    case "auth_required":
    case "cloudflare_blocked":
    case "rate_limited":
    case "error":
      return "crimson";
    default:
      return "iron";
  }
}

function formatLiveStatusLabel(status?: LiveSearchStatusCode, fallback?: string): string {
  switch (status) {
    case "connected":
      return "Live";
    case "polling":
      return "Auto-Check";
    case "connecting":
      return "Connecting";
    case "reconnecting":
      return "Reconnecting";
    case "auth_required":
      return "Sign-In Required";
    case "cloudflare_blocked":
      return "Blocked — Use Auto-Check";
    case "rate_limited":
      return "Rate Limited";
    case "error":
      return "Live Search Error";
    case "stopped":
      return "Stopped";
    default:
      return fallback ? fallback.replace(/_/g, " ") : "Idle";
  }
}

function statusDotClass(status?: LiveSearchStatusCode): string {
  switch (status) {
    case "connected":
      return "bg-[#74DF84] animate-pulse";
    case "polling":
      return "bg-[#DFC38E]";
    case "connecting":
    case "reconnecting":
      return "bg-[#D99B38] animate-pulse";
    case "auth_required":
    case "cloudflare_blocked":
    case "rate_limited":
    case "error":
      return "bg-[#E05A5A]";
    default:
      return "bg-[#4A4033]";
  }
}

export function ComplexQueryScreen() {
  const { developerMode, league, upgradeComparisonEnabled } = useAppStore((s) => s.settings);
  const setActiveRoute = useAppStore((s) => s.setActiveRoute);
  const toggleRightDock = useAppStore((s) => s.toggleRightDock);
  const rightDockOpen = useAppStore((s) => s.rightDockOpen);

  const catalog = useComplexQueryStore((s) => s.catalog);
  const statById = useComplexQueryStore((s) => s.statById);
  const catalogLoading = useComplexQueryStore((s) => s.catalogLoading);
  const catalogError = useComplexQueryStore((s) => s.catalogError);

  const folders = useComplexQueryStore((s) => s.folders);
  const savedQueries = useComplexQueryStore((s) => s.savedQueries);

  const activeQueryId = useComplexQueryStore((s) => s.activeQueryId);
  const queryName = useComplexQueryStore((s) => s.queryName);
  const folderId = useComplexQueryStore((s) => s.folderId);
  const sourceLocale = useComplexQueryStore((s) => s.sourceLocale);
  const autoRelaxPct = useComplexQueryStore((s) => s.autoRelaxPct);
  const soundEnabled = useComplexQueryStore((s) => s.soundEnabled);
  const pollFallbackEnabled = useComplexQueryStore((s) => s.pollFallbackEnabled);
  const doc = useComplexQueryStore((s) => s.doc);
  const dirty = useComplexQueryStore((s) => s.dirty);
  const handoffNotice = useComplexQueryStore((s) => s.handoffNotice);

  const lastRelaxResult = useComplexQueryStore((s) => s.lastRelaxResult);
  const docBeforeRelax = useComplexQueryStore((s) => s.docBeforeRelax);

  const searching = useComplexQueryStore((s) => s.searching);
  const searchResult = useComplexQueryStore((s) => s.searchResult);
  const searchError = useComplexQueryStore((s) => s.searchError);

  const liveStatuses = useComplexQueryStore((s) => s.liveStatuses);
  const liveError = useComplexQueryStore((s) => s.liveError);

  const loadCatalog = useComplexQueryStore((s) => s.loadCatalog);
  const hydrateAll = useComplexQueryStore((s) => s.hydrateAll);
  const createFolder = useComplexQueryStore((s) => s.createFolder);
  const renameFolder = useComplexQueryStore((s) => s.renameFolder);
  const deleteFolder = useComplexQueryStore((s) => s.deleteFolder);
  const selectSavedQuery = useComplexQueryStore((s) => s.selectSavedQuery);
  const startNewDraft = useComplexQueryStore((s) => s.startNewDraft);
  const saveActiveQuery = useComplexQueryStore((s) => s.saveActiveQuery);
  const duplicateQuery = useComplexQueryStore((s) => s.duplicateQuery);
  const deleteQuery = useComplexQueryStore((s) => s.deleteQuery);

  const setMeta = useComplexQueryStore((s) => s.setMeta);
  const setQueryTopLevel = useComplexQueryStore((s) => s.setQueryTopLevel);
  const setFilterValue = useComplexQueryStore((s) => s.setFilterValue);
  const clearFilterGroup = useComplexQueryStore((s) => s.clearFilterGroup);
  const addStatGroup = useComplexQueryStore((s) => s.addStatGroup);
  const updateStatGroup = useComplexQueryStore((s) => s.updateStatGroup);
  const removeStatGroup = useComplexQueryStore((s) => s.removeStatGroup);
  const addStatRow = useComplexQueryStore((s) => s.addStatRow);
  const updateStatRow = useComplexQueryStore((s) => s.updateStatRow);
  const removeStatRow = useComplexQueryStore((s) => s.removeStatRow);
  const applyFamilyTotalToGroup = useComplexQueryStore((s) => s.applyFamilyTotalToGroup);
  const deduplicateWeightedOverlap = useComplexQueryStore((s) => s.deduplicateWeightedOverlap);

  const loadFromTradeJson = useComplexQueryStore((s) => s.loadFromTradeJson);
  const exportActiveJson = useComplexQueryStore((s) => s.exportActiveJson);
  const clearHandoffNotice = useComplexQueryStore((s) => s.clearHandoffNotice);

  const runSearch = useComplexQueryStore((s) => s.runSearch);
  const applyAutoRelax = useComplexQueryStore((s) => s.applyAutoRelax);
  const undoAutoRelax = useComplexQueryStore((s) => s.undoAutoRelax);

  const startLiveForActive = useComplexQueryStore((s) => s.startLiveForActive);
  const toggleLiveForSaved = useComplexQueryStore((s) => s.toggleLiveForSaved);
  const stopLive = useComplexQueryStore((s) => s.stopLive);
  const togglePollFallback = useComplexQueryStore((s) => s.togglePollFallback);
  const resumeEnabledLive = useComplexQueryStore((s) => s.resumeEnabledLive);
  const clearLiveError = useComplexQueryStore((s) => s.clearLiveError);

  const [newFolderOpen, setNewFolderOpen] = useState(false);
  const [newFolderName, setNewFolderName] = useState("");
  const [renamingFolderId, setRenamingFolderId] = useState<number | null>(null);
  const [renameDraft, setRenameDraft] = useState("");
  const [collapsedFolders, setCollapsedFolders] = useState<Record<number, boolean>>({});
  const [jsonModalOpen, setJsonModalOpen] = useState(false);
  const [jsonModalDraft, setJsonModalDraft] = useState("");
  const [savedToast, setSavedToast] = useState(false);
  const [sidebarError, setSidebarError] = useState<string | null>(null);
  const resultsRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (searchResult && !searchResult.requiresAuthHint) {
      resultsRef.current?.scrollIntoView({ behavior: "smooth", block: "nearest" });
    }
  }, [searchResult]);

  useEffect(() => {
    void loadCatalog(false);
  }, [loadCatalog]);

  useEffect(() => {
    void hydrateAll(league);
  }, [league, hydrateAll]);

  // Live-schema options extracted from `GET /api/trade2/data/filters`
  const { statusOptions, categoryOptions, rarityOptions } = useMemo(() => {
    const groups = catalog?.filters ?? [];
    const statusField = groups
      .find((g) => g.id === "status_filters")
      ?.filters.find((f) => f.id === "status");
    const typeGroup = groups.find((g) => g.id === "type_filters");
    const catField = typeGroup?.filters.find((f) => f.id === "category");
    const rarField = typeGroup?.filters.find((f) => f.id === "rarity");

    return {
      statusOptions:
        statusField?.options.map((o) => ({ value: o.id ?? "available", label: o.text })) ?? [
          { value: "available", label: "Instant Buyout and In Person" },
          { value: "securable", label: "Instant Buyout" },
          { value: "onlineleague", label: "In Person (Online in League)" },
          { value: "online", label: "In Person (Online)" },
          { value: "any", label: "Any" },
        ],
      categoryOptions:
        catField?.options.map((o) => ({ value: o.id ?? "", label: o.text || "Any" })) ?? [
          { value: "", label: "Any" },
        ],
      rarityOptions:
        rarField?.options.map((o) => ({ value: o.id ?? "", label: o.text || "Any" })) ?? [
          { value: "", label: "Any" },
          { value: "normal", label: "Normal" },
          { value: "magic", label: "Magic" },
          { value: "rare", label: "Rare" },
          { value: "unique", label: "Unique" },
          { value: "nonunique", label: "Any Non-Unique" },
        ],
    };
  }, [catalog]);

  const activeLiveCount = useMemo(
    () =>
      Object.values(liveStatuses).filter((st) => isRunningStatus(st.status)).length,
    [liveStatuses],
  );

  const resumableSavedCount = useMemo(
    () =>
      savedQueries.filter(
        (q) => q.liveEnabled && !isRunningStatus(liveStatuses[q.id]?.status),
      ).length,
    [savedQueries, liveStatuses],
  );

  const activeLiveState = activeQueryId ? liveStatuses[activeQueryId] : undefined;
  const activeIsRunning = isRunningStatus(activeLiveState?.status);

  const activeWeightGroupCount = useMemo(
    () =>
      doc.stats.filter(
        (g) =>
          !g.disabled &&
          (g.type === "weight" || g.type === "weight2") &&
          g.filters.some((f) => !f.disabled && f.id.trim().length > 0),
      ).length,
    [doc.stats],
  );

  const currentSortKey = useMemo(() => {
    const entries = Object.entries(doc.sort ?? {});
    if (entries.length === 0) return "price:asc";
    const [k, v] = entries[0];
    return `${k}:${v}`;
  }, [doc.sort]);

  const sortOptions = useMemo(() => {
    const opts = [
      { value: "price:asc", label: "Sort: Price (Low → High)" },
      { value: "price:desc", label: "Sort: Price (High → Low)" },
      { value: "indexed:desc", label: "Sort: Listed (Newest)" },
      { value: "ilvl:desc", label: "Sort: Item Level (High)" },
    ];
    // Official GGG statgroup.0 ordinal is verified for a single active weighted sum group
    // (even after a preceding AND group); avoid unverified multi-sum statgroup.N guessing.
    if (activeWeightGroupCount === 1) {
      opts.splice(1, 0, {
        value: "statgroup.0:desc",
        label: "Sort: Weighted Sum (High)",
      });
    }
    return opts;
  }, [activeWeightGroupCount]);

  const activeCategory = doc.filters.type_filters?.filters.category?.option ?? "";
  const activeRarity = doc.filters.type_filters?.filters.rarity?.option ?? "";

  const handleOpenJsonModal = async () => {
    const exported = await exportActiveJson();
    setJsonModalDraft(exported);
    setJsonModalOpen(true);
  };

  const handleSave = async (saveAsNew = false) => {
    try {
      setSidebarError(null);
      await saveActiveQuery(league, saveAsNew);
      setSavedToast(true);
      setTimeout(() => setSavedToast(false), 1600);
    } catch (err) {
      setSidebarError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleCreateFolder = async () => {
    if (!newFolderName.trim()) return;
    try {
      setSidebarError(null);
      await createFolder(newFolderName.trim());
      setNewFolderName("");
      setNewFolderOpen(false);
    } catch (err) {
      setSidebarError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleCommitRename = async (id: number) => {
    if (!renameDraft.trim()) {
      setRenamingFolderId(null);
      return;
    }
    try {
      await renameFolder(id, renameDraft.trim());
    } catch (err) {
      setSidebarError(err instanceof Error ? err.message : String(err));
    } finally {
      setRenamingFolderId(null);
    }
  };

  const uncategorizedQueries = useMemo(
    () => savedQueries.filter((q) => q.folderId === null),
    [savedQueries],
  );

  const renderSavedQueryRow = (q: SavedQueryRecord) => {
    const st = liveStatuses[q.id];
    const selected = activeQueryId === q.id;
    const running = isRunningStatus(st?.status);

    return (
      <div
        key={q.id}
        className={`poe-inset group flex items-center justify-between gap-1.5 border px-2 py-1.5 text-[11.5px] transition-colors ${
          selected
            ? "border-[#6E5D42] bg-[#2B241B] text-[#EDE5D5]"
            : "border-transparent bg-[#161412]/70 text-[#C5BCB0] hover:border-[#2A251F] hover:bg-[#1F1C18]"
        }`}
      >
        <button
          type="button"
          onClick={() => void selectSavedQuery(q.id)}
          className="poe-row-action flex min-w-0 flex-1 items-center gap-2 text-left"
        >
          <span
            title={
              st
                ? `${formatLiveStatusLabel(st.status, st.statusCodeLabel)}${st.message ? `: ${st.message}` : ""}`
                : "Idle"
            }
            className={`h-2 w-2 shrink-0 ${statusDotClass(st?.status)}`}
          />
          <div className="min-w-0 flex-1">
            <div className="truncate font-medium leading-tight">{q.name}</div>
            <div className="flex items-center gap-1.5 text-[10px] text-[#857C6E]">
              <span>
                {st && st.status !== "stopped"
                  ? formatLiveStatusLabel(st.status, st.statusCodeLabel)
                  : q.pollFallbackEnabled
                    ? "Auto-Check 45s"
                    : "Live"}
              </span>
              {st && st.alertsCount > 0 && (
                <span className="text-[#DFC38E] tabular-nums">· {st.alertsCount} alerts</span>
              )}
            </div>
          </div>
        </button>

        <div className="flex shrink-0 items-center gap-0.5 opacity-70 transition-opacity group-hover:opacity-100">
          <PoeButton
            size="xs"
            variant={running ? "gold" : "iron"}
            title={running ? "Stop Live Search" : "Start Live Search"}
            onClick={() => void toggleLiveForSaved(q.id)}
            className="poe-icon-action"
          >
            {running ? <Square className="h-3 w-3" /> : <Radio className="h-3 w-3" />}
          </PoeButton>
          <PoeButton
            size="xs"
            title="Duplicate query"
            onClick={() => void duplicateQuery(q.id)}
            className="poe-icon-action"
          >
            <Copy className="h-3 w-3" />
          </PoeButton>
          <PoeButton
            size="xs"
            variant="crimson"
            title="Delete query"
            onClick={() => void deleteQuery(q.id)}
            className="poe-icon-action"
          >
            <Trash2 className="h-3 w-3" />
          </PoeButton>
        </div>
      </div>
    );
  };

  const zeroResultHighlight = Boolean(
    searchResult && !searchResult.requiresAuthHint && searchResult.totalMatches === 0,
  );

  return (
    <div className="poe-workspace poe-scroll flex h-full overflow-hidden">
      {/* Left Saved Queries & Folders Sidebar */}
      <aside className="poe-side poe-scroll flex h-full w-[252px] shrink-0 flex-col border-r border-[#2A251F] bg-[#12100E] p-3">
        <div className="poe-strip flex items-center justify-between gap-1.5 pb-2">
          <div className="flex items-center gap-1.5">
            <span className="text-[10.5px] font-semibold tracking-[0.12em] text-[#857C6E] uppercase">
              Saved Queries
            </span>
            <PoePlate tone={activeLiveCount > 0 ? "gem" : "iron"} className="poe-tag tabular-nums">
              {activeLiveCount}/{MAX_ACTIVE_LIVE_SEARCHES} Live
            </PoePlate>
          </div>

          <div className="flex items-center gap-1">
            <PoeButton
              size="xs"
              onClick={() => setNewFolderOpen((v) => !v)}
              title="New folder"
              className="poe-icon-action h-6 w-6"
            >
              <FolderPlus className="h-3.5 w-3.5" />
            </PoeButton>
            <PoeButton
              size="xs"
              onClick={() => startNewDraft(folderId)}
              title="New blank query"
              className="poe-icon-action h-6 w-6"
            >
              <Plus className="h-3.5 w-3.5" />
            </PoeButton>
          </div>
        </div>

        {/* Quick Sidebar Controls (Import JSON + Manual 1-Click Resume Live) */}
        <div className="mb-2.5 flex flex-col gap-1.5">
          <PoeButton
            onClick={() => void handleOpenJsonModal()}
            className="w-full"
          >
            <Code2 className="h-3.5 w-3.5 text-[#A48B62]" />
            <span>{developerMode ? "Import / Export Raw JSON" : "Import / Export Search"}</span>
          </PoeButton>

          {resumableSavedCount > 0 && (
            <PoeButton
              variant="bronze"
              onClick={() => void resumeEnabledLive(league)}
              title="Resume saved queries marked Live Enabled (never auto-starts silently on boot)"
              className="w-full"
            >
              <Play className="h-3 w-3" />
              <span>Resume Live ({resumableSavedCount})</span>
            </PoeButton>
          )}
        </div>

        {/* Inline New Folder Creator */}
        {newFolderOpen && (
          <div className="poe-inset mb-2.5 flex items-center gap-1 border border-[#6E5D42]/70 bg-[#161412] p-1.5">
            <PoeInputWell
              type="text"
              autoFocus
              value={newFolderName}
              onChange={(e) => setNewFolderName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void handleCreateFolder();
                if (e.key === "Escape") setNewFolderOpen(false);
              }}
              placeholder="Folder name..."
              className="poe-field h-[26px] min-w-0 flex-1"
            />
            <PoeButton
              size="xs"
              variant="ghost"
              onClick={() => void handleCreateFolder()}
              className="h-[26px] w-[26px] shrink-0"
            >
              <Check className="h-3.5 w-3.5" />
            </PoeButton>
          </div>
        )}

        {sidebarError && (
          <div className="poe-inset mb-2 border border-[#6E2A2A] bg-[#2B1414] px-2 py-1.5 text-[11px] text-[#F0A4A4]">
            {sidebarError}
          </div>
        )}

        {/* Folders & Saved Query Tree */}
        <div className="flex flex-1 flex-col gap-2 overflow-y-auto pr-0.5">
          {folders.length === 0 && savedQueries.length === 0 ? (
            <div className="poe-inset flex flex-1 flex-col items-center justify-center border border-dashed border-[#2A251F] bg-[#161412]/70 px-3 py-6 text-center">
              <Folder className="mb-2 h-6 w-6 text-[#4A4033]" />
              <p className="text-[12px] font-medium text-[#C5BCB0]">No saved queries yet</p>
              <p className="mt-1 text-[11px] leading-relaxed text-[#857C6E]">
                Create or import a trade search, then click Save to organize
                folders and run Live Search.
              </p>
            </div>
          ) : (
            <>
              {folders.map((folder) => {
                const itemsInFolder = savedQueries.filter((q) => q.folderId === folder.id);
                const collapsed = Boolean(collapsedFolders[folder.id]);
                const isRenaming = renamingFolderId === folder.id;

                return (
                  <div
                    key={folder.id}
                    className="poe-inset border border-[#221E19] bg-[#141210]"
                  >
                    <div className="group flex items-center justify-between gap-1 px-2 py-1.5">
                      {isRenaming ? (
                        <PoeInputWell
                          type="text"
                          autoFocus
                          value={renameDraft}
                          onChange={(e) => setRenameDraft(e.target.value)}
                          onBlur={() => void handleCommitRename(folder.id)}
                          onKeyDown={(e) => {
                            if (e.key === "Enter") void handleCommitRename(folder.id);
                            if (e.key === "Escape") setRenamingFolderId(null);
                          }}
                          className="poe-field h-[22px] min-w-0 flex-1"
                        />
                      ) : (
                        <button
                          type="button"
                          onClick={() =>
                            setCollapsedFolders((prev) => ({
                              ...prev,
                              [folder.id]: !prev[folder.id],
                            }))
                          }
                          className="poe-row-action flex min-w-0 flex-1 items-center gap-1.5 text-left text-[11.5px] font-semibold text-[#DFC38E]"
                        >
                          {collapsed ? (
                            <ChevronRight className="h-3 w-3 shrink-0 text-[#857C6E]" />
                          ) : (
                            <ChevronDown className="h-3 w-3 shrink-0 text-[#A48B62]" />
                          )}
                          <Folder className="h-3 w-3 shrink-0 text-[#A48B62]" />
                          <span className="truncate">{folder.name}</span>
                          <span className="text-[10px] font-normal text-[#857C6E] tabular-nums">
                            ({itemsInFolder.length})
                          </span>
                        </button>
                      )}

                      {!isRenaming && (
                        <div className="flex items-center gap-0.5 opacity-0 transition-opacity group-hover:opacity-100">
                          <PoeButton
                            size="xs"
                            title="Rename folder"
                            onClick={() => {
                              setRenamingFolderId(folder.id);
                              setRenameDraft(folder.name);
                            }}
                            className="poe-icon-action"
                          >
                            <Pencil className="h-2.5 w-2.5" />
                          </PoeButton>
                          <PoeButton
                            size="xs"
                            variant="crimson"
                            title="Delete folder (keeps queries)"
                            onClick={() => void deleteFolder(folder.id)}
                            className="poe-icon-action"
                          >
                            <Trash2 className="h-2.5 w-2.5" />
                          </PoeButton>
                        </div>
                      )}
                    </div>

                    {!collapsed && (
                      <div className="flex flex-col gap-1 border-t border-[#221E19] p-1.5">
                        {itemsInFolder.length === 0 ? (
                          <div className="px-2 py-1 text-[10.5px] text-[#6E665A]">
                            Empty folder
                          </div>
                        ) : (
                          itemsInFolder.map(renderSavedQueryRow)
                        )}
                      </div>
                    )}
                  </div>
                );
              })}

              {uncategorizedQueries.length > 0 && (
                <div className="flex flex-col gap-1">
                  {folders.length > 0 && (
                    <span className="px-1 text-[10px] font-semibold tracking-wider text-[#6E665A] uppercase">
                      Uncategorized
                    </span>
                  )}
                  {uncategorizedQueries.map(renderSavedQueryRow)}
                </div>
              )}
            </>
          )}
        </div>
      </aside>

      {/* Main Composer & Live Results Workspace (outer block scroll wrapper prevents flex-shrinking children) */}
      <div className="min-w-0 flex-1 overflow-y-auto p-5 pb-8">
        <div className="flex flex-col gap-3">
        <PoePanel variant="recessed" className="poe-page-heading poe-screen-heading poe-query-heading">
          <PoeHeaderBanner as="h1">Complex Query</PoeHeaderBanner>
          <div className="flex min-w-0 flex-[1_1_160px] flex-wrap items-center gap-x-2 gap-y-1">
            <PoePlate tone={liveTone(activeLiveState?.status)} className="poe-tag">
              <span
                className={`h-1.5 w-1.5 ${statusDotClass(activeLiveState?.status)}`}
              />
              <span>
                {activeLiveState
                  ? formatLiveStatusLabel(activeLiveState.status, activeLiveState.statusCodeLabel)
                  : "Idle"}
              </span>
            </PoePlate>
            <p className="text-[11.5px] text-[#857C6E]">
              PoE 2 Trade · {league}
              {catalog
                ? ` · ${catalog.status.filterGroupCount ?? catalog.filters.length} filter groups · ${catalog.stats.length.toLocaleString("en-US")} modifiers`
                : ""}
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <PoeButton
              variant={soundEnabled ? "gold" : "iron"}
              onClick={() => setMeta({ soundEnabled: !soundEnabled })}
              title={soundEnabled ? "Alert chime enabled for this query" : "Alert chime muted for this query"}
              className="h-[30px]"
            >
              {soundEnabled ? (
                <Volume2 className="h-3.5 w-3.5 text-[#C2A677]" />
              ) : (
                <VolumeX className="h-3.5 w-3.5" />
              )}
              <span>Chime</span>
            </PoeButton>

            <PoeButton
              variant="bronze"
              onClick={() => void handleSave(false)}
              className="h-[30px]"
            >
              {savedToast ? (
                <Check className="h-3.5 w-3.5 text-[#74DF84]" />
              ) : (
                <Save className="h-3.5 w-3.5 text-[#DFC38E]" />
              )}
              <span>
                {savedToast
                  ? "Saved"
                  : activeIsRunning && dirty
                    ? "Save & Restart Live"
                    : activeQueryId
                      ? dirty
                        ? "Save Changes"
                        : "Saved"
                      : "Save Query"}
              </span>
            </PoeButton>

            <PoeButton
              onClick={() => void handleOpenJsonModal()}
              className="h-[30px]"
            >
              <Code2 className="h-3.5 w-3.5 text-[#A48B62]" />
              <span>{developerMode ? "Raw JSON" : "Import / Export"}</span>
            </PoeButton>

            {!rightDockOpen && (
              <PoeButton
                onClick={toggleRightDock}
                className="h-[30px]"
              >
                <Radio className="h-3.5 w-3.5 text-[#D99B38]" />
                <span>Live Alerts Dock</span>
              </PoeButton>
            )}
          </div>
        </PoePanel>

        {/* Handoff Banner (from Price Check Popup / History) */}
        {handoffNotice && (
          <div className="poe-inset flex items-center justify-between gap-2 border border-[#6E5D42]/80 bg-[#241E16] px-3.5 py-2 text-[11.5px] text-[#DFC38E]">
            <div className="flex items-center gap-2">
              <Sparkles className="h-3.5 w-3.5 shrink-0 text-[#DFC38E]" />
              <span>{handoffNotice}</span>
            </div>
            <PoeButton
              size="xs"
              onClick={clearHandoffNotice}
              className="poe-icon-action"
            >
              <X className="h-3.5 w-3.5" />
            </PoeButton>
          </div>
        )}

        {/* Catalog Sync Loading / Error Banner */}
        {catalogLoading && !catalog && (
          <div className="poe-inset flex items-center gap-2 border border-[#2A251F] bg-[#161412] px-3.5 py-2 text-[12px] text-[#C5BCB0]">
            <Loader2 className="h-3.5 w-3.5 animate-spin text-[#C2A677]" />
            <span>Syncing PoE 2 trade filters, items, and modifiers…</span>
          </div>
        )}

        {catalogError && (
          <div className="poe-inset flex items-center justify-between gap-2 border border-[#593E20] bg-[#241A10] px-3.5 py-2 text-[12px] text-[#D99B38]">
            <span>Failed to sync live PoE 2 catalog: {catalogError}</span>
            <PoeButton
              size="xs"
              onClick={() => void loadCatalog(true)}
            >
              <RefreshCw className="h-3 w-3" />
              <span>Retry</span>
            </PoeButton>
          </div>
        )}

        {/* Primary Query Identity + Base Item / Category / Status / Rarity Bar */}
        <PoePanel variant="recessed" className="poe-card poe-query-fields grid shrink-0 grid-cols-1 gap-3 md:grid-cols-12">
          <label className="flex flex-col gap-1 md:col-span-3">
            <span className="text-[11px] font-medium text-[#857C6E]">Query Name</span>
            <PoeInputWell
              type="text"
              value={queryName}
              onChange={(e) => setMeta({ queryName: e.target.value })}
              className="poe-field h-[34px]"
            />
          </label>

          <div className="flex flex-col gap-1 md:col-span-3">
            <span className="text-[11px] font-medium text-[#857C6E]">Folder</span>
            <SelectField
              ariaLabel="Query folder"
              value={folderId !== null ? String(folderId) : ""}
              onChange={(v) => setMeta({ folderId: v ? Number(v) : null })}
              wrapperClassName="w-full"
              options={[
                { value: "", label: "Uncategorized" },
                ...folders.map((f) => ({ value: String(f.id), label: f.name })),
              ]}
            />
          </div>

          <div className="flex flex-col gap-1 md:col-span-3">
            <span className="text-[11px] font-medium text-[#857C6E]">Item Base / Unique</span>
            <ItemTypeCombobox
              items={catalog?.items ?? []}
              name={doc.name}
              typeName={doc.typeName}
              typeDiscriminator={doc.typeDiscriminator}
              onSelect={({ name, typeName, typeDiscriminator }) =>
                setQueryTopLevel({ name, typeName, typeDiscriminator })
              }
            />
          </div>

          <div className="flex flex-col gap-1 md:col-span-3">
            <span className="text-[11px] font-medium text-[#857C6E]">Item Category</span>
            <SelectField
              ariaLabel="Item category"
              value={activeCategory}
              onChange={(val) =>
                setFilterValue(
                  "type_filters",
                  "category",
                  val ? { option: val } : null,
                )
              }
              wrapperClassName="w-full"
              options={categoryOptions}
            />
          </div>

          <div className="flex flex-col gap-1 md:col-span-5">
            <span className="text-[11px] font-medium text-[#857C6E]">Listing Status</span>
            <SelectField
              ariaLabel="Listing status"
              value={doc.status}
              onChange={(val) => setQueryTopLevel({ status: val })}
              wrapperClassName="w-full"
              options={statusOptions}
            />
          </div>

          <div className="flex flex-col gap-1 md:col-span-3">
            <span className="text-[11px] font-medium text-[#857C6E]">Item Rarity</span>
            <SelectField
              ariaLabel="Item rarity"
              value={activeRarity}
              onChange={(val) =>
                setFilterValue(
                  "type_filters",
                  "rarity",
                  val ? { option: val } : null,
                )
              }
              wrapperClassName="w-full"
              options={rarityOptions}
            />
          </div>

          <div className="flex flex-col gap-1 md:col-span-4">
            <span className="text-[11px] font-medium text-[#857C6E]">Sort By</span>
            <SelectField
              ariaLabel="Sort order"
              value={currentSortKey}
              onChange={(val) => {
                const [k, dir] = val.split(":");
                if (k && dir) setQueryTopLevel({ sort: { [k]: dir } });
              }}
              wrapperClassName="w-full"
              options={sortOptions}
            />
          </div>
        </PoePanel>

        {/* Collapsible Live-Schema Filter Accordions */}
        <FilterAccordions
          schemaGroups={catalog?.filters ?? []}
          activeFilters={doc.filters}
          onChangeFilter={setFilterValue}
          onClearGroup={clearFilterGroup}
        />

        {/* Nested Multi-Group Stat Filter Editor */}
        <StatGroupEditor
          groups={doc.stats}
          statsCatalog={catalog?.stats ?? []}
          statById={statById}
          onAddGroup={addStatGroup}
          onUpdateGroup={updateStatGroup}
          onRemoveGroup={removeStatGroup}
          onAddRow={addStatRow}
          onUpdateRow={updateStatRow}
          onRemoveRow={removeStatRow}
          onApplyFamilyTotal={applyFamilyTotalToGroup}
          onDeduplicateOverlap={deduplicateWeightedOverlap}
        />

        {/* Action Bar (Run Search, Auto-Relax, Live Search, Polite Poll Fallback, Open on Trade) */}
        <PoePanel variant="recessed" className="poe-card flex shrink-0 flex-wrap items-center justify-between gap-2.5">
          <div className="flex flex-wrap items-center gap-2">
            <PoeButton
              variant="bronze"
              disabled={searching}
              onClick={() => void runSearch(league)}
              className="h-[34px]"
            >
              {searching ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin text-[#DFC38E]" />
              ) : (
                <Search className="h-3.5 w-3.5 text-[#DFC38E]" />
              )}
              <span>{searching ? "Searching PoE 2 Trade…" : "Run Search"}</span>
            </PoeButton>

            {/* Auto-Relax Controls */}
            <div className="poe-inset flex items-center overflow-hidden border border-[#2A251F]">
              <PoeButton
                variant={zeroResultHighlight ? "gold" : "iron"}
                disabled={searching}
                onClick={() => void applyAutoRelax(league, true)}
                title="Loosen all numeric minimums (stat rolls, DPS, defenses, weighted sum min) and re-run search"
                className="h-[34px]"
              >
                <Sparkles className="h-3.5 w-3.5 text-[#C2A677]" />
                <span>Auto-Relax (-{autoRelaxPct}%)</span>
              </PoeButton>
              <SelectField
                ariaLabel="Auto-relax step percentage"
                compact
                value={String(autoRelaxPct)}
                onChange={(v) => setMeta({ autoRelaxPct: Number(v) || 10 })}
                wrapperClassName="w-[74px]"
                buttonClassName="h-[34px] tabular-nums"
                options={[
                  { value: "5", label: "5%" },
                  { value: "10", label: "10%" },
                  { value: "15", label: "15%" },
                  { value: "20", label: "20%" },
                ]}
              />
            </div>

            {docBeforeRelax && (
              <PoeButton
                onClick={undoAutoRelax}
                className="h-[34px]"
              >
                <RotateCcw className="h-3.5 w-3.5" />
                <span>Undo Relax</span>
              </PoeButton>
            )}
          </div>

          {/* Right: Live Search & Opt-In Polite Polling Fallback */}
          <div className="flex flex-wrap items-center gap-2">
            <label
              title="Fallback check every 45s if instant Live Search is unavailable"
              className={`poe-inset inline-flex h-[34px] cursor-pointer items-center gap-1.5 border px-2.5 text-[11px] font-medium transition-colors select-none ${
                pollFallbackEnabled
                  ? "border-[#6E5D42] bg-[#292217] text-[#DFC38E]"
                  : "border-[#2A251F] bg-[#141210] text-[#857C6E] hover:text-[#C5BCB0]"
              }`}
            >
              <input
                type="checkbox"
                checked={pollFallbackEnabled}
                onChange={(e) => {
                  const next = e.target.checked;
                  if (activeQueryId) {
                    void togglePollFallback(activeQueryId, next, false);
                  } else {
                    setMeta({ pollFallbackEnabled: next });
                  }
                }}
                className="poe-check shrink-0"
              />
              <span>Auto-Check (45s)</span>
            </label>

            {activeIsRunning && activeQueryId ? (
              <PoeButton
                onClick={() => void stopLive(activeQueryId)}
                className="h-[34px]"
              >
                <Square className="h-3.5 w-3.5" />
                <span>Stop Live Search</span>
              </PoeButton>
            ) : (
              <PoeButton
                variant="bronze"
                onClick={() => void startLiveForActive(league)}
                className="h-[34px]"
              >
                <Radio className="h-3.5 w-3.5" />
                <span>
                  {!activeQueryId || dirty
                    ? pollFallbackEnabled
                      ? "Save & Auto-Check"
                      : "Save & Start Live"
                    : pollFallbackEnabled
                      ? "Start Auto-Check"
                      : "Start Live Search"}
                </span>
              </PoeButton>
            )}

            <PoeButton
              onClick={() => {
                const url = buildComplexQueryTradeUrl(doc, league, sourceLocale, searchResult);
                void openTradeUrlExternal(url);
              }}
              className="h-[34px]"
            >
              <ExternalLink className="h-3.5 w-3.5 text-[#A48B62]" />
              <span>Trade Site</span>
            </PoeButton>
          </div>
        </PoePanel>

        {/* Auto-Relax Diff Preview Strip (human-readable stat labels) */}
        {lastRelaxResult && (
          <div className="poe-inset flex shrink-0 flex-wrap items-center gap-2 border border-[#294D33]/70 bg-[#142218] px-3.5 py-2 text-[11.5px]">
            <span className="font-semibold text-[#74DF84]">
              Auto-Relax (-{lastRelaxResult.relaxPct}%):
            </span>
            {lastRelaxResult.changes.length === 0 ? (
              <span className="text-[#C5BCB0]">
                No relaxable numeric minimums were active on this query.
              </span>
            ) : (
              <div className="flex flex-wrap items-center gap-1.5 tabular-nums">
                {lastRelaxResult.changes.slice(0, 8).map((c) => {
                  let readableLabel = c.label.replace(
                    /\b([a-z]+\.(?:stat|pseudo)_[a-z0-9_|]+)\b/gi,
                    (statId) => statById[statId]?.text.replace(/\n/g, " / ") ?? statId,
                  );
                  if (catalog?.filters) {
                    const m = readableLabel.match(/^([a-z0-9_]+)\s*\((min|max)\)$/i);
                    if (m) {
                      const fieldKey = m[1];
                      for (const grp of catalog.filters) {
                        const field = grp.filters.find((f) => f.id === fieldKey);
                        if (field?.text) {
                          readableLabel = `${field.text} (${m[2]})`;
                          break;
                        }
                      }
                    }
                  }
                  return (
                    <PoePlate
                      tone="gem"
                      key={c.path}
                    >
                      {readableLabel}: <span className="text-[#857C6E]">{c.before}</span> →{" "}
                      <strong className="text-[#74DF84]">{c.after}</strong>
                    </PoePlate>
                  );
                })}
                {lastRelaxResult.changes.length > 8 && (
                  <span className="text-[11px] text-[#857C6E]">
                    +{lastRelaxResult.changes.length - 8} more
                  </span>
                )}
              </div>
            )}
          </div>
        )}

        {/* Live Search Status / Auth / Cloudflare Callout Banner */}
        {(liveError ||
          (activeLiveState &&
            ["auth_required", "cloudflare_blocked", "rate_limited", "error"].includes(
              activeLiveState.status,
            ))) && (
          <div className="poe-inset flex flex-wrap items-center justify-between gap-3 border border-[#6E2A2A] bg-[#241313] px-4 py-2.5 text-[12px] text-[#F0A4A4]">
            <div className="flex items-start gap-2">
              <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-[#E05A5A]" />
              <div>
                <div className="font-semibold text-[#EDE5D5]">
                  {activeLiveState
                    ? formatLiveStatusLabel(activeLiveState.status, activeLiveState.statusCodeLabel)
                    : "Live Search Error"}
                </div>
                <p className="text-[11.5px] text-[#E6B8B8]">
                  {liveError ?? activeLiveState?.message}
                </p>
              </div>
            </div>
            <div className="flex items-center gap-2">
              {(activeLiveState?.status === "auth_required" ||
                activeLiveState?.status === "cloudflare_blocked") && (
                <>
                  <PoeButton
                    size="xs"
                    onClick={() => setActiveRoute("settings")}
                  >
                    <Settings className="h-3 w-3" />
                    <span>Refresh GGG Session</span>
                  </PoeButton>
                  {activeQueryId && !pollFallbackEnabled && (
                    <PoeButton
                      size="xs"
                      onClick={() => void togglePollFallback(activeQueryId, true, true)}
                    >
                      <Radio className="h-3 w-3" />
                      <span>Use Auto-Check (45s)</span>
                    </PoeButton>
                  )}
                </>
              )}
              {liveError && (
                <PoeButton
                  size="xs"
                  onClick={clearLiveError}
                  className="poe-icon-action"
                >
                  <X className="h-3.5 w-3.5" />
                </PoeButton>
              )}
            </div>
          </div>
        )}

        {/* Search Error / Weighted Sum Auth Hint Banner */}
        {searchError && (
          <div className="poe-inset flex items-start gap-2 border border-[#593E20] bg-[#241A10] px-4 py-2.5 text-[12px] text-[#D99B38]">
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
            <span>{searchError}</span>
          </div>
        )}

        {searchResult?.requiresAuthHint && searchResult.warning && (
          <div className="poe-inset flex flex-wrap items-center justify-between gap-3 border border-[#593E20] bg-[#241A10] px-4 py-2.5 text-[12px] text-[#DFC38E]">
            <div className="flex items-start gap-2">
              <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-[#D99B38]" />
              <span>{searchResult.warning}</span>
            </div>
            <PoeButton
              variant="bronze"
              onClick={() => setActiveRoute("settings")}
            >
              <Settings className="h-3.5 w-3.5" />
              <span>Connect GGG Account</span>
            </PoeButton>
          </div>
        )}

        {/* Results Table or Clean Pre-Search State */}
        <div ref={resultsRef} className="shrink-0">
          {searchResult && !searchResult.requiresAuthHint ? (
            <QueryResultsTable
              compare={upgradeComparisonEnabled}
              result={searchResult}
              autoRelaxPct={autoRelaxPct}
              onTriggerAutoRelax={() => void applyAutoRelax(league, true)}
            />
          ) : (
            <div className="poe-inset flex flex-col items-center justify-center border border-[#2A251F] bg-[#161412] px-6 py-8 text-center">
              <Search className="mb-2 h-6 w-6 text-[#6E5D42]" />
              <p className="font-display text-[15px] font-semibold text-[#EDE5D5]">
                Ready to Search Path of Exile 2 Trade
              </p>
              <p className="mt-1 max-w-[460px] text-[12px] leading-relaxed text-[#857C6E]">
                Configure item filters and stat groups above, then click{" "}
                <strong className="text-[#C5BCB0]">Run Search</strong> to fetch live listings or{" "}
                <strong className="text-[#C5BCB0]">Save &amp; Start Live</strong> to stream
                real-time alerts to your Right Dock and in-game HUD.
              </p>
            </div>
          )}
        </div>
        </div>
      </div>

      {/* Raw JSON Import / Export Modal */}
      <RawJsonModal
        open={jsonModalOpen}
        initialJson={jsonModalDraft}
        queryName={queryName}
        onImport={(raw) => loadFromTradeJson(raw)}
        onClose={() => setJsonModalOpen(false)}
      />
    </div>
  );
}
