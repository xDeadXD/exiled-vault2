import { WaystoneRegexPanel } from "@/components/cheatsheets/WaystoneRegexPanel";
import { useEffect } from "react";
import { GlobalItemSearchModal } from "@/components/economy/GlobalItemSearchModal";
import { FloatingHudLayer } from "@/components/hud/FloatingHudLayer";
import { StashSlotOverlay } from "@/components/hud/StashSlotOverlay";
import { LeftRail } from "@/components/layout/LeftRail";
import { RightDock } from "@/components/layout/RightDock";
import { TopBar } from "@/components/layout/TopBar";
import { UpdateModal } from "@/components/layout/UpdateModal";
import { PurchaseCaptureModal } from "@/components/merchant/PurchaseCaptureModal";
import { PriceCheckPopup } from "@/components/pricecheck/PriceCheckPopup";
import { subscribeDevLiveEvents } from "@/lib/complexQuery";
import { buildPurchaseDraftFromWhisper } from "@/lib/slice5";
import { defaultStashCalibration } from "@/lib/stash";
import {
  dismissOverlayToGame,
  isTauriRuntime,
  listenTauriEvent,
} from "@/lib/tauri";
import {
  subscribeBroadPercentStorage,
  subscribeSaleModeStorage,
} from "@/lib/tradePrefs";
import { CampaignGuideScreen } from "@/screens/CampaignGuideScreen";
import { CharacterMappingScreen } from "@/screens/CharacterMappingScreen";
import { ComplexQueryScreen } from "@/screens/ComplexQueryScreen";
import { EconomyScreen } from "@/screens/EconomyScreen";
import { HomeScreen } from "@/screens/HomeScreen";
import { SettingsScreen } from "@/screens/SettingsScreen";
import { StashTrackerScreen } from "@/screens/StashTrackerScreen";
import { TradeHubScreen } from "@/screens/TradeHubScreen";
import { subscribeSettingsChanges, useAppStore } from "@/store/useAppStore";
import { useAuthStore } from "@/store/useAuthStore";
import { useCampaignStore } from "@/store/useCampaignStore";
import { useComplexQueryStore } from "@/store/useComplexQueryStore";
import { useEconomyStore } from "@/store/useEconomyStore";
import { useMappingStore } from "@/store/useMappingStore";
import { useMerchantStore } from "@/store/useMerchantStore";
import { usePriceCheckStore } from "@/store/usePriceCheckStore";
import { useSlice6Store } from "@/store/useSlice6Store";
import { useStashStore } from "@/store/useStashStore";
import { useTradeCompanionStore } from "@/store/useTradeCompanionStore";
import { useUpdaterStore } from "@/store/useUpdaterStore";
import type { UpdateDownloadProgress } from "@/lib/updater";
import type {
  AppSettings,
  CampaignStatePayload,
  ClipboardStashScanPayload,
  GameWindowState,
  GggAuthStatus,
  HudWidgetLayout,
  LiveSearchAlertRecord,
  LiveSearchSubscriptionState,
  MappingDashboardPayload,
  ObsRuntimeStatus,
  OpenComplexQueryEventPayload,
  OverlayStatus,
  PriceCheckHistoryRecord,
  PurchaseCaptureTriggerPayload,
  StashOverlayPayload,
  StashSnapshotDetail,
  StashSyncProgress,
  TradeWhisperRecord,
} from "@/types/app";

