import { useCallback, useEffect, useRef, useState } from "react";
import { Gem, Radio, Scale } from "lucide-react";
import { FloatingHudLayer } from "@/components/hud/FloatingHudLayer";
import { StashSlotOverlay } from "@/components/hud/StashSlotOverlay";
import { rarityTextClass } from "@/components/items/PoEItemTooltip";
import { PurchaseCaptureModal } from "@/components/merchant/PurchaseCaptureModal";
import { PriceCheckPopup } from "@/components/pricecheck/PriceCheckPopup";
import { AssetImage } from "@/components/ui/AssetImage";
import { CurrencyGlyph, type CurrencyKind } from "@/components/ui/CurrencyPill";
import { formatCompactNumber } from "@/lib/formatPrice";
import { addMerchantPurchase, closePurchaseCaptureOverlay } from "@/lib/merchant";
import {
  fetchStashOverlayPayload,
  fetchStashSessionDelta,
  resetStashLayoutOverrides,
  resetStashTabMicroOffset,
  saveStashLayoutOverride,
  saveStashOverlayCalibration,
  saveStashTabMicroOffset,
  setActiveStashOverlayTab,
  setStashCalibrationMode,
  setStashOverlayDisplayOptions,
} from "@/lib/stash";
import {
  closePriceCheckDrawer,
  dismissOverlayToGame,
  listenTauriEvent,
  refocusGameWindow,
  setHudInteractiveRects,
  setHudPointerDragging,
  type HudInteractiveRect,
} from "@/lib/tauri";
import {
  subscribeBroadPercentStorage,
  subscribeSaleModeStorage,
} from "@/lib/tradePrefs";
import { subscribeSettingsChanges, useAppStore } from "@/store/useAppStore";
import { useCampaignStore } from "@/store/useCampaignStore";
import { useComplexQueryStore } from "@/store/useComplexQueryStore";
import { useEconomyStore } from "@/store/useEconomyStore";
import { useMappingStore } from "@/store/useMappingStore";
import { usePriceCheckStore } from "@/store/usePriceCheckStore";
import { useTradeCompanionStore } from "@/store/useTradeCompanionStore";
import type {
  AppSettings,
  CampaignStatePayload,
  HudWidgetLayout,
  LiveSearchAlertRecord,
  MappingDashboardPayload,
  OverlayStatus,
  PriceCheckAnchorPayload,
  PriceCheckToastPayload,
  PurchaseCaptureTriggerPayload,
  RichItemMetadata,
  StashHoverMask,
  StashOverlayPayload,
  StashSessionDelta,
  TradeWhisperRecord,
} from "@/types/app";

/**
 * Dedicated root for the transparent always-on-top `hud` window (`hud.html`).
 * Defaults to 100% click-through via Rust `set_ignore_cursor_events(true)`.
 * Hosts Floating HUD Widgets, Ctrl+D Price Check Drawer, Click-Through Stash Slot Overlay,
 * One-Time Stash Grid Calibration Mode, and Ctrl+Shift+B Quick Purchase Capture Bar.
 */
