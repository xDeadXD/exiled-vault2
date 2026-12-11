import { useEffect, useRef, useState } from "react";
import {
  Check,
  ChevronDown,
  ChevronUp,
  Download,
  Pencil,
  Radio,
  RotateCcw,
  Share2,
  Trash2,
} from "lucide-react";
import { OrnateFrame } from "@/components/ornaments/OrnateFrame";
import { AssetImage } from "@/components/ui/AssetImage";
import { GainBadge } from "@/components/ui/GainBadge";
import { SelectField } from "@/components/ui/SelectField";
import { POE2_WORLDMAP_ASSETS } from "@/lib/assets";
import { resolveActMapBackgroundUrl } from "@/lib/classArt";
import { useAppStore } from "@/store/useAppStore";
import { useCampaignStore } from "@/store/useCampaignStore";
import type { CampaignZone, RewardCategory } from "@/types/app";

const LANDMARK_ASSET_MAP: Record<NonNullable<CampaignZone["landmarkIcon"]>, string> = {
  treeOfSouls: POE2_WORLDMAP_ASSETS.treeOfSouls,
  renlyForge: POE2_WORLDMAP_ASSETS.renlyForge,
  ritual: POE2_WORLDMAP_ASSETS.ritual,
  unaLute: POE2_WORLDMAP_ASSETS.unaLute,
};

const PERMANENT_UPGRADE_CATS = new Set<string>([
  "passive",
  "spirit",
  "resistance",
  "stat",
  "charm",
  "ascendancy",
]);

const MAP_VIEW_X = 8;
const MAP_VIEW_Y = 36;
const MAP_VIEW_W = 958;
const MAP_VIEW_H = 312;

const REWARD_FILTERS: { id: "all" | RewardCategory; label: string }[] = [
  { id: "all", label: "ALL REWARD TYPES" },
  { id: "passive", label: "PASSIVE POINTS" },
  { id: "spirit", label: "SPIRIT" },
  { id: "resistance", label: "RESISTANCES" },
  { id: "charm", label: "CHARM SLOT" },
  { id: "ascendancy", label: "ASCENDANCY" },
  { id: "stat", label: "LIFE / MANA / STATS" },
  { id: "gem", label: "GEMS" },
  { id: "rune", label: "RUNES" },
];

