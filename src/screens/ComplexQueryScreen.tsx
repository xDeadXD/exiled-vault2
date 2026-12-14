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
  Layers,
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
import { OrnateFrame } from "@/components/ornaments/OrnateFrame";
import { FilterAccordions } from "@/components/query/FilterAccordions";
import { ItemTypeCombobox } from "@/components/query/ItemTypeCombobox";
import { QueryResultsTable } from "@/components/query/QueryResultsTable";
import { RawJsonModal } from "@/components/query/RawJsonModal";
import { StatGroupEditor } from "@/components/query/StatGroupEditor";
import { SelectField } from "@/components/ui/SelectField";
import { MAX_ACTIVE_LIVE_SEARCHES } from "@/lib/complexQuery";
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

function statusPillClass(status?: LiveSearchStatusCode): string {
  switch (status) {
    case "connected":
      return "border-[#294D33] bg-[#1A3020] text-[#74DF84]";
    case "polling":
      return "border-[#594722] bg-[#261E10] text-[#DFC38E]";
    case "connecting":
    case "reconnecting":
      return "border-[#593E20] bg-[#241A10] text-[#D99B38]";
    case "auth_required":
    case "cloudflare_blocked":
    case "rate_limited":
    case "error":
      return "border-[#6E2A2A] bg-[#2B1414] text-[#F0A4A4]";
    default:
      return "border-[#2A251F] bg-[#1F1C18] text-[#857C6E]";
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
  const league = useAppStore((s) => s.settings.league);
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

  const firstWeightGroupIndex = useMemo(
    () =>
      doc.stats.findIndex(
        (g) =>
          !g.disabled &&
          (g.type === "weight" || g.type === "weight2") &&
          g.filters.some((f) => !f.disabled && f.id.trim().length > 0),
      ),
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
    if (firstWeightGroupIndex >= 0) {
      opts.splice(1, 0, {
        value: `statgroup.${firstWeightGroupIndex}:desc`,
        label: `Sort: Weighted Sum #${firstWeightGroupIndex + 1} (High)`,
      });
    }
    return opts;
  }, [firstWeightGroupIndex]);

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
        className={`group flex items-center justify-between gap-1.5 rounded-[3px] border px-2 py-1.5 text-[11.5px] transition-colors ${
          selected
            ? "border-[#6E5D42] bg-[#2B241B] text-[#EDE5D5]"
            : "border-transparent bg-[#161412]/70 text-[#C5BCB0] hover:border-[#2A251F] hover:bg-[#1F1C18]"
        }`}
      >
        <button
          type="button"
          onClick={() => void selectSavedQuery(q.id)}
          className="flex min-w-0 flex-1 items-center gap-2 text-left"
        >
          <span
            title={
              st
                ? `${formatLiveStatusLabel(st.status, st.statusCodeLabel)}${st.message ? `: ${st.message}` : ""}`
                : "Idle"
            }
            className={`h-2 w-2 shrink-0 rounded-full ${statusDotClass(st?.status)}`}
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
          <button
            type="button"
            title={running ? "Stop Live Search" : "Start Live Search"}
            onClick={() => void toggleLiveForSaved(q.id)}
            className={`rounded p-1 transition-colors ${
              running
                ? "text-[#74DF84] hover:bg-[#2C1717] hover:text-[#E05A5A]"
                : "text-[#A48B62] hover:bg-[#2A241C] hover:text-[#EDE5D5]"
            }`}
          >
            {running ? <Square className="h-3 w-3" /> : <Radio className="h-3 w-3" />}
          </button>
          <button
            type="button"
            title="Duplicate query"
            onClick={() => void duplicateQuery(q.id)}
            className="rounded p-1 text-[#857C6E] hover:bg-[#24201B] hover:text-[#EDE5D5]"
          >
            <Copy className="h-3 w-3" />
          </button>
          <button
            type="button"
            title="Delete query"
            onClick={() => void deleteQuery(q.id)}
            className="rounded p-1 text-[#857C6E] hover:bg-[#2C1717] hover:text-[#E05A5A]"
          >
            <Trash2 className="h-3 w-3" />
          </button>
        </div>
      </div>
    );
  };

  const zeroResultHighlight = Boolean(
    searchResult && !searchResult.requiresAuthHint && searchResult.totalMatches === 0,
  );

  return (
    <div className="flex h-full overflow-hidden">
      {/* Left Saved Queries & Folders Sidebar */}
      <aside className="flex h-full w-[252px] shrink-0 flex-col border-r border-[#2A251F] bg-[#12100E] p-3">
        <div className="flex items-center justify-between gap-1.5 pb-2">
          <div className="flex items-center gap-1.5">
            <span className="text-[10.5px] font-semibold tracking-[0.12em] text-[#857C6E] uppercase">
              Saved Queries
            </span>
            <span
              className={`rounded-[2px] border px-1.5 py-0.2 text-[9.5px] font-semibold tabular-nums ${
                activeLiveCount > 0
                  ? "border-[#294D33] bg-[#1A3020] text-[#74DF84]"
                  : "border-[#2A251F] bg-[#161412] text-[#857C6E]"
              }`}
            >
              {activeLiveCount}/{MAX_ACTIVE_LIVE_SEARCHES} Live
            </span>
          </div>

          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={() => setNewFolderOpen((v) => !v)}
              title="New folder"
              className="flex h-6 w-6 items-center justify-center rounded-[3px] border border-[#2A251F] bg-[#1F1C18] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
            >
              <FolderPlus className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              onClick={() => startNewDraft(folderId)}
              title="New blank query"
              className="flex h-6 w-6 items-center justify-center rounded-[3px] border border-[#2A251F] bg-[#1F1C18] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
            >
              <Plus className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        {/* Quick Sidebar Controls (Import JSON + Manual 1-Click Resume Live) */}
        <div className="mb-2.5 flex flex-col gap-1.5">
          <button
            type="button"
            onClick={() => void handleOpenJsonModal()}
            className="inline-flex w-full items-center justify-center gap-1.5 rounded-[3px] border border-[#2A251F] bg-[#161412] px-2.5 py-1.5 text-[11px] font-medium text-[#C5BCB0] transition-colors hover:border-[#6E5D42] hover:text-[#EDE5D5]"
          >
            <Code2 className="h-3.5 w-3.5 text-[#A48B62]" />
            <span>Import / Export Raw JSON</span>
          </button>

          {resumableSavedCount > 0 && (
            <button
              type="button"
              onClick={() => void resumeEnabledLive(league)}
              title="Resume saved queries marked Live Enabled (never auto-starts silently on boot)"
              className="inline-flex w-full items-center justify-center gap-1.5 rounded-[3px] border border-[#294D33] bg-[#1A3020]/85 px-2.5 py-1.5 text-[11px] font-semibold text-[#74DF84] transition-colors hover:bg-[#223E2A]"
            >
              <Play className="h-3 w-3" />
              <span>Resume Live ({resumableSavedCount})</span>
            </button>
          )}
        </div>

        {/* Inline New Folder Creator */}
        {newFolderOpen && (
          <div className="mb-2.5 flex items-center gap-1 rounded-[3px] border border-[#6E5D42]/70 bg-[#161412] p-1.5">
            <input
              type="text"
              autoFocus
              value={newFolderName}
              onChange={(e) => setNewFolderName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void handleCreateFolder();
                if (e.key === "Escape") setNewFolderOpen(false);
              }}
              placeholder="Folder name..."
              className="h-[26px] min-w-0 flex-1 rounded-[2px] border border-[#2A251F] bg-[#110F0D] px-2 text-[11.5px] text-[#EDE5D5] placeholder-[#857C6E] focus:border-[#6E5D42] focus:outline-none"
            />
            <button
              type="button"
              onClick={() => void handleCreateFolder()}
              className="flex h-[26px] w-[26px] shrink-0 items-center justify-center rounded-[2px] bg-[#3E362A] text-[#EDE5D5] hover:bg-[#4D4233]"
            >
              <Check className="h-3.5 w-3.5" />
            </button>
          </div>
        )}

        {sidebarError && (
          <div className="mb-2 rounded-[3px] border border-[#6E2A2A] bg-[#2B1414] px-2 py-1.5 text-[11px] text-[#F0A4A4]">
            {sidebarError}
          </div>
        )}

        {/* Folders & Saved Query Tree */}
        <div className="flex flex-1 flex-col gap-2 overflow-y-auto pr-0.5">
          {folders.length === 0 && savedQueries.length === 0 ? (
            <div className="flex flex-1 flex-col items-center justify-center rounded-[4px] border border-dashed border-[#2A251F] bg-[#161412]/70 px-3 py-6 text-center">
              <Folder className="mb-2 h-6 w-6 text-[#4A4033]" />
              <p className="text-[12px] font-medium text-[#C5BCB0]">No saved queries yet</p>
              <p className="mt-1 text-[11px] leading-relaxed text-[#857C6E]">
                Compose a PoE 2 search or import Trade JSON, then click Save to organize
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
                    className="rounded-[4px] border border-[#221E19] bg-[#141210]"
                  >
                    <div className="group flex items-center justify-between gap-1 px-2 py-1.5">
                      {isRenaming ? (
                        <input
                          type="text"
                          autoFocus
                          value={renameDraft}
                          onChange={(e) => setRenameDraft(e.target.value)}
                          onBlur={() => void handleCommitRename(folder.id)}
                          onKeyDown={(e) => {
                            if (e.key === "Enter") void handleCommitRename(folder.id);
                            if (e.key === "Escape") setRenamingFolderId(null);
                          }}
                          className="h-[22px] min-w-0 flex-1 rounded-[2px] border border-[#6E5D42] bg-[#110F0D] px-1.5 text-[11px] text-[#EDE5D5] focus:outline-none"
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
                          className="flex min-w-0 flex-1 items-center gap-1.5 text-left text-[11.5px] font-semibold text-[#DFC38E]"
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
                          <button
                            type="button"
                            title="Rename folder"
                            onClick={() => {
                              setRenamingFolderId(folder.id);
                              setRenameDraft(folder.name);
                            }}
                            className="rounded p-0.5 text-[#857C6E] hover:text-[#EDE5D5]"
                          >
                            <Pencil className="h-2.5 w-2.5" />
                          </button>
                          <button
                            type="button"
                            title="Delete folder (keeps queries)"
                            onClick={() => void deleteFolder(folder.id)}
                            className="rounded p-0.5 text-[#857C6E] hover:text-[#E05A5A]"
                          >
                            <Trash2 className="h-2.5 w-2.5" />
                          </button>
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
        <OrnateFrame
          className="shrink-0"
          innerClassName="flex flex-wrap items-center justify-between gap-3 px-5 py-3"
        >
          <div className="flex min-w-0 items-center gap-3">
            <Layers className="h-5 w-5 shrink-0 text-[#A48B62]" />
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <h1 className="font-display text-[22px] font-semibold leading-tight text-[#EDE5D5]">
                  Complex Query Builder
                </h1>
                <span
                  className={`inline-flex items-center gap-1.5 rounded-[3px] border px-2 py-0.5 text-[10.5px] font-semibold ${statusPillClass(
                    activeLiveState?.status,
                  )}`}
                >
                  <span
                    className={`h-1.5 w-1.5 rounded-full ${statusDotClass(activeLiveState?.status)}`}
                  />
                  <span>
                    {activeLiveState
                      ? formatLiveStatusLabel(activeLiveState.status, activeLiveState.statusCodeLabel)
                      : "Idle"}
                  </span>
                </span>
              </div>
              <p className="text-[11.5px] text-[#857C6E]">
                PoE 2 Trade · {league}
                {catalog
                  ? ` · ${catalog.status.filterGroupCount ?? catalog.filters.length} filter groups · ${catalog.stats.length.toLocaleString("en-US")} modifiers`
                  : ""}
              </p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={() => setMeta({ soundEnabled: !soundEnabled })}
              title={soundEnabled ? "Alert chime enabled for this query" : "Alert chime muted for this query"}
              className={`inline-flex h-[30px] items-center gap-1.5 rounded-[3px] border px-2.5 text-[11px] font-medium transition-colors ${
                soundEnabled
                  ? "border-[#4A4033] bg-[#1F1C18] text-[#EDE5D5]"
                  : "border-[#2A251F] bg-[#141210] text-[#857C6E]"
              }`}
            >
              {soundEnabled ? (
                <Volume2 className="h-3.5 w-3.5 text-[#C2A677]" />
              ) : (
                <VolumeX className="h-3.5 w-3.5" />
              )}
              <span>Chime</span>
            </button>

            <button
              type="button"
              onClick={() => void handleSave(false)}
              className="inline-flex h-[30px] items-center gap-1.5 rounded-[3px] border border-[#6E5D42] bg-[#3E362A]/80 px-3 text-[11.5px] font-semibold text-[#EDE5D5] transition-colors hover:bg-[#4D4233]"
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
            </button>

            <button
              type="button"
              onClick={() => void handleOpenJsonModal()}
              className="inline-flex h-[30px] items-center gap-1.5 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-2.5 text-[11.5px] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
            >
              <Code2 className="h-3.5 w-3.5 text-[#A48B62]" />
              <span>Raw JSON</span>
            </button>

            {!rightDockOpen && (
              <button
                type="button"
                onClick={toggleRightDock}
                className="inline-flex h-[30px] items-center gap-1.5 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-2.5 text-[11.5px] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
              >
                <Radio className="h-3.5 w-3.5 text-[#D99B38]" />
                <span>Live Alerts Dock</span>
              </button>
            )}
          </div>
        </OrnateFrame>

        {/* Handoff Banner (from Price Check Popup / History) */}
        {handoffNotice && (
          <div className="flex items-center justify-between gap-2 rounded-[4px] border border-[#6E5D42]/80 bg-[#241E16] px-3.5 py-2 text-[11.5px] text-[#DFC38E]">
            <div className="flex items-center gap-2">
              <Sparkles className="h-3.5 w-3.5 shrink-0 text-[#DFC38E]" />
              <span>{handoffNotice}</span>
            </div>
            <button
              type="button"
              onClick={clearHandoffNotice}
              className="rounded p-0.5 text-[#A48B62] hover:text-[#EDE5D5]"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        )}

        {/* Catalog Sync Loading / Error Banner */}
        {catalogLoading && !catalog && (
          <div className="flex items-center gap-2 rounded-[4px] border border-[#2A251F] bg-[#161412] px-3.5 py-2 text-[12px] text-[#C5BCB0]">
            <Loader2 className="h-3.5 w-3.5 animate-spin text-[#C2A677]" />
            <span>Syncing PoE 2 trade filters, items, and modifiers…</span>
          </div>
        )}

        {catalogError && (
          <div className="flex items-center justify-between gap-2 rounded-[4px] border border-[#593E20] bg-[#241A10] px-3.5 py-2 text-[12px] text-[#D99B38]">
            <span>Failed to sync live PoE 2 catalog: {catalogError}</span>
            <button
              type="button"
              onClick={() => void loadCatalog(true)}
              className="inline-flex items-center gap-1 rounded-[3px] border border-[#6E5D42] bg-[#2E2417] px-2.5 py-1 text-[11px] font-medium text-[#EDE5D5]"
            >
              <RefreshCw className="h-3 w-3" />
              <span>Retry</span>
            </button>
          </div>
        )}

        {/* Primary Query Identity + Base Item / Category / Status / Rarity Bar */}
        <section className="grid shrink-0 grid-cols-1 gap-3 rounded-[4px] border border-[#2A251F] bg-[#161412] p-3.5 md:grid-cols-12">
          <label className="flex flex-col gap-1 md:col-span-3">
            <span className="text-[11px] font-medium text-[#857C6E]">Query Name</span>
            <input
              type="text"
              value={queryName}
              onChange={(e) => setMeta({ queryName: e.target.value })}
              className="h-[34px] rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2.5 text-[12.5px] text-[#EDE5D5] focus:border-[#6E5D42] focus:outline-none"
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
              onSelect={({ name, typeName }) => setQueryTopLevel({ name, typeName })}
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
        </section>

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
        />

        {/* Action Bar (Run Search, Auto-Relax, Live Search, Polite Poll Fallback, Open on Trade) */}
        <section className="flex shrink-0 flex-wrap items-center justify-between gap-2.5 rounded-[4px] border border-[#2A251F] bg-[#161412] px-4 py-3">
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              disabled={searching}
              onClick={() => void runSearch(league)}
              className="inline-flex h-[34px] items-center gap-2 rounded-[3px] border border-[#6E5D42] bg-[#3E362A] px-4 text-[12.5px] font-semibold text-[#EDE5D5] transition-colors hover:bg-[#4E4333] disabled:opacity-50"
            >
              {searching ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin text-[#DFC38E]" />
              ) : (
                <Search className="h-3.5 w-3.5 text-[#DFC38E]" />
              )}
              <span>{searching ? "Searching PoE 2 Trade…" : "Run Search"}</span>
            </button>

            {/* Auto-Relax Controls */}
            <div className="flex items-center overflow-hidden rounded-[3px] border border-[#2A251F]">
              <button
                type="button"
                disabled={searching}
                onClick={() => void applyAutoRelax(league, true)}
                title="Loosen all numeric minimums (stat rolls, DPS, defenses, weighted sum min) and re-run search"
                className={`inline-flex h-[34px] items-center gap-1.5 px-3 text-[12px] font-medium transition-colors disabled:opacity-50 ${
                  zeroResultHighlight
                    ? "bg-[#1A3020] text-[#74DF84] ring-1 ring-inset ring-[#294D33] hover:bg-[#223F2A]"
                    : "bg-[#1F1C18] text-[#C5BCB0] hover:bg-[#2A251E] hover:text-[#EDE5D5]"
                }`}
              >
                <Sparkles className="h-3.5 w-3.5 text-[#C2A677]" />
                <span>Auto-Relax (-{autoRelaxPct}%)</span>
              </button>
              <SelectField
                ariaLabel="Auto-relax step percentage"
                compact
                value={String(autoRelaxPct)}
                onChange={(v) => setMeta({ autoRelaxPct: Number(v) || 10 })}
                wrapperClassName="w-[74px]"
                buttonClassName="h-[34px] rounded-none border-0 border-l border-[#2A251F] bg-[#141210] tabular-nums"
                options={[
                  { value: "5", label: "5%" },
                  { value: "10", label: "10%" },
                  { value: "15", label: "15%" },
                  { value: "20", label: "20%" },
                ]}
              />
            </div>

            {docBeforeRelax && (
              <button
                type="button"
                onClick={undoAutoRelax}
                className="inline-flex h-[34px] items-center gap-1 rounded-[3px] border border-[#2A251F] bg-[#141210] px-2.5 text-[11.5px] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
              >
                <RotateCcw className="h-3.5 w-3.5" />
                <span>Undo Relax</span>
              </button>
            )}
          </div>

          {/* Right: Live Search & Opt-In Polite Polling Fallback */}
          <div className="flex flex-wrap items-center gap-2">
            <label
              title="Fallback check every 45s if instant Live Search is unavailable"
              className={`inline-flex h-[34px] cursor-pointer items-center gap-1.5 rounded-[3px] border px-2.5 text-[11px] font-medium transition-colors select-none ${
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
                className="h-3.5 w-3.5 accent-[#A48B62]"
              />
              <span>Auto-Check (45s)</span>
            </label>

            {activeIsRunning && activeQueryId ? (
              <button
                type="button"
                onClick={() => void stopLive(activeQueryId)}
                className="inline-flex h-[34px] items-center gap-1.5 rounded-[3px] border border-[#6E2A2A] bg-[#2B1414] px-3.5 text-[12px] font-semibold text-[#F0A4A4] hover:bg-[#3A1A1A]"
              >
                <Square className="h-3.5 w-3.5" />
                <span>Stop Live Search</span>
              </button>
            ) : (
              <button
                type="button"
                onClick={() => void startLiveForActive(league)}
                className="inline-flex h-[34px] items-center gap-1.5 rounded-[3px] border border-[#294D33] bg-[#1A3020] px-3.5 text-[12px] font-semibold text-[#74DF84] transition-colors hover:bg-[#23402B]"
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
              </button>
            )}

            {searchResult?.tradeUrl && (
              <button
                type="button"
                onClick={() => void openTradeUrlExternal(searchResult.tradeUrl)}
                className="inline-flex h-[34px] items-center gap-1.5 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 text-[11.5px] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
              >
                <ExternalLink className="h-3.5 w-3.5 text-[#A48B62]" />
                <span>Trade Site</span>
              </button>
            )}
          </div>
        </section>

        {/* Auto-Relax Diff Preview Strip (human-readable stat labels) */}
        {lastRelaxResult && (
          <div className="flex shrink-0 flex-wrap items-center gap-2 rounded-[4px] border border-[#294D33]/70 bg-[#142218] px-3.5 py-2 text-[11.5px]">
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
                    <span
                      key={c.path}
                      className="rounded-[2px] border border-[#294D33] bg-[#101C14] px-2 py-0.5 text-[11px] text-[#C5BCB0]"
                    >
                      {readableLabel}: <span className="text-[#857C6E]">{c.before}</span> →{" "}
                      <strong className="text-[#74DF84]">{c.after}</strong>
                    </span>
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
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-[4px] border border-[#6E2A2A] bg-[#241313] px-4 py-2.5 text-[12px] text-[#F0A4A4]">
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
                  <button
                    type="button"
                    onClick={() => setActiveRoute("settings")}
                    className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#6E5D42] bg-[#3E362A] px-2.5 py-1 text-[11px] font-semibold text-[#EDE5D5] hover:bg-[#4E4333]"
                  >
                    <Settings className="h-3 w-3" />
                    <span>Refresh GGG Session</span>
                  </button>
                  {activeQueryId && !pollFallbackEnabled && (
                    <button
                      type="button"
                      onClick={() => void togglePollFallback(activeQueryId, true, true)}
                      className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#594722] bg-[#261E10] px-2.5 py-1 text-[11px] font-semibold text-[#DFC38E] hover:bg-[#352A17]"
                    >
                      <Radio className="h-3 w-3" />
                      <span>Use Auto-Check (45s)</span>
                    </button>
                  )}
                </>
              )}
              {liveError && (
                <button
                  type="button"
                  onClick={clearLiveError}
                  className="rounded p-1 text-[#C5BCB0] hover:text-[#EDE5D5]"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              )}
            </div>
          </div>
        )}

        {/* Search Error / Weighted Sum Auth Hint Banner */}
        {searchError && (
          <div className="flex items-start gap-2 rounded-[4px] border border-[#593E20] bg-[#241A10] px-4 py-2.5 text-[12px] text-[#D99B38]">
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
            <span>{searchError}</span>
          </div>
        )}

        {searchResult?.requiresAuthHint && searchResult.warning && (
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-[4px] border border-[#593E20] bg-[#241A10] px-4 py-2.5 text-[12px] text-[#DFC38E]">
            <div className="flex items-start gap-2">
              <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-[#D99B38]" />
              <span>{searchResult.warning}</span>
            </div>
            <button
              type="button"
              onClick={() => setActiveRoute("settings")}
              className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#6E5D42] bg-[#3E362A] px-3 py-1 text-[11.5px] font-semibold text-[#EDE5D5] hover:bg-[#4D4233]"
            >
              <Settings className="h-3.5 w-3.5" />
              <span>Connect GGG Account</span>
            </button>
          </div>
        )}

        {/* Results Table or Clean Pre-Search State */}
        <div ref={resultsRef} className="shrink-0">
          {searchResult && !searchResult.requiresAuthHint ? (
            <QueryResultsTable
              result={searchResult}
              autoRelaxPct={autoRelaxPct}
              onTriggerAutoRelax={() => void applyAutoRelax(league, true)}
            />
          ) : (
            <div className="flex flex-col items-center justify-center rounded-[4px] border border-[#2A251F] bg-[#161412] px-6 py-8 text-center">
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