export function HudApp() {
  const settings = useAppStore((s) => s.settings);
  const hudLayouts = useAppStore((s) => s.hudLayouts);
  const overlayStatus = useAppStore((s) => s.overlayStatus);

  const campaignState = useCampaignStore((s) => s.state);
  const selectCampaignZone = useCampaignStore((s) => s.selectZone);
  const toggleCampaignStep = useCampaignStore((s) => s.toggleStep);
  const mappingDashboard = useMappingStore((s) => s.dashboard);
  const allWhispers = useTradeCompanionStore((s) => s.whispers);
  const runWhisperAction = useTradeCompanionStore((s) => s.runSingleAction);
  const setWhisperStatus = useTradeCompanionStore((s) => s.setStatus);

  const hydrate = useAppStore((s) => s.hydrate);
  const setSettingsDirect = useAppStore((s) => s.setSettingsDirect);
  const updateHudLayout = useAppStore((s) => s.updateHudLayout);
  const setHudLayoutsDirect = useAppStore((s) => s.setHudLayoutsDirect);
  const setOverlayStatus = useAppStore((s) => s.setOverlayStatus);
  const toggleHudEditMode = useAppStore((s) => s.toggleHudEditMode);

  const [priceCheckAnchor, setPriceCheckAnchor] =
    useState<PriceCheckAnchorPayload | null>(null);
  const [priceCheckNonce, setPriceCheckNonce] = useState(0);
  const priceCheckOpenRef = useRef(false);
  const priceCheckDraggingRef = useRef(false);
  const floatingRectsRef = useRef<HudInteractiveRect[]>([]);
  const priceCheckRectsRef = useRef<HudInteractiveRect[]>([]);
  const lastCombinedRectsSigRef = useRef("");
  const [hudToast, setHudToast] = useState<string | null>(null);
  const hudToastTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [liveAlertToast, setLiveAlertToast] = useState<LiveSearchAlertRecord | null>(null);
  const liveAlertTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [stashOverlay, setStashOverlay] = useState<StashOverlayPayload | null>(null);
  const [stashHover, setStashHover] = useState<StashHoverMask | null>(null);
  const [sessionDelta, setSessionDelta] = useState<StashSessionDelta | null>(null);
  const [purchaseCapture, setPurchaseCapture] = useState<{
    item: RichItemMetadata | null;
    error: string | null;
  } | null>(null);

  useEffect(() => {
    void hydrate()
      .then(() => {
        const s = useAppStore.getState().settings;
        const lg = s.league;
        usePriceCheckStore.getState().syncBroadPercent(s.priceCheckBroadPercent);
        void fetchStashOverlayPayload(lg)
          .then(setStashOverlay)
          .catch(() => {});
        void fetchStashSessionDelta(lg)
          .then(setSessionDelta)
          .catch(() => {});
        void useEconomyStore
          .getState()
          .loadCategory(lg, "currency", false)
          .catch(() => {});
        void useMappingStore.getState().hydrate(lg).catch(() => {});
        void useCampaignStore
          .getState()
          .hydrate(useAppStore.getState().settings.campaignAutoAdvance)
          .catch(() => {});
        void useTradeCompanionStore.getState().hydrate().catch(() => {});
      })
      .catch(() => {});

    let disposed = false;
    const unsubSettings = subscribeSettingsChanges((next, prev) => {
      if (next.gameLanguage !== prev.gameLanguage) {
        usePriceCheckStore.getState().onGameLanguageChanged(next.league);
      }
    });
    const unlisteners: (() => void)[] = [];
    unlisteners.push(unsubSettings);
    void Promise.allSettled([
      listenTauriEvent<string>("economy-search-cache-warmed", (league) => {
        useEconomyStore.getState().refreshWarmedLeague(league);
      }),
      listenTauriEvent<AppSettings>("settings-updated", (s) => {
        const previous = useAppStore.getState().settings;
        const prevLeague = previous.league;
        setSettingsDirect(s);
        if (previous.upgradeComparisonEnabled !== s.upgradeComparisonEnabled && prevLeague === s.league) return;
        usePriceCheckStore.getState().syncBroadPercent(s.priceCheckBroadPercent);
        void fetchStashOverlayPayload(s.league)
          .then(setStashOverlay)
          .catch(() => {});
        void fetchStashSessionDelta(s.league)
          .then(setSessionDelta)
          .catch(() => {});
        void useEconomyStore
          .getState()
          .loadCategory(s.league, "currency", false)
          .catch(() => {});
        if (s.league !== prevLeague) {
          void useMappingStore.getState().hydrate(s.league, null).catch(() => {});
        }
      }),
      listenTauriEvent<HudWidgetLayout[]>("hud-layouts-updated", (layouts) =>
        setHudLayoutsDirect(layouts),
      ),
      listenTauriEvent<OverlayStatus>("overlay-status-changed", (status) =>
        setOverlayStatus(status),
      ),
      listenTauriEvent<boolean>("hud-edit-mode-changed", (enabled) => {
        const prev = useAppStore.getState().overlayStatus;
        setOverlayStatus({ ...prev, hudEditMode: enabled });
      }),
      listenTauriEvent<PriceCheckAnchorPayload>("price-check-opened", (payload) => {
        setPriceCheckAnchor(payload);
        setPriceCheckNonce((n) => n + 1);
      }),
      listenTauriEvent<void>("price-check-closed", () => {
        usePriceCheckStore.getState().resetSession();
        priceCheckOpenRef.current = false;
        priceCheckDraggingRef.current = false;
        priceCheckRectsRef.current = [];
        lastCombinedRectsSigRef.current = "";
        void setHudPointerDragging(false).catch(() => {});
        void setHudInteractiveRects([...floatingRectsRef.current]).catch(() => {});
        setPriceCheckAnchor(null);
      }),
      listenTauriEvent<PriceCheckToastPayload>("price-check-toast", (payload) => {
        setHudToast(payload.message);
        if (hudToastTimerRef.current) clearTimeout(hudToastTimerRef.current);
        hudToastTimerRef.current = setTimeout(() => {
          setHudToast(null);
        }, Math.max(800, payload.durationMs || 1500));
      }),
      listenTauriEvent<import("@/types/app").PriceCheckCandidatesUpdatedPayload>(
        "price-check-candidates-updated",
        (payload) => {
          usePriceCheckStore.getState().applyCandidatesUpdate(payload);
        },
      ),
      listenTauriEvent<StashOverlayPayload>("stash-overlay-updated", (payload) => {
        setStashOverlay(payload);
      }),
      listenTauriEvent<StashHoverMask | null>("stash-overlay-hover", setStashHover),
      listenTauriEvent<unknown>("stash-snapshot-updated", () => {
        const lg = useAppStore.getState().settings.league;
        void fetchStashSessionDelta(lg)
          .then(setSessionDelta)
          .catch(() => {});
      }),
      listenTauriEvent<PurchaseCaptureTriggerPayload>("purchase-capture-triggered", (payload) => {
        if (payload.targetWindow === "hud") {
          setPurchaseCapture({ item: payload.parsedItem, error: payload.rawError });
        }
      }),
      listenTauriEvent<void>("purchase-capture-closed", () => {
        setPurchaseCapture(null);
      }),
      listenTauriEvent<LiveSearchAlertRecord>("live-search-alert", (alert) => {
        setLiveAlertToast(alert);
        if (liveAlertTimerRef.current) clearTimeout(liveAlertTimerRef.current);
        liveAlertTimerRef.current = setTimeout(() => {
          setLiveAlertToast(null);
        }, 6000);
      }),
      listenTauriEvent<MappingDashboardPayload>("mapping-state-updated", (dash) => {
        useMappingStore
          .getState()
          .setDashboardDirect(dash, useAppStore.getState().settings.league);
      }),
      listenTauriEvent<CampaignStatePayload>("campaign-state-updated", (camp) => {
        useCampaignStore.getState().setStateDirect(camp);
      }),
      listenTauriEvent<TradeWhisperRecord[]>("trade-whisper-updated", (list) => {
        useTradeCompanionStore.getState().setWhispersDirect(list);
      }),
      listenTauriEvent<TradeWhisperRecord>("trade-whisper-received", (w) => {
        // Sound plays cleanly from Main window to avoid double chime; HUD updates state immediately
        useTradeCompanionStore.getState().onLiveWhisperReceived(w, false);
      }),
    ]).then((results) => {
      for (const res of results) {
        if (res.status === "fulfilled") {
          if (disposed) {
            res.value();
          } else {
            unlisteners.push(res.value);
          }
        }
      }
    });

    const unsubSaleMode = subscribeSaleModeStorage((mode) => {
      usePriceCheckStore.getState().syncPreferredSaleMode(mode);
      useComplexQueryStore.getState().syncPreferredSaleMode(mode);
    });
    const unsubBroadPercent = subscribeBroadPercentStorage((pct) => {
      usePriceCheckStore.getState().syncBroadPercent(pct);
    });

    return () => {
      disposed = true;
      if (hudToastTimerRef.current) clearTimeout(hudToastTimerRef.current);
      if (liveAlertTimerRef.current) clearTimeout(liveAlertTimerRef.current);
      unsubSaleMode();
      unsubBroadPercent();
      for (const unlisten of unlisteners) unlisten();
      unlisteners.length = 0;
    };
  }, [hydrate, setSettingsDirect, setHudLayoutsDirect, setOverlayStatus]);

  const syncCombinedInteractiveRects = useCallback(() => {
    const combined = [...floatingRectsRef.current, ...priceCheckRectsRef.current];
    const sig = combined
      .map((r) => `${r.widgetId}:${r.x},${r.y},${r.width},${r.height}`)
      .join("|");
    if (sig !== lastCombinedRectsSigRef.current) {
      lastCombinedRectsSigRef.current = sig;
      void setHudInteractiveRects(combined).catch(() => {});
    }
  }, []);

  const handleInteractiveRectsChange = useCallback(
    (rects: HudInteractiveRect[]) => {
      floatingRectsRef.current = rects;
      syncCombinedInteractiveRects();
    },
    [syncCombinedInteractiveRects],
  );

  const handlePriceCheckInteractiveRectsChange = useCallback(
    (rects: HudInteractiveRect[]) => {
      priceCheckRectsRef.current = rects;
      syncCombinedInteractiveRects();
    },
    [syncCombinedInteractiveRects],
  );

  const handlePointerDraggingChange = useCallback((dragging: boolean) => {
    void setHudPointerDragging(dragging).catch(() => {});
  }, []);

  const handlePriceCheckPointerDraggingChange = useCallback((dragging: boolean) => {
    priceCheckDraggingRef.current = dragging;
    void setHudPointerDragging(dragging).catch(() => {});
  }, []);

  const handleRefocusGame = useCallback(() => {
    void refocusGameWindow().catch(() => {});
  }, []);

  useEffect(() => {
    priceCheckOpenRef.current = Boolean(priceCheckAnchor);
    if (!priceCheckAnchor) {
      priceCheckDraggingRef.current = false;
      priceCheckRectsRef.current = [];
      syncCombinedInteractiveRects();
    }
  }, [priceCheckAnchor, syncCombinedInteractiveRects]);

  // Dismiss Price Check immediately on HUD window blur (user clicked outside straight into PoE 2
  // or another window) without stealing focus back from where the user clicked.
  useEffect(() => {
    const onWindowBlur = () => {
      if (!priceCheckOpenRef.current || priceCheckDraggingRef.current) return;
      usePriceCheckStore.getState().resetSession();
      priceCheckOpenRef.current = false;
      priceCheckRectsRef.current = [];
      syncCombinedInteractiveRects();
      setPriceCheckAnchor(null);
      void closePriceCheckDrawer(false).catch(() => {});
    };
    window.addEventListener("blur", onWindowBlur);
    return () => window.removeEventListener("blur", onWindowBlur);
  }, [syncCombinedInteractiveRects]);

  // Safe focused HUD WebView Escape keydown handler (never hijacks PoE 2 Esc)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        usePriceCheckStore.getState().resetSession();
        priceCheckOpenRef.current = false;
        priceCheckDraggingRef.current = false;
        priceCheckRectsRef.current = [];
        syncCombinedInteractiveRects();
        setPriceCheckAnchor(null);
        setPurchaseCapture(null);
        void dismissOverlayToGame("hud").catch(() => {});
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [syncCombinedInteractiveRects]);

  const activeAct =
    campaignState.data.acts.find((a) => a.id === campaignState.selectedActId) ??
    campaignState.data.acts[0];
  const activeZone =
    activeAct?.zones.find((z) => z.id === campaignState.selectedZoneId) ??
    activeAct?.zones[0];
  const activeWhispers = allWhispers.filter((w) => w.status === "active");

  return (
    <div className="relative h-screen w-screen overflow-hidden bg-transparent">
      <FloatingHudLayer
        layouts={hudLayouts}
        opacity={settings.hudOpacity}
        editMode={overlayStatus.hudEditMode}
        hotkeyEditLabel={settings.hotkeys.toggleHudEdit}
        actTrackerHudMode={settings.actTrackerHudMode}
        wealthHudMode={settings.wealthHudMode}
        tradeWhispersHudMode={settings.tradeWhispersHudMode}
        campaignData={campaignState.data}
        activeActName={activeAct?.name ?? "Act 1"}
        activeZone={activeZone}
        isLiveZone={Boolean(activeZone && activeZone.id === campaignState.liveZoneId)}
        liveZoneId={campaignState.liveZoneId}
        stickyZoneId={campaignState.stickyZoneId}
        inTownZoneId={campaignState.inTownZoneId}
        inTownZoneName={campaignState.inTownZoneName}
        completedStepIds={campaignState.completedStepIds}
        sessionDelta={sessionDelta}
        mappingDashboard={mappingDashboard}
        activeWhispers={activeWhispers}
        onSelectCampaignZone={(zoneId) => selectCampaignZone(zoneId)}
        onToggleCampaignStep={(stepId) => toggleCampaignStep(stepId)}
        onWhisperAction={async (w, action) => {
          await runWhisperAction(w, action);
        }}
        onWhisperStatus={setWhisperStatus}
        onSaveLayout={(layout) => void updateHudLayout(layout)}
        onExitEditMode={() => void toggleHudEditMode(false)}
        dpiScalePct={overlayStatus.gameWindow.dpiScalePct}
        onInteractiveRectsChange={handleInteractiveRectsChange}
        onPointerDraggingChange={handlePointerDraggingChange}
        onRefocusGame={handleRefocusGame}
      />

      {stashOverlay && (
        (overlayStatus.stashOverlayVisible && stashOverlay.visible) ||
        (overlayStatus.stashCalibrationMode && stashOverlay.calibrationMode)
      ) && (
        <StashSlotOverlay
          payload={stashOverlay}
          hover={stashHover}
          league={settings.league}
          onSaveCalibration={(cal) => {
            void saveStashOverlayCalibration(settings.league, cal).catch(() => {});
          }}
          onCancelCalibration={() => {
            void setStashCalibrationMode(false).catch(() => {});
          }}
          onSelectTab={(tab, sub) => {
            void setActiveStashOverlayTab(settings.league, tab, sub)
              .then(setStashOverlay)
              .catch(() => {});
          }}
          onChangeCurrencyMode={(mode) => {
            void setStashOverlayDisplayOptions(settings.league, { currencyMode: mode })
              .then(setStashOverlay)
              .catch(() => {});
          }}
          onChangePriceBasis={(basis) => {
            void setStashOverlayDisplayOptions(settings.league, { priceBasis: basis })
              .then(setStashOverlay)
              .catch(() => {});
          }}
          onToggleAutoDetect={(enabled) => {
            void setStashOverlayDisplayOptions(settings.league, { autoDetect: enabled })
              .then(setStashOverlay)
              .catch(() => {});
          }}
          onSaveLayoutOverride={(rec) => {
            void saveStashLayoutOverride(settings.league, rec)
              .then(setStashOverlay)
              .catch(() => {});
          }}
          onResetLayoutOverrides={(tabKey) => {
            void resetStashLayoutOverrides(settings.league, tabKey)
              .then(setStashOverlay)
              .catch(() => {});
          }}
          onSaveTabMicroOffset={(offset) => {
            void saveStashTabMicroOffset(settings.league, offset)
              .then(setStashOverlay)
              .catch(() => {});
          }}
          onResetTabMicroOffset={(resKey, tabKey) => {
            void resetStashTabMicroOffset(settings.league, resKey, tabKey)
              .then(setStashOverlay)
              .catch(() => {});
          }}
          onAutoCalibrated={() => {
            void fetchStashOverlayPayload(settings.league).then(setStashOverlay).catch(() => {});
          }}
        />
      )}

      {purchaseCapture && (
        <PurchaseCaptureModal
          league={settings.league}
          compactHud
          prefillItem={purchaseCapture.item}
          initialError={purchaseCapture.error}
          onSavePurchase={async (p) => {
            await addMerchantPurchase(p);
          }}
          onClose={() => {
            setPurchaseCapture(null);
            void closePurchaseCaptureOverlay(true);
          }}
        />
      )}

      {priceCheckAnchor && (
        <PriceCheckPopup
          x={priceCheckAnchor.x}
          y={priceCheckAnchor.y}
          league={settings.league}
          hotkeyLabel={settings.hotkeys.priceCheck}
          initialRawText={priceCheckAnchor.rawClipboardText ?? null}
          triggerNonce={priceCheckNonce}
          onInteractiveRectsChange={handlePriceCheckInteractiveRectsChange}
          onPointerDraggingChange={handlePriceCheckPointerDraggingChange}
          onClose={() => {
            priceCheckOpenRef.current = false;
            priceCheckDraggingRef.current = false;
            priceCheckRectsRef.current = [];
            syncCombinedInteractiveRects();
            setPriceCheckAnchor(null);
            void setHudPointerDragging(false).catch(() => {});
            void closePriceCheckDrawer(true);
          }}
        />
      )}

      {/* Subtle 1.5s Click-Through HUD Toast when Ctrl+D pressed without hovering an item */}
      {hudToast && !priceCheckAnchor && (
        <div className="pointer-events-none fixed bottom-10 left-1/2 z-50 -translate-x-1/2 rounded-[4px] border border-[#6E5D42] bg-[#141210]/94 px-4 py-2 text-[12px] font-medium text-[#EDE5D5] shadow-[0_12px_30px_rgba(0,0,0,0.85)]">
          {hudToast}
        </div>
      )}

      {/* Click-Through Live Search Alert HUD Toast (Bottom-Right, Zero Focus Steal) */}
      {liveAlertToast && (
        <div className="pointer-events-none fixed right-6 bottom-6 z-50 w-[336px] overflow-hidden rounded-[4px] border border-[#6E5D42] bg-[#141210]/95 shadow-[0_16px_36px_rgba(0,0,0,0.9)]">
          <div className="h-px w-full bg-gradient-to-r from-transparent via-[#DFC38E]/80 to-transparent" />
          <div className="flex items-center justify-between border-b border-[#2A251F] bg-[#1A1612]/90 px-3 py-1.5 text-[10.5px]">
            <span className="inline-flex items-center gap-1.5 font-semibold text-[#DFC38E]">
              <Radio className="h-3 w-3 text-[#74DF84]" />
              <span className="truncate max-w-[200px]">{liveAlertToast.queryName}</span>
            </span>
            <span className="text-[#857C6E]">Live Match</span>
          </div>
          <div className="flex items-center justify-between gap-2.5 px-3 py-2.5">
            <div className="flex min-w-0 items-center gap-2.5">
              <div className="flex h-[34px] w-[34px] shrink-0 items-center justify-center rounded-[3px] border border-[#2C261F] bg-[#0D0C0A]">
                {liveAlertToast.iconUrl ? (
                  <AssetImage
                    src={liveAlertToast.iconUrl}
                    alt={liveAlertToast.itemName}
                    width={26}
                    height={26}
                    className="h-[26px] w-[26px] object-contain"
                    fallback={<Gem className="h-3.5 w-3.5 text-[#6E5D42]" />}
                  />
                ) : (
                  <Gem className="h-3.5 w-3.5 text-[#6E5D42]" />
                )}
              </div>
              <div className="min-w-0">
                <div
                  className={`truncate text-[12.5px] font-semibold ${rarityTextClass(
                    liveAlertToast.rarity,
                  )}`}
                >
                  {liveAlertToast.itemName}
                </div>
                <div className="truncate text-[10.5px] text-[#857C6E]">
                  {liveAlertToast.baseType} · {liveAlertToast.accountName}
                </div>
              </div>
            </div>

            <div className="flex shrink-0 flex-col items-end tabular-nums">
              <span className="inline-flex items-center gap-1 text-[13px] font-bold text-[#EDE5D5]">
                {formatCompactNumber(liveAlertToast.priceAmount)}
                {(["divine", "exalt", "exalted", "chaos", "annul", "mirror"].includes(
                  liveAlertToast.priceCurrency.toLowerCase(),
                ) ? (
                  <CurrencyGlyph
                    kind={
                      (liveAlertToast.priceCurrency.toLowerCase() === "exalted"
                        ? "exalt"
                        : liveAlertToast.priceCurrency.toLowerCase()) as CurrencyKind
                    }
                    size={15}
                  />
                ) : (
                  <span className="text-[10px] font-normal text-[#A48B62]">
                    {liveAlertToast.priceCurrency}
                  </span>
                ))}
              </span>
              {liveAlertToast.weightedScore !== null && (
                <span className="inline-flex items-center gap-0.5 text-[10px] font-semibold text-[#DFC38E]">
                  <Scale className="h-2.5 w-2.5" />
                  {formatCompactNumber(liveAlertToast.weightedScore)}
                </span>
              )}
            </div>
          </div>
          <div className="border-t border-[#221E19] bg-[#100E0C]/90 px-3 py-1 text-[9.5px] text-[#857C6E]">
            Press <span className="text-[#C5BCB0]">{settings.hotkeys.toggleMain}</span> → Live
            Alerts Dock to copy whisper
          </div>
        </div>
      )}
    </div>
  );
}