export function CampaignGuideScreen() {
  const settings = useAppStore((s) => s.settings);
  const updateSettings = useAppStore((s) => s.updateSettings);

  const campState = useCampaignStore((s) => s.state);
  const error = useCampaignStore((s) => s.error);
  const campaignOnly = useCampaignStore((s) => s.campaignOnly);
  const permanentUpgradesOnly = useCampaignStore((s) => s.permanentUpgradesOnly);
  const hideOptional = useCampaignStore((s) => s.hideOptional);
  const rewardFilter = useCampaignStore((s) => s.rewardFilter);

  const hydrate = useCampaignStore((s) => s.hydrate);
  const selectRoute = useCampaignStore((s) => s.selectRoute);
  const selectAct = useCampaignStore((s) => s.selectAct);
  const selectZone = useCampaignStore((s) => s.selectZone);
  const toggleStep = useCampaignStore((s) => s.toggleStep);
  const resetProgress = useCampaignStore((s) => s.resetProgress);
  const importRoute = useCampaignStore((s) => s.importRoute);
  const deleteRoute = useCampaignStore((s) => s.deleteRoute);
  const setCampaignOnly = useCampaignStore((s) => s.setCampaignOnly);
  const setPermanentUpgradesOnly = useCampaignStore((s) => s.setPermanentUpgradesOnly);
  const setHideOptional = useCampaignStore((s) => s.setHideOptional);
  const setRewardFilter = useCampaignStore((s) => s.setRewardFilter);
  const clearError = useCampaignStore((s) => s.clearError);

  const [prefsOpen, setPrefsOpen] = useState(false);
  const [editingNote, setEditingNote] = useState(false);
  const [zoneNotes, setZoneNotes] = useState<Record<string, string>>({});
  const [toast, setToast] = useState<string | null>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    void hydrate(settings.campaignAutoAdvance);
  }, [hydrate, settings.campaignAutoAdvance]);

  const showToast = (msg: string) => {
    setToast(msg);
    setTimeout(() => setToast(null), 2600);
  };

  const campaignData = campState.data;
  const activeAct =
    campaignData.acts.find((a) => a.id === campState.selectedActId) ?? campaignData.acts[0];
  const activeZone: CampaignZone | undefined =
    activeAct?.zones.find((z) => z.id === campState.selectedZoneId) ?? activeAct?.zones[0];

  const zoneById = new Map((activeAct?.zones ?? []).map((z) => [z.id, z]));
  const visitedSet = new Set(campState.visitedZoneIds);

  // Deduplicated undirected connection edges for SVG dashed paths
  const edges: [CampaignZone, CampaignZone][] = [];
  const seenEdges = new Set<string>();
  for (const zone of activeAct?.zones ?? []) {
    for (const targetId of zone.connectedTo) {
      const target = zoneById.get(targetId);
      if (!target) continue;
      const key = [zone.id, target.id].sort().join("--");
      if (!seenEdges.has(key)) {
        seenEdges.add(key);
        edges.push([zone, target]);
      }
    }
  }

  const visibleSteps = (activeZone?.steps ?? []).filter((step) => {
    if (hideOptional && step.optional) return false;
    if (campaignOnly && step.optional && step.rewardCategory === "rune") return false;
    if (permanentUpgradesOnly) {
      const isPerm = Boolean(step.rewardCategory && PERMANENT_UPGRADE_CATS.has(step.rewardCategory));
      if (!isPerm) return false;
    }
    if (rewardFilter !== "all" && step.rewardCategory !== rewardFilter) {
      return false;
    }
    return true;
  });

  const activeRouteMeta = campState.routes.find((r) => r.id === campState.routeId);
  const completedCount = (activeZone?.steps ?? []).filter(
    (st) => campState.completedStepIds[st.id],
  ).length;
  const totalZoneSteps = activeZone?.steps.length ?? 0;

  const handleExportJson = () => {
    const blob = new Blob([JSON.stringify(campaignData, null, 2)], {
      type: "application/json",
    });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `exilevault_${campState.routeId.replace(/[^a-z0-9_-]/gi, "_")}.json`;
    a.click();
    URL.revokeObjectURL(url);
    showToast("Exported campaign route JSON.");
  };

  const handleImportFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    try {
      const text = await file.text();
      const ok = await importRoute(text);
      if (ok) {
        showToast(`Imported & validated route "${file.name}".`);
      }
    } finally {
      e.target.value = "";
    }
  };

  const activeRewardPillLabel =
    REWARD_FILTERS.find((r) => r.id === rewardFilter)?.label ?? "ALL REWARD TYPES";

  return (
    <div className="flex h-full flex-col gap-3.5 overflow-y-auto p-5">
      <input
        ref={fileInputRef}
        type="file"
        accept="application/json,.json"
        className="hidden"
        onChange={(e) => void handleImportFile(e)}
      />

      {/* Full Campaign Workspace inside OrnateFrame matching 05_campaign_guide.png */}
      <OrnateFrame innerClassName="flex flex-col p-5">
        {/* Header Row */}
        <div className="flex flex-wrap items-center justify-between gap-4 border-b border-[#2A251F] pb-4">
          <div>
            <div className="flex flex-wrap items-center gap-2.5">
              <h1 className="font-display text-[25px] font-semibold leading-tight text-[#EDE5D5]">
                Campaign Guide
              </h1>
              <button
                type="button"
                onClick={() =>
                  void updateSettings({
                    campaignAutoAdvance: !settings.campaignAutoAdvance,
                  }).then(() =>
                    showToast(
                      !settings.campaignAutoAdvance
                        ? "Client.txt auto-advance enabled."
                        : "Manual zone mode (auto-advance paused).",
                    ),
                  )
                }
                title="Toggle automatic zone advancement on Client.txt ZoneEntered"
                className={`inline-flex items-center gap-1.5 rounded-[3px] border px-2 py-0.5 text-[10.5px] font-medium transition-colors ${
                  settings.campaignAutoAdvance
                    ? "border-[#294D33] bg-[#1A3020] text-[#74DF84]"
                    : "border-[#362F26] bg-[#1F1C18] text-[#857C6E] hover:text-[#EDE5D5]"
                }`}
              >
                <Radio className="h-3 w-3" />
                <span>
                  {settings.campaignAutoAdvance
                    ? campState.lastAutoAdvancedZone
                      ? `Live: ${campState.lastAutoAdvancedZone}`
                      : "Auto-Advance: On"
                    : "Auto-Advance: Off"}
                </span>
              </button>
              {toast && <GainBadge variant="gain">{toast}</GainBadge>}
            </div>
            <p className="mt-0.5 text-[12.5px] text-[#857C6E]">
              {activeAct?.subtitle || "Synced live to Act Tracker HUD"}
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <SelectField
              ariaLabel="Campaign route preset"
              value={campState.routeId}
              onChange={(val) => void selectRoute(val)}
              wrapperClassName="min-w-[216px]"
              options={campState.routes.map((r) => ({
                value: r.id,
                label: r.isBuiltin ? r.name : `Custom: ${r.name}`,
              }))}
            />

            {activeRouteMeta && !activeRouteMeta.isBuiltin && (
              <button
                type="button"
                onClick={() =>
                  void deleteRoute(activeRouteMeta.id).then(() =>
                    showToast("Deleted custom route."),
                  )
                }
                title="Delete custom route"
                className="flex h-[34px] w-[34px] items-center justify-center rounded-[3px] border border-[#4A2B2B] bg-[#241515] text-[#E08A8A] hover:border-[#7A3A3A]"
              >
                <Trash2 className="h-3.5 w-3.5" />
              </button>
            )}

            <button
              type="button"
              onClick={() => fileInputRef.current?.click()}
              title="Import & validate Campaign Route JSON (saved to app_data_dir/routes/)"
              className="flex h-[34px] w-[34px] items-center justify-center rounded-[3px] border border-[#2A251F] bg-[#1F1C18] text-[#C5BCB0] transition-colors hover:border-[#6E5D42] hover:text-[#EDE5D5]"
            >
              <Download className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              onClick={handleExportJson}
              title="Export Campaign Route JSON"
              className="flex h-[34px] w-[34px] items-center justify-center rounded-[3px] border border-[#2A251F] bg-[#1F1C18] text-[#C5BCB0] transition-colors hover:border-[#6E5D42] hover:text-[#EDE5D5]"
            >
              <Share2 className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              onClick={() =>
                void resetProgress().then(() =>
                  showToast("Reset persisted step checkmarks for this route."),
                )
              }
              title="Reset checkmarks for active route"
              className="flex h-[34px] w-[34px] items-center justify-center rounded-[3px] border border-[#2A251F] bg-[#1F1C18] text-[#857C6E] transition-colors hover:border-[#6E5D42] hover:text-[#EDE5D5]"
            >
              <RotateCcw className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        {error && (
          <div className="mt-3 flex items-center justify-between gap-2 rounded-[3px] border border-[#593E20] bg-[#241A10] px-3 py-2 text-[12px] text-[#D99B38]">
            <span>{error}</span>
            <button type="button" onClick={clearError} className="underline">
              Dismiss
            </button>
          </div>
        )}

        {/* Split Interactive Node Map (left) + Active Zone Checklist (right) */}
        <div className="mt-4 grid grid-cols-1 gap-4 xl:grid-cols-[1.35fr_1fr]">
          {/* Left: Act/Zone Selectors + Interactive SVG Act Node Map */}
          <div className="flex flex-col gap-3">
            <div className="flex items-center gap-2.5">
              <SelectField
                ariaLabel="Select Act"
                value={activeAct?.id ?? ""}
                onChange={(val) => void selectAct(val)}
                wrapperClassName="w-[144px] shrink-0"
                options={campaignData.acts.map((act) => ({
                  value: act.id,
                  label: act.name,
                }))}
              />

              <SelectField
                ariaLabel="Select Zone"
                value={activeZone?.id ?? ""}
                onChange={(val) => void selectZone(val)}
                wrapperClassName="flex-1"
                options={(activeAct?.zones ?? []).map((zone) => ({
                  value: zone.id,
                  label: `${zone.name} (Area Lv. ${zone.areaLevel})`,
                }))}
              />
            </div>

            {/* Interactive Act Map matching 05_campaign_guide.png */}
            <div
              className="flex flex-col overflow-hidden rounded-[4px] border border-[#3E3427] shadow-[inset_0_0_54px_rgba(0,0,0,0.92)]"
              style={{
                background:
                  "radial-gradient(ellipse 82% 78% at 48% 46%, #342B20 0%, #241D16 48%, #16120D 80%, #0E0B09 100%)",
              }}
            >
              <div className="relative h-[360px] w-full overflow-hidden select-none">
                {/* Atmospheric remote poe2db.tw Act background (zero local PoE art files) */}
                <AssetImage
                  src={resolveActMapBackgroundUrl(activeAct?.id)}
                  alt=""
                  loading="eager"
                  className="pointer-events-none absolute inset-0 h-full w-full object-cover object-center opacity-42 saturate-[0.72] contrast-[1.08]"
                />
                <div
                  aria-hidden="true"
                  className="pointer-events-none absolute inset-0"
                  style={{
                    background:
                      "radial-gradient(ellipse 80% 78% at 50% 48%, rgba(16,13,10,0.28) 0%, rgba(12,10,8,0.68) 72%, rgba(8,7,5,0.92) 100%)",
                  }}
                />
                <svg
                  viewBox={`${MAP_VIEW_X} ${MAP_VIEW_Y} ${MAP_VIEW_W} ${MAP_VIEW_H}`}
                  preserveAspectRatio="none"
                  className="pointer-events-none absolute inset-0 h-full w-full"
                  role="img"
                  aria-label={`${activeAct?.name ?? "Act"} interactive zone map`}
                >
                  <defs>
                    <filter id="ev-parchment-grain" x="0%" y="0%" width="100%" height="100%">
                      <feTurbulence
                        type="fractalNoise"
                        baseFrequency="0.032"
                        numOctaves="4"
                        seed="11"
                        result="noise"
                      />
                      <feColorMatrix
                        type="matrix"
                        values="0.22 0 0 0 0.08  0 0.18 0 0 0.06  0 0.12 0 0 0.03  0 0 0 0.28 0"
                        in="noise"
                        result="warmNoise"
                      />
                    </filter>
                    <radialGradient id="ev-map-vignette" cx="50%" cy="50%" r="68%">
                      <stop offset="55%" stopColor="rgba(12,10,8,0)" />
                      <stop offset="100%" stopColor="rgba(8,7,5,0.88)" />
                    </radialGradient>
                  </defs>

                  <rect
                    x={MAP_VIEW_X}
                    y={MAP_VIEW_Y}
                    width={MAP_VIEW_W}
                    height={MAP_VIEW_H}
                    filter="url(#ev-parchment-grain)"
                  />

                  <g fill="#19140E" opacity="0.52">
                    <path d="M 35 160 Q 130 120, 250 152 T 485 110 T 760 142 T 940 90 L 940 44 L 35 44 Z" />
                    <path d="M 35 280 Q 210 245, 375 278 T 710 250 T 940 288 L 940 340 L 35 340 Z" />
                  </g>

                  <g stroke="#5B4D3A" strokeWidth="1.05" fill="none" opacity="0.46">
                    <path d="M 28 280 Q 170 232, 315 262 T 630 222 T 940 252" />
                    <path d="M 40 118 Q 210 152, 385 112 T 735 138 T 945 86" />
                    <path d="M 95 322 Q 345 284, 535 316 T 910 294" />
                    <path d="M 30 68 Q 255 46, 495 72 T 890 52" />
                  </g>

                  <g
                    transform="translate(885, 298)"
                    stroke="#6E5D42"
                    strokeWidth="0.85"
                    fill="none"
                    opacity="0.34"
                  >
                    <circle r="22" strokeDasharray="2 3" />
                    <path d="M 0 -26 L 4 -4 L 26 0 L 4 4 L 0 26 L -4 4 L -26 0 L -4 -4 Z" />
                  </g>

                  <rect
                    x="36"
                    y="54"
                    width="902"
                    height="276"
                    rx="8"
                    fill="none"
                    stroke="#63533D"
                    strokeWidth="1.1"
                    opacity="0.48"
                  />

                  {edges.map(([a, b]) => {
                    const touchesActive = a.id === activeZone?.id || b.id === activeZone?.id;
                    const midX = (a.x + b.x) / 2;
                    const midY = (a.y + b.y) / 2 - 12;
                    return (
                      <path
                        key={`${a.id}-${b.id}`}
                        d={`M ${a.x} ${a.y} Q ${midX} ${midY} ${b.x} ${b.y}`}
                        fill="none"
                        stroke={touchesActive ? "#E6D2AE" : "#9E8D72"}
                        strokeWidth={touchesActive ? "2.4" : "1.65"}
                        strokeDasharray="5.5 5"
                        opacity={touchesActive ? 0.95 : 0.68}
                      />
                    );
                  })}

                  <rect
                    x={MAP_VIEW_X}
                    y={MAP_VIEW_Y}
                    width={MAP_VIEW_W}
                    height={MAP_VIEW_H}
                    fill="url(#ev-map-vignette)"
                  />
                </svg>

                {(activeAct?.zones ?? []).map((zone) => {
                  const isSelected = zone.id === activeZone?.id;
                  const isLiveHere = zone.id === campState.liveZoneId;
                  const isVisited = visitedSet.has(zone.id);
                  const allStepsDone =
                    zone.steps.length > 0 &&
                    zone.steps.every((st) => campState.completedStepIds[st.id]);

                  const leftPct = ((zone.x - MAP_VIEW_X) / MAP_VIEW_W) * 100;
                  const topPct = ((zone.y - MAP_VIEW_Y) / MAP_VIEW_H) * 100;

                  const nodeSprite = zone.isTown
                    ? POE2_WORLDMAP_ASSETS.townNode
                    : zone.hasWaypoint
                      ? POE2_WORLDMAP_ASSETS.waypointActive
                      : POE2_WORLDMAP_ASSETS.areaNode;

                  const bossSprite = zone.isActBoss
                    ? POE2_WORLDMAP_ASSETS.actBossSkull
                    : zone.hasUpgradeBoss
                      ? POE2_WORLDMAP_ASSETS.bossUpgradeSkull
                      : POE2_WORLDMAP_ASSETS.bossSkull;

                  const landmarkUrl = zone.landmarkIcon
                    ? LANDMARK_ASSET_MAP[zone.landmarkIcon]
                    : null;

                  return (
                    <button
                      key={zone.id}
                      type="button"
                      onClick={() => void selectZone(zone.id)}
                      style={{
                        left: `${leftPct.toFixed(2)}%`,
                        top: `${topPct.toFixed(2)}%`,
                      }}
                      className="group absolute -translate-x-1/2 -translate-y-1/2 cursor-pointer focus:outline-none"
                    >
                      {(zone.hasBoss || zone.hasChest || landmarkUrl) && (
                        <span className="pointer-events-none absolute -top-[24px] left-1/2 flex -translate-x-1/2 items-center gap-0.5">
                          {zone.hasBoss && (
                            <AssetImage
                              src={bossSprite}
                              alt="Boss"
                              width={22}
                              height={22}
                              className="h-[22px] w-[22px] object-contain drop-shadow-[0_2px_4px_rgba(0,0,0,0.95)]"
                            />
                          )}
                          {zone.hasChest && (
                            <AssetImage
                              src={POE2_WORLDMAP_ASSETS.chest}
                              alt="Encounter Chest"
                              width={20}
                              height={20}
                              className="h-[20px] w-[20px] object-contain drop-shadow-[0_2px_4px_rgba(0,0,0,0.95)]"
                            />
                          )}
                          {landmarkUrl && (
                            <AssetImage
                              src={landmarkUrl}
                              alt="Landmark"
                              width={20}
                              height={20}
                              className="h-[20px] w-[20px] object-contain drop-shadow-[0_2px_4px_rgba(0,0,0,0.95)]"
                            />
                          )}
                        </span>
                      )}

                      <span
                        className={`relative flex items-center justify-center rounded-full transition-transform group-hover:scale-110 ${
                          isLiveHere
                            ? "h-[36px] w-[36px] ring-2 ring-[#74DF84] shadow-[0_0_20px_rgba(116,223,132,0.7)]"
                            : isSelected
                              ? "h-[36px] w-[36px] ring-2 ring-[#DFC38E]/90 shadow-[0_0_18px_rgba(66,167,242,0.65)]"
                              : isVisited
                                ? "h-[30px] w-[30px] ring-1 ring-[#74DF84]/60"
                                : "h-[30px] w-[30px]"
                        }`}
                      >
                        <AssetImage
                          src={nodeSprite}
                          alt={zone.name}
                          width={isSelected ? 34 : 28}
                          height={isSelected ? 34 : 28}
                          loading="eager"
                          className={`${isSelected ? "h-[34px] w-[34px]" : "h-[28px] w-[28px]"} object-contain drop-shadow-[0_2px_6px_rgba(0,0,0,0.95)]`}
                          fallback={
                            <span
                              className={`block rounded-full border-2 ${
                                zone.hasWaypoint
                                  ? "h-6 w-6 border-[#99825E] bg-[#2B7BB8]"
                                  : "h-5 w-5 border-[#695944] bg-[#141210]"
                              }`}
                            />
                          }
                        />
                        {allStepsDone && (
                          <span className="absolute -top-0.5 -right-0.5 h-2.5 w-2.5 rounded-full border border-[#74DF84] bg-[#1A3020]" />
                        )}
                      </span>

                      <span
                        className={`pointer-events-none absolute top-[calc(100%+3px)] left-1/2 -translate-x-1/2 whitespace-nowrap rounded-[2px] bg-[#0D0B09]/78 px-1.5 py-[1px] font-sans tracking-[0.06em] uppercase ${
                          isSelected
                            ? "text-[10.5px] font-bold text-[#F8EED8]"
                            : "text-[9.5px] font-semibold text-[#D6CCBC]"
                        }`}
                        style={{
                          textShadow: "0 1px 3px #000, 0 0 6px #000",
                        }}
                      >
                        {zone.name}
                      </span>
                    </button>
                  );
                })}
              </div>

              {/* Clean bottom footer legend strip */}
              <div className="flex items-center justify-between border-t border-[#2A251F] bg-[#12100E]/92 px-3 py-1.5 text-[10.5px] text-[#857C6E]">
                <div className="flex items-center gap-3.5">
                  <span className="inline-flex items-center gap-1.5">
                    <AssetImage
                      src={POE2_WORLDMAP_ASSETS.waypointActive}
                      alt=""
                      width={14}
                      height={14}
                      className="h-3.5 w-3.5 object-contain"
                      fallback={<span className="h-2 w-2 rounded-full bg-[#42A7F2]" />}
                    />
                    Waypoint
                  </span>
                  <span className="inline-flex items-center gap-1.5">
                    <AssetImage
                      src={POE2_WORLDMAP_ASSETS.areaNode}
                      alt=""
                      width={14}
                      height={14}
                      className="h-3.5 w-3.5 object-contain"
                      fallback={
                        <span className="h-2 w-2 rounded-full border border-[#8C7653] bg-[#141210]" />
                      }
                    />
                    Side Area
                  </span>
                  <span className="inline-flex items-center gap-1.5">
                    <AssetImage
                      src={POE2_WORLDMAP_ASSETS.bossUpgradeSkull}
                      alt=""
                      width={14}
                      height={14}
                      className="h-3.5 w-3.5 object-contain"
                    />
                    Permanent Upgrade Boss
                  </span>
                </div>
                <span>Click any node to jump manually</span>
              </div>
            </div>
          </div>

          {/* Right: Active Zone Step Checklist matching 05_campaign_guide.png */}
          <div className="flex flex-col rounded-[4px] border border-[#2A251F] bg-[#141210]">
            <div className="flex items-center justify-between border-b border-[#2A251F] bg-[#1C1915] px-4 py-2.5">
              <div className="flex items-center gap-2">
                <h2 className="text-[14px] font-semibold text-[#EDE5D5]">
                  {activeZone?.name ?? "Select a Zone"}
                </h2>
                {activeZone && (
                  <span className="rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-1.5 py-0.5 text-[10.5px] text-[#857C6E] tabular-nums">
                    Lv. {activeZone.areaLevel}
                  </span>
                )}
                {activeZone && activeZone.id === campState.liveZoneId && (
                  <GainBadge variant="gain" className="text-[9.5px]">
                    CURRENT
                  </GainBadge>
                )}
              </div>

              <div className="flex items-center gap-2">
                <span className="text-[11px] text-[#857C6E] tabular-nums">
                  {completedCount}/{totalZoneSteps}
                </span>
                <button
                  type="button"
                  onClick={() => setEditingNote((v) => !v)}
                  title="Add personal zone note"
                  className={`rounded p-1 transition-colors ${
                    editingNote
                      ? "bg-[#3E362A] text-[#EDE5D5]"
                      : "text-[#857C6E] hover:bg-[#24201A] hover:text-[#EDE5D5]"
                  }`}
                >
                  <Pencil className="h-3.5 w-3.5" />
                </button>
              </div>
            </div>

            {editingNote && activeZone && (
              <div className="border-b border-[#2A251F] bg-[#110F0D] px-3.5 py-2.5">
                <input
                  type="text"
                  value={zoneNotes[activeZone.id] ?? ""}
                  onChange={(e) =>
                    setZoneNotes((prev) => ({
                      ...prev,
                      [activeZone.id]: e.target.value,
                    }))
                  }
                  placeholder={`Personal note for ${activeZone.name}...`}
                  className="h-[30px] w-full rounded-[3px] border border-[#2A251F] bg-[#161412] px-2.5 text-[12px] text-[#EDE5D5] placeholder-[#857C6E] focus:border-[#6E5D42] focus:outline-none"
                />
              </div>
            )}

            <div className="flex flex-1 flex-col gap-1.5 p-4">
              {activeZone && zoneNotes[activeZone.id]?.trim() && !editingNote && (
                <div className="mb-2 rounded-[3px] border border-[#4A4033]/60 bg-[#1F1C18] px-3 py-1.5 text-[12px] text-[#D9C7A3]">
                  Note: {zoneNotes[activeZone.id]}
                </div>
              )}

              {visibleSteps.length === 0 ? (
                <p className="py-6 text-center text-[12.5px] text-[#857C6E]">
                  No steps match your current Preferences filter for this zone.
                </p>
              ) : (
                visibleSteps.map((step) => {
                  const done = !!campState.completedStepIds[step.id];
                  const targetZone = step.targetZoneId
                    ? zoneById.get(step.targetZoneId)
                    : undefined;

                  return (
                    <div key={step.id}>
                      {step.sectionDivider && (
                        <div className="my-2.5 flex items-center gap-2.5">
                          <span className="h-px flex-1 bg-[#2A251F]" />
                          <span className="text-[11.5px] italic text-[#857C6E]">
                            {step.sectionDivider}
                          </span>
                          <span className="h-px flex-1 bg-[#2A251F]" />
                        </div>
                      )}

                      <div className="group flex items-start gap-2.5 rounded-[3px] px-1.5 py-1.5 transition-colors hover:bg-[#1C1915]">
                        <button
                          type="button"
                          onClick={() => void toggleStep(step.id)}
                          aria-label={`Toggle step: ${step.text}`}
                          className={`mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded-[3px] border transition-colors ${
                            done
                              ? "border-[#294D33] bg-[#1A3020] text-[#74DF84]"
                              : "border-[#4A4033] bg-[#110F0D] text-transparent hover:border-[#8C7653]"
                          }`}
                        >
                          <Check className="h-3 w-3" />
                        </button>

                        <div className="flex flex-1 flex-wrap items-center gap-x-2 gap-y-1 text-[13px] leading-snug">
                          {targetZone ? (
                            <button
                              type="button"
                              onClick={() => void selectZone(targetZone.id)}
                              className={`text-left transition-colors ${
                                done
                                  ? "text-[#857C6E] line-through"
                                  : "text-[#EDE5D5] underline decoration-[#8C7653] underline-offset-4 hover:text-[#F8E7C2]"
                              }`}
                            >
                              {step.text}
                            </button>
                          ) : (
                            <span
                              className={
                                done
                                  ? "text-[#857C6E] line-through"
                                  : "text-[#C5BCB0]"
                              }
                            >
                              {step.text}
                            </span>
                          )}

                          {step.optional && (
                            <GainBadge variant="optional">OPTIONAL</GainBadge>
                          )}

                          {step.rewardLabel && (
                            <GainBadge variant="gain">{step.rewardLabel}</GainBadge>
                          )}
                        </div>
                      </div>
                    </div>
                  );
                })
              )}
            </div>

            <div className="flex items-center justify-between border-t border-[#2A251F] px-4 py-2 text-[11px] text-[#857C6E]">
              <span>Progress saved locally · Synced live to Act Tracker HUD</span>
              <span>
                {campaignData.acts.length > 0
                  ? `${campaignData.acts.length} Chapters · ${campaignData.acts[0].name}–${campaignData.acts[campaignData.acts.length - 1].name}`
                  : "Campaign Route"}
              </span>
            </div>
          </div>
        </div>
      </OrnateFrame>

      {/* Bottom Collapsible Preferences Bar matching 05_campaign_guide.png */}
      <section className="rounded-[4px] border border-[#2A251F] bg-[#161412]">
        <button
          type="button"
          onClick={() => setPrefsOpen((v) => !v)}
          className="flex w-full items-center justify-between px-4 py-3 text-left transition-colors hover:bg-[#1C1915]"
        >
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-[13.5px] font-semibold text-[#EDE5D5]">
              Preferences
            </span>
            {campaignOnly && (
              <GainBadge variant="gain" className="text-[10px] tracking-wider uppercase">
                CAMPAIGN ONLY
              </GainBadge>
            )}
            {permanentUpgradesOnly && (
              <GainBadge variant="gain" className="text-[10px] tracking-wider uppercase">
                PERMANENT UPGRADES
              </GainBadge>
            )}
            {hideOptional && (
              <GainBadge variant="warn" className="text-[10px] tracking-wider uppercase">
                HIDE OPTIONAL
              </GainBadge>
            )}
            <GainBadge variant="gain" className="text-[10px] tracking-wider uppercase">
              {activeRewardPillLabel}
            </GainBadge>
          </div>
          {prefsOpen ? (
            <ChevronUp className="h-4 w-4 text-[#857C6E]" />
          ) : (
            <ChevronDown className="h-4 w-4 text-[#857C6E]" />
          )}
        </button>

        {prefsOpen && (
          <div className="flex flex-col gap-3 border-t border-[#2A251F] px-4 py-3.5">
            <div className="flex flex-wrap items-center gap-5">
              <label className="flex cursor-pointer items-center gap-2 text-[12.5px] text-[#C5BCB0]">
                <input
                  type="checkbox"
                  checked={campaignOnly}
                  onChange={(e) => setCampaignOnly(e.target.checked)}
                  className="h-3.5 w-3.5 accent-[#8C7653]"
                />
                <span>CAMPAIGN ONLY (Hide league mechanic fluff)</span>
              </label>

              <label className="flex cursor-pointer items-center gap-2 text-[12.5px] text-[#C5BCB0]">
                <input
                  type="checkbox"
                  checked={permanentUpgradesOnly}
                  onChange={(e) => setPermanentUpgradesOnly(e.target.checked)}
                  className="h-3.5 w-3.5 accent-[#8C7653]"
                />
                <span>PERMANENT UPGRADES ONLY (Passives, Spirit, Res, Charm, Ascendancy)</span>
              </label>

              <label className="flex cursor-pointer items-center gap-2 text-[12.5px] text-[#C5BCB0]">
                <input
                  type="checkbox"
                  checked={hideOptional}
                  onChange={(e) => setHideOptional(e.target.checked)}
                  className="h-3.5 w-3.5 accent-[#8C7653]"
                />
                <span>HIDE OPTIONAL steps</span>
              </label>
            </div>

            <div className="flex flex-wrap items-center gap-1.5">
              {REWARD_FILTERS.map((rf) => {
                const active = rewardFilter === rf.id;
                return (
                  <button
                    key={rf.id}
                    type="button"
                    onClick={() => setRewardFilter(rf.id)}
                    className={`rounded-[3px] border px-2 py-1 text-[10.5px] font-medium tracking-wide transition-colors ${
                      active
                        ? "border-[#294D33] bg-[#1A3020] text-[#74DF84]"
                        : "border-[#2A251F] bg-[#110F0D] text-[#857C6E] hover:border-[#4A4033] hover:text-[#C5BCB0]"
                    }`}
                  >
                    {rf.label}
                  </button>
                );
              })}
            </div>
          </div>
        )}
      </section>
    </div>
  );
}