export function App() {
  const activeRoute = useAppStore((s) => s.activeRoute);
  const settings = useAppStore((s) => s.settings);
  const hudLayouts = useAppStore((s) => s.hudLayouts);
  const overlayStatus = useAppStore((s) => s.overlayStatus);
  const previewPriceCheckOpen = useAppStore((s) => s.previewPriceCheckOpen);
  const previewPriceCheckPos = useAppStore((s) => s.previewPriceCheckPos);
  const previewPriceCheckRawText = useAppStore((s) => s.previewPriceCheckRawText);
  const previewPriceCheckNonce = useAppStore((s) => s.previewPriceCheckNonce);

  const campaignState = useCampaignStore((s) => s.state);
  const mappingDashboard = useMappingStore((s) => s.dashboard);
  const allWhispers = useTradeCompanionStore((s) => s.whispers);
  const runWhisperAction = useTradeCompanionStore((s) => s.runSingleAction);
  const setWhisperStatus = useTradeCompanionStore((s) => s.setStatus);

  const hydrate = useAppStore((s) => s.hydrate);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const setSettingsDirect = useAppStore((s) => s.setSettingsDirect);
  const updateHudLayout = useAppStore((s) => s.updateHudLayout);
  const setHudLayoutsDirect = useAppStore((s) => s.setHudLayoutsDirect);
  const setOverlayStatus = useAppStore((s) => s.setOverlayStatus);
  const toggleHudEditMode = useAppStore((s) => s.toggleHudEditMode);
  const openPreviewPriceCheck = useAppStore((s) => s.openPreviewPriceCheck);
  const closePreviewPriceCheck = useAppStore((s) => s.closePreviewPriceCheck);

  const purchaseBarOpen = useMerchantStore((s) => s.purchaseBarOpen);
  const purchaseBarPrefill = useMerchantStore((s) => s.purchaseBarPrefill);
  const purchaseBarDraft = useMerchantStore((s) => s.purchaseBarDraft);
  const purchaseBarError = useMerchantStore((s) => s.purchaseBarError);
  const openPurchaseBar = useMerchantStore((s) => s.openPurchaseBar);
  const closePurchaseBar = useMerchantStore((s) => s.closePurchaseBar);
  const addPurchase = useMerchantStore((s) => s.addPurchase);

  const stashOverlayPayload = useStashStore((s) => s.overlayPayload);
  const stashSessionDelta = useStashStore((s) => s.sessionDelta);
  const inAppOverlayPreview = useStashStore((s) => s.inAppOverlayPreview);
  const inAppCalibrationMode = useStashStore((s) => s.inAppCalibrationMode);
  const setInAppOverlayPreview = useStashStore((s) => s.setInAppOverlayPreview);
  const saveCalibration = useStashStore((s) => s.saveCalibration);
  const setActiveOverlayTab = useStashStore((s) => s.setActiveOverlayTab);
  const cycleOverlayTabLocal = useStashStore((s) => s.cycleOverlayTabLocal);
  const cycleOverlaySubTabLocal = useStashStore((s) => s.cycleOverlaySubTabLocal);
  const setOverlayDisplayOptions = useStashStore((s) => s.setOverlayDisplayOptions);
  const saveLayoutOverride = useStashStore((s) => s.saveLayoutOverride);
  const resetLayoutOverrides = useStashStore((s) => s.resetLayoutOverrides);
  const saveTabMicroOffset = useStashStore((s) => s.saveTabMicroOffset);
  const resetTabMicroOffset = useStashStore((s) => s.resetTabMicroOffset);
  const refreshOverlayPayload = useStashStore((s) => s.refreshOverlayPayload);

  useEffect(() => {
    void hydrate()
      .then(() => {
        const currentLeague = useAppStore.getState().settings.league;
        void useAuthStore.getState().hydrate();
        void useEconomyStore.getState().bootstrap(currentLeague, (resolvedLeague) => {
          void useAppStore.getState().updateSettings({ league: resolvedLeague });
        });
        void useStashStore.getState().loadLeague(currentLeague);
        void useMerchantStore.getState().loadAll(currentLeague);
        void useComplexQueryStore.getState().hydrateAll(currentLeague);
        void useMappingStore.getState().hydrate(currentLeague);
        void useCampaignStore
          .getState()
          .hydrate(useAppStore.getState().settings.campaignAutoAdvance);
        void useTradeCompanionStore.getState().hydrate();
        const s = useAppStore.getState().settings;
        usePriceCheckStore.getState().syncBroadPercent(s.priceCheckBroadPercent);
        void useSlice6Store.getState().hydrateObs({
          enabled: s.obsEnabled,
          host: s.obsHost,
          port: s.obsPort,
          cooldownSecs: s.obsCooldownSecs,
        });
      })
      .catch(() => {});

    const updateTimer = isTauriRuntime()
      ? window.setTimeout(() => {
          void useUpdaterStore.getState().checkForUpdates(true);
        }, 3500)
      : null;

    const unsubSettings = subscribeSettingsChanges((next, prev) => {
      if (next.gameLanguage !== prev.gameLanguage) {
        usePriceCheckStore.getState().onGameLanguageChanged(next.league);
        void useSlice6Store.getState().recompileForLocale(next.gameLanguage);
      }
      if (next.league !== prev.league) {
        void useMappingStore.getState().hydrate(next.league, null);
      }
    });

    const onDevWarmed = (event: Event) => {
      useEconomyStore.getState().refreshWarmedLeague((event as CustomEvent<string>).detail);
    };
    window.addEventListener("ev-dev-economy-search-warmed", onDevWarmed);
    const unsubDevLive = !isTauriRuntime()
      ? subscribeDevLiveEvents(
          (st) => useComplexQueryStore.getState().onLiveStatusEvent(st),
          (al) => useComplexQueryStore.getState().onLiveAlertEvent(al),
        )
      : null;

    let disposed = false;
    const unlisteners: (() => void)[] = [];
    void Promise.allSettled([
      listenTauriEvent<string>("economy-search-cache-warmed", (league) => {
        useEconomyStore.getState().refreshWarmedLeague(league);
      }),
      listenTauriEvent<AppSettings>("settings-updated", (s) => {
        setSettingsDirect(s);
        usePriceCheckStore.getState().syncBroadPercent(s.priceCheckBroadPercent);
      }),
      listenTauriEvent<HudWidgetLayout[]>("hud-layouts-updated", (layouts) =>
        setHudLayoutsDirect(layouts),
      ),
      listenTauriEvent<OverlayStatus>("overlay-status-changed", (status) =>
        setOverlayStatus(status),
      ),
      listenTauriEvent<GameWindowState>("game-window-state", (gw) => {
        const prev = useAppStore.getState().overlayStatus;
        setOverlayStatus({ ...prev, gameWindow: gw });
      }),
      listenTauriEvent<GggAuthStatus>("ggg-auth-updated", (auth) => {
        useAuthStore.getState().setStatusDirect(auth);
      }),
      listenTauriEvent<StashSnapshotDetail>("stash-snapshot-updated", (detail) => {
        useStashStore.getState().setActiveSnapshotDirect(detail);
      }),
      listenTauriEvent<StashOverlayPayload>("stash-overlay-updated", (payload) => {
        useStashStore.getState().setOverlayPayloadDirect(payload);
      }),
      listenTauriEvent<StashSyncProgress>("stash-sync-progress", (progress) => {
        useStashStore
          .getState()
          .setSyncProgressDirect(progress.stage === "done" ? null : progress);
      }),
      listenTauriEvent<PurchaseCaptureTriggerPayload>("purchase-capture-triggered", (payload) => {
        if (payload.targetWindow === "main") {
          useMerchantStore.getState().openPurchaseBar(payload.parsedItem, payload.rawError);
        }
      }),
      listenTauriEvent<ClipboardStashScanPayload>("stash-clipboard-scanned", (payload) => {
        const lg = useAppStore.getState().settings.league;
        useStashStore.getState().setToast(payload.message);
        if (payload.success) {
          void useStashStore.getState().loadLeague(lg);
        }
      }),
      listenTauriEvent<PriceCheckHistoryRecord>("price-check-history-updated", (record) => {
        usePriceCheckStore.getState().prependHistoryDirect(record);
      }),
      listenTauriEvent<import("@/types/app").PriceCheckCandidatesUpdatedPayload>(
        "price-check-candidates-updated",
        (payload) => {
          usePriceCheckStore.getState().applyCandidatesUpdate(payload);
        },
      ),
      listenTauriEvent<LiveSearchSubscriptionState>("live-search-status", (status) => {
        useComplexQueryStore.getState().onLiveStatusEvent(status);
      }),
      listenTauriEvent<LiveSearchAlertRecord>("live-search-alert", (alert) => {
        useComplexQueryStore.getState().onLiveAlertEvent(alert);
      }),
      listenTauriEvent<OpenComplexQueryEventPayload>("open-complex-query", (payload) => {
        void useComplexQueryStore
          .getState()
          .loadFromTradeJson(payload.queryJson, {
            name: payload.suggestedName ?? null,
            sourceLabel: "Price Check",
            sourceLocale: payload.sourceLocale ?? undefined,
          })
          .then(() => {
            useAppStore.getState().setActiveRoute("query");
          })
          .catch(() => {});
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
      listenTauriEvent<TradeWhisperRecord>("trade-whisper-received", (whisper) => {
        const soundOn = useAppStore.getState().settings.whisperSoundEnabled;
        useTradeCompanionStore.getState().onLiveWhisperReceived(whisper, soundOn);
      }),
      listenTauriEvent<ObsRuntimeStatus>("obs-status-updated", (status) => {
        useSlice6Store.getState().setObsStatusDirect(status);
      }),
      listenTauriEvent<UpdateDownloadProgress>("update-download-progress", (prog) => {
        useUpdaterStore.getState().setProgressDirect(prog);
      }),
      listenTauriEvent<string>("navigate-route", (route) => {
        if (
          route === "home" ||
          route === "economy" ||
          route === "stash" ||
          route === "character" ||
          route === "campaign" ||
          route === "query" ||
          route === "waystone" ||
          route === "trade" ||
          route === "settings"
        ) {
          useAppStore.getState().setActiveRoute(route);
        }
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
      window.removeEventListener("ev-dev-economy-search-warmed", onDevWarmed);
      if (updateTimer !== null) window.clearTimeout(updateTimer);
      unsubDevLive?.();
      unsubSettings();
      unsubSaleMode();
      unsubBroadPercent();
      for (const unlisten of unlisteners) unlisten();
      unlisteners.length = 0;
    };
  }, [hydrate, setSettingsDirect, setHudLayoutsDirect, setOverlayStatus]);

  // Safe focused WebView keyboard handler (Escape + Ctrl+K Global Search strictly inside
  // the focused `main` WebView — NEVER registered as a global OS hotkey).
  // Also enables browser preview hotkeys (F8 / Ctrl+D / Ctrl+Shift+B) when running outside Tauri QA.
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "k") {
        e.preventDefault();
        const eco = useEconomyStore.getState();
        eco.setGlobalSearchOpen(!eco.globalSearchOpen);
        return;
      }
      if (e.key === "Escape") {
        const st = useAppStore.getState();
        if (useEconomyStore.getState().globalSearchOpen) {
          e.preventDefault();
          useEconomyStore.getState().setGlobalSearchOpen(false);
          return;
        }
        if (useMerchantStore.getState().purchaseBarOpen) {
          e.preventDefault();
          closePurchaseBar();
          return;
        }
        if (useStashStore.getState().inAppOverlayPreview) {
          e.preventDefault();
          setInAppOverlayPreview(false, false);
          return;
        }
        if (st.previewPriceCheckOpen) {
          e.preventDefault();
          usePriceCheckStore.getState().resetSession();
          closePreviewPriceCheck();
          return;
        }
        if (!isTauriRuntime() && st.settings.hudDevPreview) {
          e.preventDefault();
          void updateSettings({ hudDevPreview: false });
          return;
        }
        if (isTauriRuntime()) {
          usePriceCheckStore.getState().resetSession();
          void dismissOverlayToGame("main");
        }
      } else if (!isTauriRuntime() && e.ctrlKey && e.shiftKey && e.key.toLowerCase() === "b") {
        e.preventDefault();
        openPurchaseBar(null, null);
      } else if (!isTauriRuntime() && e.ctrlKey && !e.shiftKey && e.key.toLowerCase() === "d") {
        e.preventDefault();
        openPreviewPriceCheck({ x: 420, y: 120 });
      } else if (!isTauriRuntime() && e.key === "F8") {
        e.preventDefault();
        void toggleHudEditMode();
      } else if (
        !isTauriRuntime() &&
        useStashStore.getState().inAppOverlayPreview &&
        e.altKey
      ) {
        const lg = useAppStore.getState().settings.league;
        if (e.key === "ArrowRight") {
          e.preventDefault();
          void cycleOverlayTabLocal(lg, 1);
        } else if (e.key === "ArrowLeft") {
          e.preventDefault();
          void cycleOverlayTabLocal(lg, -1);
        } else if (e.key === "ArrowDown") {
          e.preventDefault();
          void cycleOverlaySubTabLocal(lg);
        } else if (e.key === "ArrowUp") {
          e.preventDefault();
          const cur = useStashStore.getState().overlayPayload?.currencyMode ?? "auto";
          const next = cur === "auto" ? "divine" : cur === "divine" ? "exalt" : "auto";
          void setOverlayDisplayOptions(lg, { currencyMode: next });
        }
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    closePreviewPriceCheck,
    closePurchaseBar,
    cycleOverlaySubTabLocal,
    cycleOverlayTabLocal,
    openPreviewPriceCheck,
    openPurchaseBar,
    setInAppOverlayPreview,
    setOverlayDisplayOptions,
    toggleHudEditMode,
    updateSettings,
  ]);

  const activeAct =
    campaignState.data.acts.find((a) => a.id === campaignState.selectedActId) ??
    campaignState.data.acts[0];
  const activeZone =
    activeAct?.zones.find((z) => z.id === campaignState.selectedZoneId) ??
    activeAct?.zones[0];
  const activeWhispers = allWhispers.filter((w) => w.status === "active");

  const renderScreen = () => {
    switch (activeRoute) {
      case "home":
        return <HomeScreen />;
      case "economy":
        return <EconomyScreen />;
      case "stash":
        return <StashTrackerScreen />;
      case "character":
        return <CharacterMappingScreen />;
      case "campaign":
        return <CampaignGuideScreen />;
      case "query":
        return <ComplexQueryScreen />;
      case "waystone":
        return (
          <section aria-labelledby="waystone-heading" className="poe-workspace poe-scroll h-full min-w-0 overflow-y-auto p-5">
            <h1 id="waystone-heading" className="font-poe mb-3 text-xl text-[#DFC38E]">Waystone Regex</h1>
            <WaystoneRegexPanel />
          </section>
        );
      case "trade":
        return <TradeHubScreen />;
      case "settings":
        return <SettingsScreen />;
    }
  };

  // In pure Vite browser mode (non-Tauri), render HUD Dev Preview inside the window for QA
  const showInAppHudPreview =
    !isTauriRuntime() && (settings.hudDevPreview || overlayStatus.hudEditMode);

  const previewOverlayPayload: StashOverlayPayload = {
    visible: inAppOverlayPreview,
    calibrationMode: inAppCalibrationMode,
    resolutionKey:
      stashOverlayPayload?.resolutionKey ??
      `${window.screen.width}x${window.screen.height}@${Math.round(
        (window.devicePixelRatio || 1) * 100,
      )}`,
    calibration:
      stashOverlayPayload?.calibration ?? defaultStashCalibration("default"),
    isCalibrated: stashOverlayPayload?.isCalibrated ?? false,
    tabMicroOffsets: stashOverlayPayload?.tabMicroOffsets ?? {},
    activeTab: stashOverlayPayload?.activeTab ?? null,
    activeSubTab: stashOverlayPayload?.activeSubTab ?? null,
    currencyMode: stashOverlayPayload?.currencyMode ?? "auto",
    priceBasis: stashOverlayPayload?.priceBasis ?? "unit",
    divineToExalt: stashOverlayPayload?.divineToExalt ?? 0,
    economyUpdatedAt: stashOverlayPayload?.economyUpdatedAt ?? null,
    autoDetect: stashOverlayPayload?.autoDetect ?? {
      enabled: true,
      detectedTabKey: null,
      detectedSubTab: null,
      confidence: 0,
      stashVisibleOnScreen: false,
      updatedAt: 0,
    },
    tabs: stashOverlayPayload?.tabs ?? [],
    snapshotCapturedAt: stashOverlayPayload?.snapshotCapturedAt ?? null,
  };

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden border border-[#2A251F] bg-[#0D0C0A] text-[#EDE5D5]">
      <TopBar />

      <div className="flex min-h-0 flex-1 overflow-hidden">
        <LeftRail />
        <main className="ev-canvas-bg min-w-0 flex-1 overflow-hidden">
          {renderScreen()}
        </main>
        <RightDock />
      </div>

      {showInAppHudPreview && (
        <FloatingHudLayer
          layouts={hudLayouts}
          opacity={settings.hudOpacity}
          editMode={overlayStatus.hudEditMode}
          isPreview={settings.hudDevPreview}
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
          sessionDelta={stashSessionDelta}
          mappingDashboard={mappingDashboard}
          activeWhispers={activeWhispers}
          onSelectCampaignZone={(zoneId) => useCampaignStore.getState().selectZone(zoneId)}
          onToggleCampaignStep={(stepId) => useCampaignStore.getState().toggleStep(stepId)}
          onWhisperAction={async (w, action) => {
            await runWhisperAction(w, action);
          }}
          onWhisperStatus={setWhisperStatus}
          onWhisperLogPurchase={(w) => {
            openPurchaseBar(null, null, buildPurchaseDraftFromWhisper(w));
          }}
          onSaveLayout={(layout) => void updateHudLayout(layout)}
          onExitEditMode={() => {
            if (overlayStatus.hudEditMode) {
              void toggleHudEditMode(false);
            }
            if (settings.hudDevPreview) {
              void updateSettings({ hudDevPreview: false });
            }
          }}
        />
      )}

      {!isTauriRuntime() && inAppOverlayPreview && (
        <StashSlotOverlay
          payload={previewOverlayPayload}
          league={settings.league}
          isInAppPreview
          onSaveCalibration={(cal) => {
            void saveCalibration(settings.league, cal);
          }}
          onCancelCalibration={() => setInAppOverlayPreview(false, false)}
          onSelectTab={(tab, sub) => void setActiveOverlayTab(settings.league, tab, sub)}
          onChangeCurrencyMode={(mode) =>
            void setOverlayDisplayOptions(settings.league, { currencyMode: mode })
          }
          onChangePriceBasis={(basis) =>
            void setOverlayDisplayOptions(settings.league, { priceBasis: basis })
          }
          onToggleAutoDetect={(enabled) =>
            void setOverlayDisplayOptions(settings.league, { autoDetect: enabled })
          }
          onSaveLayoutOverride={(rec) => void saveLayoutOverride(settings.league, rec)}
          onResetLayoutOverrides={(tabKey) => void resetLayoutOverrides(settings.league, tabKey)}
          onSaveTabMicroOffset={(offset) => void saveTabMicroOffset(settings.league, offset)}
          onResetTabMicroOffset={(resKey, tabKey) =>
            void resetTabMicroOffset(settings.league, resKey, tabKey)
          }
          onAutoCalibrated={() => void refreshOverlayPayload(settings.league)}
          onClosePreview={() => setInAppOverlayPreview(false, false)}
        />
      )}

      {purchaseBarOpen && (
        <PurchaseCaptureModal
          league={settings.league}
          prefillItem={purchaseBarPrefill}
          prefillDraft={purchaseBarDraft}
          initialError={purchaseBarError}
          onSavePurchase={async (p) => {
            await addPurchase(p);
          }}
          onClose={closePurchaseBar}
        />
      )}

      <UpdateModal />
      <GlobalItemSearchModal />

      {previewPriceCheckOpen && (
        <PriceCheckPopup
          x={previewPriceCheckPos.x}
          y={previewPriceCheckPos.y}
          league={settings.league}
          hotkeyLabel={settings.hotkeys.priceCheck}
          initialRawText={previewPriceCheckRawText}
          triggerNonce={previewPriceCheckNonce}
          dimBackdrop
          onClose={closePreviewPriceCheck}
        />
      )}
    </div>
  );
}
