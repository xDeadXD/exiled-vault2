export type RouteId =
  | "home"
  | "economy"
  | "stash"
  | "character"
  | "campaign"
  | "query"
  | "waystone"
  | "trade"
  | "settings";

export type HudVisibilityMode = "auto" | "always" | "hidden";
export type GamePhase = "campaign" | "endgame" | "unknown";
export type GameLanguageSetting =
  | "auto"
  | "en"
  | "de"
  | "fr"
  | "es"
  | "pt-BR"
  | "ru"
  | "ja"
  | "th"
  | "ko"
  | "zh-TW"
  | "tr"
  | "zh-CN";
export type ClientLocale = Exclude<GameLanguageSetting, "auto">;
export type TradeMarket = "global" | "taiwan" | "tencent" | "none";

export interface HotkeyConfig {
  toggleMain: string;
  toggleHudEdit: string;
  priceCheck: string;
  purchaseCapture: string;
  stashClipboardScan: string;
  toggleStashOverlay: string;
  stashOverlayNextTab: string;
  stashOverlayPrevTab: string;
  stashOverlayCycleCurrency: string;
  stashOverlayNextSubTab: string;
  quickHideout: string;
  quickDnd: string;
}

export interface AppSettings {
  upgradeComparisonEnabled?: true;
  clientTxtPath: string;
  league: string;
  hotkeys: HotkeyConfig;
  hudOpacity: number;
  hudEnabled: boolean;
  hudDevPreview: boolean;
  autoCopyOnPriceCheck: boolean;
  priceCheckAutoSelect: boolean;
  priceCheckBroadPercent: number;
  whisperSoundEnabled: boolean;
  customWhisperRegexes: string[];
  activeCampaignRouteId: string;
  campaignAutoAdvance: boolean;
  obsEnabled: boolean;
  obsHost: string;
  obsPort: number;
  obsCooldownSecs: number;
  actTrackerHudMode: HudVisibilityMode;
  wealthHudMode: HudVisibilityMode;
  tradeWhispersHudMode: HudVisibilityMode;
  stashAutoDetectInTowns: boolean;
  chatMacrosEnabled: boolean;
  dndMessage: string;
  minimizeToTrayOnClose: boolean;
  gameLanguage: GameLanguageSetting;
  developerMode: boolean;
}

export interface HudWidgetLayout {
  widgetId: "session_profit" | "act_tracker" | "trade_whispers" | string;
  x: number;
  y: number;
  width: number | null;
  height: number | null;
  visible: boolean;
  collapsed: boolean;
}

export interface GameRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface GameWindowState {
  detected: boolean;
  focused: boolean;
  minimized: boolean;
  bounds: GameRect | null;
  windowTitle: string | null;
  dpiScalePct?: number;
}

export interface OverlayStatus {
  hudEditMode: boolean;
  priceCheckOpen: boolean;
  stashOverlayVisible: boolean;
  stashCalibrationMode: boolean;
  purchaseCaptureOpen: boolean;
  gameWindow: GameWindowState;
}

export interface PriceCheckAnchorPayload {
  x: number;
  y: number;
  physicalX: number;
  physicalY: number;
  rawClipboardText?: string | null;
  source?: string;
}

export interface PriceCheckToastPayload {
  message: string;
  durationMs: number;
}

export interface PathValidationResult {
  path: string;
  exists: boolean;
  isFile: boolean;
}

export type RewardCategory =
  | "gem"
  | "passive"
  | "resistance"
  | "spirit"
  | "life"
  | "stat"
  | "charm"
  | "ascendancy"
  | "bench"
  | "rune"
  | "quest";

export interface CampaignStep {
  id: string;
  text: string;
  optional?: boolean;
  permanent?: boolean;
  rewardLabel?: string;
  rewardCategory?: RewardCategory;
  rewardIconKey?: string;
  rewardIconUrl?: string;
  targetZoneId?: string;
  sectionDivider?: string;
}

export interface CampaignZone {
  id: string;
  name: string;
  zoneAliases?: string[];
  areaCodes?: string[];
  areaLevel: number;
  x: number;
  y: number;
  hasWaypoint: boolean;
  hasBoss?: boolean;
  hasUpgradeBoss?: boolean;
  isActBoss?: boolean;
  hasChest?: boolean;
  landmarkIcon?: "treeOfSouls" | "renlyForge" | "ritual" | "unaLute";
  isTown?: boolean;
  isSideArea?: boolean;
  connectedTo: string[];
  steps: CampaignStep[];
}

export interface CampaignAct {
  id: string;
  actNumber: number;
  name: string;
  subtitle: string;
  zones: CampaignZone[];
}

export interface CampaignGuideData {
  version: string;
  game: string;
  presetName: string;
  acts: CampaignAct[];
}

// ---------------------------------------------------------------------------
// Slice 2A: Live poe.ninja Economy & Asset Cache DTOs
// ---------------------------------------------------------------------------

export type CurrencyDenominator = "all" | "exalt" | "chaos" | "annul" | "divine";
export type CoreCurrencyCode = "divine" | "exalt" | "chaos" | "annul";

export interface LeagueInfo {
  name: string;
  displayName: string;
  url: string;
  hardcore: boolean;
  indexed: boolean;
  isDefault: boolean;
}

export interface CurrencyRates {
  primary: string;
  secondary: string;
  divineToExalt: number | null;
  divineToChaos: number | null;
  divineToAnnul: number | null;
}

export interface EconomyItemRow {
  id: string;
  detailsId: string;
  name: string;
  category: string;
  subCategory: string;
  iconUrl: string;
  priceDivine: number;
  priceExalt: number | null;
  priceChaos: number | null;
  priceAnnul: number | null;
  defaultDisplayCurrency: CoreCurrencyCode | string;
  maxVolumeCurrency: string;
  maxVolumeRate: number;
  volume24h: number;
  volumePrimaryHourly: number;
  change7dPercent: number;
  deltaDivine7d: number;
  deltaExalt7d: number | null;
  deltaChaos7d: number | null;
  deltaAnnul7d: number | null;
  sparklinePoints: number[];
}

export interface EconomyCategoryResponse {
  league: string;
  category: string;
  fetchedAt: number;
  fromCache: boolean;
  isStale: boolean;
  rates: CurrencyRates;
  items: EconomyItemRow[];
  warning: string | null;
}

export interface HomeMarketWatchResponse {
  league: string;
  fetchedAt: number;
  rates: CurrencyRates;
  favorites: EconomyItemRow[];
  topMovers: EconomyItemRow[];
  bottomMovers: EconomyItemRow[];
  warning: string | null;
}

export interface GlobalSearchItemMatch {
  id: string;
  detailsId: string;
  name: string;
  baseType: string | null;
  category: string;
  categoryLabel: string;
  iconUrl: string;
  priceDivine: number;
  priceExalt: number | null;
  priceChaos: number | null;
  priceAnnul: number | null;
  defaultDisplayCurrency: CoreCurrencyCode | string;
  change7dPercent: number;
  volume24h: number;
  isUnique: boolean;
  tradeUrl: string | null;
  matchScore: number;
}

export interface GlobalItemSearchResponse {
  league: string;
  query: string;
  results: GlobalSearchItemMatch[];
  cachedCategories: number;
  totalCategories: number;
  warmingInBackground: boolean;
}

export interface EconomyFavoriteRecord {
  itemId: string;
  category: string;
  itemName: string;
  iconUrl: string;
  createdAt: number;
}

export interface AssetCacheStats {
  fileCount: number;
  totalBytes: number;
  cacheDir: string;
}

export interface StaticTradeIcon {
  id: string;
  category: string;
  label: string;
  imagePath: string;
  updatedAt: number;
}

// ---------------------------------------------------------------------------
// Slice 2B: GGG Account Auth, Merchant History & Stash Tracker / Overlay DTOs
// ---------------------------------------------------------------------------

export interface GggAuthStatus {
  connected: boolean;
  accountName: string | null;
  detectedAccountName: string | null;
  accountNameOverride: string;
  realm: string;
  hasCfClearance: boolean;
  connectedAt: number | null;
  lastVerifiedAt: number | null;
  loginWindowOpen: boolean;
  lastError: string | null;
}

export interface TooltipState {
  forgeKind?: "runeforged" | "runemastered" | null;
  isVerisium?: boolean;
  foil?: boolean;
  sanctified?: boolean;
  fractured?: boolean;
  desecrated?: boolean;
  crafted?: boolean;
  cultivated?: boolean;
  mutated?: boolean;
  vaalUnique?: boolean;
  unrevealed?: boolean;
  veiledLines?: string[];
  descriptions?: string[];
  instructions?: string[];
  displayProperties?: { kind: string; text: string; augmented: boolean }[];
  displayMods?: { group: string; text: string }[];
}

export interface RichItemMetadata {
  socketCount?: number;
  twiceCorrupted?: boolean;
  mirrored?: boolean;
  sanctified?: boolean;
  identified?: boolean;
  tooltipState?: TooltipState;
  itemClass: string;
  rarity: string;
  name: string;
  baseType: string;
  disc?: string | null;
  category: string;
  stackSize: number;
  maxStackSize: number | null;
  itemLevel: number | null;
  quality: number | null;
  corrupted: boolean;
  properties: string[];
  requirements: string[];
  enchantMods: string[];
  runeMods: string[];
  implicitMods: string[];
  fracturedMods: string[];
  explicitMods: string[];
  craftedMods: string[];
  desecratedMods: string[];
  flavourText: string[];
  note: string | null;
}

export interface MerchantTradeRecord {
  id: number;
  accountName: string;
  league: string;
  tradeId: string;
  direction: "sell" | "buy";
  tradedAt: number;
  itemName: string;
  itemBaseType: string;
  itemCategory: string;
  rarity: string;
  iconUrl: string;
  stackSize: number;
  priceAmount: number;
  priceCurrency: string;
  valueExalt: number | null;
  valueDivine: number | null;
  counterparty: string;
  itemJson: string;
  reviewed: boolean;
  source: string;
  notes: string;
  createdAt: number;
}

export interface MerchantTradeFilter {
  league?: string;
  direction?: "all" | "sell" | "buy";
  currency?: string;
  search?: string;
  hideReviewed?: boolean;
  limit?: number;
}

export interface MerchantBudgetStatus {
  usedIn3h: number;
  remainingIn3h: number;
  maxPer3h: number;
  autoCooldownRemainingSecs: number;
  manualCooldownRemainingSecs: number;
  nextAutoAllowedAt: number;
  nextManualAllowedAt: number;
  windowResetAt: number | null;
  lastSyncedAt: number | null;
  isLockedOut: boolean;
  lockoutRemainingSecs: number;
  canSyncManual: boolean;
  canSyncAuto: boolean;
  blockReason: string | null;
}

export interface MerchantSyncResult {
  league: string;
  fetchedCount: number;
  newlyArchivedCount: number;
  budget: MerchantBudgetStatus;
  syncedAt: number;
  warning: string | null;
}

export interface MerchantDailyPoint {
  day: string;
  salesExalt: number;
  spentExalt: number;
  netExalt: number;
  salesCount: number;
  buyCount: number;
}

export interface MerchantCategoryMetric {
  category: string;
  salesExalt: number;
  salesDivine: number;
  count: number;
}

export interface MerchantAnalytics {
  league: string;
  divineToExalt: number;
  totalSalesExalt: number;
  totalSalesDivine: number;
  totalSpentExalt: number;
  totalSpentDivine: number;
  netProfitExalt: number;
  netProfitDivine: number;
  avgSaleExalt: number;
  avgSaleDivine: number;
  salesCount: number;
  purchasesCount: number;
  topSoldCategory: string | null;
  dailySeries: MerchantDailyPoint[];
  categoryBreakdown: MerchantCategoryMetric[];
}

export interface PurchaseCaptureTriggerPayload {
  parsedItem: RichItemMetadata | null;
  rawError: string | null;
  targetWindow: "hud" | "main" | string;
}

export interface ClipboardStashScanPayload {
  success: boolean;
  itemName: string | null;
  stackSize: number;
  tabName: string;
  message: string;
}

export type StashPresetName =
  | "Player Stash"
  | "Player + Merchant Stash"
  | "Merchant Stash Only";

export type StashTrackingMode = "quantities" | "unit_prices_only";
export type StashOverlayCurrencyMode = "auto" | "divine" | "exalt";
export type StashOverlayPriceBasis = "unit" | "stack";

export interface StashTabConfig {
  league: string;
  tabKey: string;
  displayName: string;
  enabled: boolean;
  skipped: boolean;
  sentinelTag: string;
  trackingMode: StashTrackingMode | string;
  sortOrder: number;
  updatedAt: number;
}

export interface StashLayoutOverride {
  tabKey: string;
  subTab: string;
  slotId: string;
  nx: number;
  ny: number;
  nw: number;
  nh: number;
  itemName: string;
  hidden?: boolean;
  updatedAt: number;
}

export interface StashTabMicroOffset {
  resolutionKey: string;
  tabKey: string;
  dx: number;
  dy: number;
  dw: number;
  dh: number;
  updatedAt: number;
}

export interface StashSyncProgress {
  current: number;
  total: number;
  tabName: string;
  stage: "player_tab" | "merchant" | "valuing" | "done" | string;
  message: string;
}

export interface StashSetupConfig {
  league: string;
  presetName: StashPresetName | string;
  trackingMode: StashTrackingMode | string;
  sentinelFilterMode: "per_tab_sentinel" | "all_public" | "sentinel_buyout" | "tab_names" | string;
  sentinelNotePattern: string;
  includedTabs: string[];
  excludedTabs: string[];
  tabGridTypes: Record<string, 12 | 24>;
  tabConfigs: StashTabConfig[];
  overlayCurrencyMode: StashOverlayCurrencyMode | string;
  overlayPriceBasis: StashOverlayPriceBasis | string;
  stashAutoDetect: boolean;
  autoRefreshOnZone: boolean;
  usePoe2scoutUniques: boolean;
  useListedPriceFallback: boolean;
  setupCompleted: boolean;
  updatedAt: number;
}

export interface StashSnapshotSummary {
  id: number;
  accountName: string;
  league: string;
  presetName: string;
  capturedAt: number;
  totalValueExalt: number;
  totalValueDivine: number;
  divineToExalt: number;
  itemCount: number;
  tabCount: number;
  fetchedCount: number;
  totalMatches: number;
  providerSummary: string;
  isSessionBaseline: boolean;
}

export interface StashSnapshotItemRecord {
  id: number;
  snapshotId: number;
  itemFingerprint: string;
  tabName: string;
  stashKind: "player" | "merchant" | string;
  specialtyTabKey: string;
  x: number;
  y: number;
  w: number;
  h: number;
  name: string;
  baseType: string;
  rarity: string;
  category: string;
  iconUrl: string;
  stackSize: number;
  unitValueExalt: number;
  unitValueDivine: number;
  totalValueExalt: number;
  totalValueDivine: number;
  priceSource: string;
  listedPriceText: string;
  itemJson: string;
}

export interface StashCategoryBreakdown {
  category: string;
  totalValueExalt: number;
  totalValueDivine: number;
  itemCount: number;
}

export interface StashAvailableTabMeta {
  tabName: string;
  stashKind: "player" | "merchant" | string;
  specialtyTabKey: string;
  included: boolean;
  itemCount: number;
  totalValueExalt: number;
  totalValueDivine: number;
}

export interface StashSnapshotDetail {
  summary: StashSnapshotSummary;
  items: StashSnapshotItemRecord[];
  categoryBreakdown: StashCategoryBreakdown[];
  tabs: string[];
  availableTabs: StashAvailableTabMeta[];
  hasMerchantItems: boolean;
  hasPlayerItems: boolean;
  warning: string | null;
}

export interface StashSessionDelta {
  league: string;
  baselineSnapshotId: number | null;
  baselineCapturedAt: number | null;
  baselineValueExalt: number;
  latestSnapshotId: number | null;
  latestCapturedAt: number | null;
  latestValueExalt: number;
  latestValueDivine: number;
  deltaExalt: number;
  deltaDivine: number;
  elapsedSecs: number;
  exaltPerHour: number;
  divinePerHour: number;
}

export interface StashClipboardItemRecord {
  id: number;
  league: string;
  tabName: string;
  name: string;
  baseType: string;
  rarity: string;
  category: string;
  stackSize: number;
  iconUrl: string;
  itemJson: string;
  capturedAt: number;
}

export interface StashOverlayCalibration {
  resolutionKey: string;
  normX: number;
  normY: number;
  normWidth: number;
  normHeight: number;
  defaultGridSize: 12 | 24;
  updatedAt: number;
}

export interface ProjectedSlotRect {
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface StashHoverMask {
  tabKey: string;
  subTabKey: string;
  slotId: string;
  /** Bounds in the same normalized pane coordinates as the slot badges. */
  description: ProjectedSlotRect;
}

export interface StashOverlaySubTabOption {
  subTabKey: string;
  label: string;
  suppressOverlay?: boolean;
}

export interface StashOverlaySlotBadge {
  slotId: string;
  itemFingerprint: string;
  name: string;
  x: number;
  y: number;
  w: number;
  h: number;
  nx: number;
  ny: number;
  nw: number;
  nh: number;
  stackSize: number;
  unitValueExalt: number | null;
  unitValueDivine: number | null;
  ownedQuantity: number | null;
  totalValueExalt: number;
  totalValueDivine: number;
  hasPrice: boolean;
  badgeText: string;
  displayCurrency: "divine" | "exalt" | "none" | string;
  highValueGlow: boolean;
  tier: "unpriced" | "muted" | "standard" | "high" | "divine" | string;
  rarity: string;
  hidden?: boolean;
  gridRect?: ProjectedSlotRect;
}

export interface StashOverlayTabSummary {
  tabKey: string;
  tabName: string;
  layoutKind: "specialty" | "grid" | string;
  stashKind: "player" | "merchant" | string;
  iconUrl: string;
  gridSize: 12 | 24;
  aspectRatio: number;
  measuredFromScreenshot: boolean;
  devRefFile: string;
  subTabs: StashOverlaySubTabOption[];
  activeSubTab: string;
  suppressOverlay?: boolean;
  hasSyncedQuantities: boolean;
  itemCount: number;
  totalValueExalt: number;
  totalValueDivine: number;
  topItemName: string | null;
  topItemBadge: string | null;
  slots: StashOverlaySlotBadge[];
  hiddenSlots?: StashOverlaySlotBadge[];
}

export type FrameClassification = "specialty" | "regular_empty" | "non_stash" | string;

export interface AutoDetectStatus {
  enabled: boolean;
  detectedTabKey: string | null;
  detectedSubTab: string | null;
  confidence: number;
  stashVisibleOnScreen: boolean;
  frameClassification?: FrameClassification;
  regularEmptyScore?: number;
  regularGridScore?: number;
  negativeFpScore?: number;
  suppressionReason?: string | null;
  pausedReason?: string | null;
  negativeSampleCount?: number;
  isCalibrated?: boolean;
  isBlackFrame?: boolean;
  meanLuma?: number;
  manualOverrideRemainingSecs?: number;
  frameWarning?: string | null;
  hysteresisState?: string;
  customFingerprintTabs?: string[];
  updatedAt: number;
}

export interface TabMatchCandidate {
  tabKey: string;
  tabName: string;
  similarity: number;
  trimmedError: number;
  correlation: number;
  usedCustomFingerprint: boolean;
  offsetDxPx: number;
  offsetDyPx: number;
}

export interface TabDetectorDiagnostics {
  poeDetected: boolean;
  poeForeground: boolean;
  poeWindowTitle: string | null;
  autoDetectEnabled: boolean;
  autoDetectRunning: boolean;
  hudExcludedFromCapture: boolean;
  captureExclusionWarning: string | null;
  resolutionKey: string;
  isCalibrated?: boolean;
  capturedRect: GameRect | null;
  meanLuma: number;
  lumaStd: number;
  isBlackFrame: boolean;
  frameWarning: string | null;
  thumbnailDataUrl: string | null;
  activeThreshold: number;
  frameClassification?: FrameClassification;
  regularEmptyScore?: number;
  regularGridScore?: number;
  negativeFpScore?: number;
  suppressionReason?: string | null;
  pausedReason?: string | null;
  negativeSampleCount?: number;
  topCandidates: TabMatchCandidate[];
  matchedTabKey: string | null;
  matchedSubTabKey: string | null;
  chromePass?: boolean;
  chromeReason?: string | null;
  hysteresisState: string;
  manualOverrideRemainingSecs: number;
  customFingerprintTabs: string[];
  updatedAt: number;
}

export interface CapturedFingerprintResult {
  tabKey: string;
  resolutionKey: string;
  patchCount: number;
  meanLuma: number;
  capturedAt: number;
  customFingerprintTabs: string[];
}

export interface CapturedNegativeFingerprintResult {
  id: number;
  label: string;
  resolutionKey: string;
  patchCount: number;
  meanLuma: number;
  negativeSampleCount: number;
  capturedAt: number;
}

export interface AutoCalibrationResult {
  matchedTabKey: string;
  matchedTabName: string;
  matchedSubTabKey: string | null;
  similarity: number;
  resolutionKey: string;
  beforeRect: StashOverlayCalibration;
  afterRect: StashOverlayCalibration;
  pixelDeltaX: number;
  pixelDeltaY: number;
  pixelDeltaW: number;
  pixelDeltaH: number;
  thumbnailDataUrl: string | null;
  elapsedMs: number;
}

export interface StashOverlayPayload {
  visible: boolean;
  calibrationMode: boolean;
  resolutionKey: string;
  calibration: StashOverlayCalibration;
  isCalibrated?: boolean;
  tabMicroOffsets?: Record<string, StashTabMicroOffset>;
  activeTab: string | null;
  activeSubTab: string | null;
  currencyMode: StashOverlayCurrencyMode | string;
  priceBasis: StashOverlayPriceBasis | string;
  divineToExalt: number;
  economyUpdatedAt: number | null;
  autoDetect: AutoDetectStatus;
  tabs: StashOverlayTabSummary[];
  snapshotCapturedAt: number | null;
}

// ---------------------------------------------------------------------------
// Slice 3: Full PoE 2 Clipboard Parser, Static Trade Sync, Price Check & History
// ---------------------------------------------------------------------------

export interface WeaponCombatStats {
  physicalDps: number;
  elementalDps: number;
  chaosDps: number;
  totalDps: number;
  attacksPerSecond: number;
  critChance: number | null;
  reloadTime: number | null;
  physicalDpsQ20?: number | null;
  totalDpsQ20?: number | null;
  q20Applied?: boolean;
}

export interface DefenseStats {
  armour: number | null;
  evasion: number | null;
  energyShield: number | null;
  runicWard: number | null;
  blockChance: number | null;
  spirit: number | null;
  armourQ20?: number | null;
  evasionQ20?: number | null;
  energyShieldQ20?: number | null;
  runicWardQ20?: number | null;
  q20Applied?: boolean;
}

export interface WaystoneStats {
  tier: number | null;
  revives: number | null;
  itemRarity: number | null;
  packSize: number | null;
  monsterRarity?: number | null;
  monsterEffectiveness?: number | null;
  waystoneDropChance: number | null;
  monsterLevel?: number | null;
  magicMonsters: number | null;
  rareMonsters: number | null;
  monsterMagicPackSize?: number | null;
  delirious?: number | null;
  remainingUses: number | null;
  ambiguousFields?: string[];
}

export interface PendingParenthesizedCandidate {
  sectionIndex: number;
  insertBeforeModCount: number;
  group: string;
  headerSeq: number;
  rawLine: string;
}

export interface ModRollRange {
  min: number;
  max: number;
}

export type StatValueCapability =
  | "presenceOnly"
  | "numeric"
  | "optionOnly"
  | "numericAndOption";

export interface StatOptionEntry {
  id: string | number;
  text: string;
}

export type StatMatchProvenance = "sameGroup" | "fallback" | "unresolved";

export interface RollTarget {
  kind: "single" | "midpoint";
  firstToken: number;
  lastToken: number;
}

export interface StatAlternativeMatch {
  rollTarget?: RollTarget | null;
  statId: string;
  explicitStatId?: string | null;
  statText: string;
  group: string;
  scope?: string | null;
  valueCapability?: StatValueCapability;
  options?: StatOptionEntry[];
}

export interface ParsedItemMod {
  rollTarget?: RollTarget | null;
  cultivated?: boolean;
  mutated?: boolean;
  sanctified?: boolean;
  key: string;
  text: string;
  rawText: string;
  group:
    | "implicit"
    | "explicit"
    | "enchant"
    | "rune"
    | "fractured"
    | "desecrated"
    | "crafted"
    | "skill"
    | string;
  isBonded: boolean;
  unscalable?: boolean;
  affixKind: "Prefix" | "Suffix" | string | null;
  tier: number | null;
  maxTier?: number | null;
  modLevel?: number | null;
  modName: string | null;
  tags: string[];
  values: number[];
  primaryValue: number | null;
  rollRanges: ModRollRange[];
  rollPercentile?: number | null;
  statId: string | null;
  matchedGroup?: string | null;
  matchProvenance?: StatMatchProvenance;
  explicitStatId: string | null;
  statText: string | null;
  negated: boolean;
  valueCapability?: StatValueCapability;
  capturedText?: string | null;
  ambiguousMatches?: StatAlternativeMatch[];
  statOptions?: StatOptionEntry[];
  matchedOptionId?: string | number | null;
  /** Internal parser boundary fields (stripped / omitted in trade payloads). */
  _sectionIndex?: number;
  _headerSeq?: number;
  _hadReminderBefore?: boolean;
}

export interface ParsedPoe2Item extends TooltipState {
  _tooltipFooter?: Pick<TooltipState, "fractured" | "sanctified" | "mutated" | "cultivated" | "vaalUnique">;
  rawText: string;
  itemClass: string;
  tradeCategory: string | null;
  rarity: string;
  name: string;
  baseType: string;
  disc?: string | null;
  category: string;
  stackSize: number;
  maxStackSize: number | null;
  itemLevel: number | null;
  requiresLevel?: number | null;
  areaLevel: number | null;
  quality: number | null;
  qualityType: string | null;
  sockets: number | null;
  socketedRuneCount?: number;
  bondedRuneCount?: number;
  openAugmentSockets?: number | null;
  gemLevel: number | null;
  gemSockets: number | null;
  corrupted: boolean;
  twiceCorrupted: boolean;
  unidentified: boolean;
  unidentifiedTier?: number | null;
  mirrored: boolean;
  limitedTo: number | null;
  radius: string | null;
  weaponStats: WeaponCombatStats | null;
  defenseStats: DefenseStats | null;
  waystoneStats: WaystoneStats | null;
  grantedSkills: string[];
  properties: string[];
  requirements: string[];
  mods: ParsedItemMod[];
  flavourText: string[];
  note: string | null;
  richMeta: RichItemMetadata;
  /** Internal transient parser metadata for StatMatcher finalization. */
  _pendingParenthesizedCandidates?: PendingParenthesizedCandidate[];
  _tentativeFlavourMods?: ParsedItemMod[];
}

export interface TradeStaticStatus {
  statsLoaded: boolean;
  itemsLoaded: boolean;
  filtersLoaded?: boolean;
  statCount: number;
  baseTypeCount: number;
  uniqueCount: number;
  filterGroupCount?: number;
  statsFetchedAt: number | null;
  itemsFetchedAt: number | null;
  filtersFetchedAt?: number | null;
}

export interface QuickValuation {
  source: "poe.ninja" | "market" | string;
  unitExalt: number;
  unitDivine: number;
  unitChaos?: number | null;
  unitAnnul?: number | null;
  exaltPerDivine?: number | null;
  stackSize?: number;
  stackExalt: number;
  stackDivine: number;
  sparkline7d?: number[];
  change7dPercent?: number;
  volume24h?: number | null;
  fetchedAt?: number | null;
  category?: string;
  iconUrl: string;
  isExchangeFastPath: boolean;
}

export interface CombinedStatEntry {
  id: string;
  weight: number;
  label: string;
  memberValue?: number | null;
}

export interface CombinedModFilter {
  id: string;
  family: string;
  label: string;
  summaryText: string;
  memberModIndices: number[];
  mode: "weight" | "count" | string;
  countMin: number;
  totalValue: number;
  min: number | null;
  max: number | null;
  perStatMin: number | null;
  statEntries: CombinedStatEntry[];
  enabled: boolean;
  weightScore: number;
  valueReason: string;
  isSameStatMerge?: boolean;
  mergedTierLabel?: string | null;
  mergedScoreBreakdown?: string | null;
  score5?: number;
  mergedDisplayText?: string | null;
  singleStatId?: string | null;
  pseudoStatId?: string | null;
}

export interface PriceCheckModFilter {
  statId: string;
  explicitStatId: string | null;
  useExplicitStat: boolean;
  enabled: boolean;
  min: number | null;
  max: number | null;
  option?: string | number | null;
  valueCapability?: StatValueCapability;
  ambiguousMatches?: StatAlternativeMatch[];
  statOptions?: StatOptionEntry[];
  sourceModIndex?: number | null;
  isFracturedTwin?: boolean;
}

export type PriceCheckTriState = "any" | "no" | "yes";
export type PriceCheckSaleMode = "available" | "securable" | "onlineleague" | "any";

export type PriceCheckListedAge = "" | "1hour" | "1day" | "1week";

export interface PriceCheckFilterState {
  matchBaseType: boolean;
  rarityFilter: string | null;
  minItemLevel: number | null;
  maxItemLevel?: number | null;
  minRequiresLevel?: number | null;
  maxRequiresLevel?: number | null;
  minQuality: number | null;
  maxQuality?: number | null;
  minDps: number | null;
  maxDps?: number | null;
  minPdps: number | null;
  maxPdps?: number | null;
  minEdps: number | null;
  maxEdps?: number | null;
  minAps?: number | null;
  maxAps?: number | null;
  minCrit?: number | null;
  maxCrit?: number | null;
  minArmour: number | null;
  maxArmour?: number | null;
  minEvasion: number | null;
  maxEvasion?: number | null;
  minEnergyShield: number | null;
  maxEnergyShield?: number | null;
  minRunicWard: number | null;
  maxRunicWard?: number | null;
  minBlock: number | null;
  maxBlock?: number | null;
  minSpirit: number | null;
  maxSpirit?: number | null;
  minSockets: number | null;
  maxSockets?: number | null;
  minWaystoneTier: number | null;
  maxWaystoneTier?: number | null;
  minWaystoneRevives: number | null;
  maxWaystoneRevives?: number | null;
  minWaystoneIir: number | null;
  maxWaystoneIir?: number | null;
  minWaystonePackSize: number | null;
  maxWaystonePackSize?: number | null;
  minWaystoneMonsterRarity?: number | null;
  maxWaystoneMonsterRarity?: number | null;
  minWaystoneMonsterEffectiveness?: number | null;
  maxWaystoneMonsterEffectiveness?: number | null;
  minWaystoneDropChance?: number | null;
  maxWaystoneDropChance?: number | null;
  minGemLevel: number | null;
  maxGemLevel?: number | null;
  maxGemSockets?: number | null;
  sanctified?: PriceCheckTriState;
  mirrored?: PriceCheckTriState;
  minGemSockets: number | null;
  corrupted: PriceCheckTriState;
  twiceCorrupted: PriceCheckTriState;
  fractured?: PriceCheckTriState;
  identified?: PriceCheckTriState;
  minUnidentifiedTier?: number | null;
  maxUnidentifiedTier?: number | null;
  saleMode: PriceCheckSaleMode;
  listedAge?: PriceCheckListedAge | null;
  mods: PriceCheckModFilter[];
  combinedMods?: CombinedModFilter[];
}

export type CouldValueTier =
  | "High Potential"
  | "Decent / Sellable"
  | "Crafting Base"
  | "Niche / Check"
  | "Likely Low Value";

export interface ModScoreDetail {
  modIndex: number;
  filterIndex: number | null;
  weight: number;
  score5?: number;
  autoSelected: boolean;
  reason: string | null;
  isRedundantWithAggregate: boolean;
  isDeadMod: boolean;
  discreteExactMin: boolean;
}

export interface AutoSelectPropertySuggestion {
  key: string;
  label: string;
  minValue: number;
  reason: string;
}

export interface CouldValueSignal {
  tier: CouldValueTier | string;
  score: number;
  reasons: string[];
  selectedModIndices: number[];
  selectedProperties: AutoSelectPropertySuggestion[];
  modScores: ModScoreDetail[];
  combinedMods?: CombinedModFilter[];
  propertyScores?: Record<string, number>;
}

export interface WaystoneModDangerMatch {
  modIndex: number;
  modId: string;
  label: string;
  severity: "Deadly" | "Caution" | "Annoying" | "Bonus" | string;
  category: string;
  description: string;
}

export interface WaystoneDangerReport {
  isWaystone: boolean;
  deadlyCount: number;
  cautionCount: number;
  annoyingCount: number;
  bonusCount: number;
  matches: WaystoneModDangerMatch[];
}

export interface UnidentifiedUniqueCandidate {
  name: string;
  baseType: string;
  tradeCategory: string;
  disc?: string | null;
  iconUrl: string;
  iconUrls?: string[];
  priceExalt?: number | null;
  priceDivine?: number | null;
}

export interface PriceCheckCandidatesUpdatedPayload {
  requestId: string;
  league: string;
  sourceLocale: ClientLocale;
  revision: number;
  candidates: UnidentifiedUniqueCandidate[];
}

export interface AppraisalSale {
  related?: boolean;
  tradedAt: number;
  amount: number;
  currency: "divine" | "exalt";
  itemJson: string;
}

export interface QuickPriceCheckResult {
  appraisalSales?: AppraisalSale[];
  appraisalExaltPerDivine?: number | null;
  supportedMiscFilters?: string[];
  supportedMapFilters?: string[];
  requestId?: string;
  exchangeUnavailable: boolean;
  canUseWeightedSum: boolean;
  league: string;
  parsedItem: ParsedPoe2Item;
  suggestedFilters: PriceCheckFilterState;
  couldValue: CouldValueSignal;
  waystoneDanger: WaystoneDangerReport | null;
  autoSelectEnabled: boolean;
  quickValuation: QuickValuation | null;
  shouldAutoSearch: boolean;
  staticDataReady: boolean;
  iconUrl: string;
  unidentifiedUniqueCandidates?: UnidentifiedUniqueCandidate[];
  sourceLocale?: ClientLocale;
  market?: TradeMarket | string;
  localeWarning?: string | null;
}

export interface PriceCheckSearchRequest {
  league: string;
  parsedItem: ParsedPoe2Item;
  filters: PriceCheckFilterState;
  saveHistory: boolean;
  sourceLocale?: ClientLocale;
}

export interface PriceCheckStats {
  minExalt: number | null;
  p25Exalt: number | null;
  medianExalt: number | null;
  p75Exalt: number | null;
  maxExalt: number | null;
  meanExalt: number | null;
  minDivine: number | null;
  p25Divine: number | null;
  medianDivine: number | null;
  p75Divine: number | null;
  maxDivine: number | null;
  meanDivine: number | null;
  divineToExalt: number | null;
  pricedCount: number;
  excludedOutlierCount?: number;
}

export interface ListingGroupScore {
  groupIndex: number;
  activeWeightOrdinal: number;
  score: number | null;
  source: "server_sum" | "local_computed" | "unavailable" | string;
  serverSum?: number | null;
  localItemTotal?: number | null;
  hasStackedOverlap?: boolean;
}

export interface TradeListingRow {
  id: string;
  itemName?: string;
  baseType?: string;
  rarity?: string;
  priceAmount: number;
  priceCurrency: string;
  valueExalt: number | null;
  valueDivine: number | null;
  indexedAt: string;
  accountName: string;
  onlineStatus: string | null;
  isMerchant: boolean;
  goldFee: number | null;
  whisper: string | null;
  itemLevel: number | null;
  itemQuality: number | null;
  socketCount?: number | null;
  corrupted: boolean;
  twiceCorrupted: boolean;
  iconUrl: string;
  weightedScore?: number | null;
  weightedScoreSource?: "server_sum" | "local_computed" | "unavailable" | string | null;
  weightedGroupScores?: ListingGroupScore[];
  itemJson: string;
}

export interface PriceCheckSearchResponse {
  league: string;
  queryId: string;
  tradeUrl: string;
  totalMatches: number;
  fetchedCount: number;
  stats: PriceCheckStats;
  listings: TradeListingRow[];
  resolvedIconUrl: string;
  queryJson: string;
  warning: string | null;
  rateLimited?: boolean;
  retryAfterSecs?: number | null;
}

export interface PriceCheckHistoryRecord {
  id: number;
  league: string;
  itemName: string;
  baseType: string;
  rarity: string;
  iconUrl: string;
  itemLevel: number | null;
  minExalt: number | null;
  medianExalt: number | null;
  meanExalt: number | null;
  medianDivine: number | null;
  listingCount: number;
  tradeUrl: string;
  parsedItemJson: string;
  queryJson: string;
  checkedAt: number;
}

// ---------------------------------------------------------------------------
// Slice 4: Complex Query Builder & WebSocket Live Search
// ---------------------------------------------------------------------------

export interface TradeFilterOptionSchema {
  id: string | null;
  text: string;
}

export interface TradeFilterFieldSchema {
  id: string;
  text: string;
  minMax: boolean;
  fullSpan: boolean;
  inputPlaceholder: string | null;
  options: TradeFilterOptionSchema[];
}

export interface TradeFilterGroupSchema {
  id: string;
  title: string;
  filters: TradeFilterFieldSchema[];
}

export interface TradeCatalogStat {
  id: string;
  text: string;
  group: string;
  aliases?: string[];
  valueCapability?: StatValueCapability;
  isInternalDnt?: boolean;
  options?: StatOptionEntry[];
}

export interface TradeCatalogItem {
  baseType: string;
  name: string | null;
  disc?: string | null;
  tradeCategory: string;
  groupLabel: string;
  isUnique: boolean;
}

export interface TradeCatalogPayload {
  status: TradeStaticStatus;
  filters: TradeFilterGroupSchema[];
  stats: TradeCatalogStat[];
  items: TradeCatalogItem[];
}

export type StatCombinatorType = "and" | "not" | "if" | "count" | "weight" | "weight2";

export interface ComplexFilterValue {
  min?: number | null;
  max?: number | null;
  option?: string | null;
  input?: string | null;
}

export interface ComplexFilterGroup {
  disabled: boolean;
  filters: Record<string, ComplexFilterValue>;
}

export interface ComplexStatFilterRow {
  id: string;
  min?: number | null;
  max?: number | null;
  weight?: number | null;
  option?: unknown;
  disabled: boolean;
}

export interface ComplexStatGroup {
  type: StatCombinatorType;
  min?: number | null;
  max?: number | null;
  disabled: boolean;
  filters: ComplexStatFilterRow[];
}

export interface ComplexQueryDocument {
  status: string;
  name?: string | null;
  typeName?: string | null;
  typeDiscriminator?: string | null;
  term?: string | null;
  filters: Record<string, ComplexFilterGroup>;
  stats: ComplexStatGroup[];
  sort: Record<string, string>;
  extraQueryFields?: Record<string, unknown>;
}

export interface AutoRelaxChange {
  path: string;
  label: string;
  before: number;
  after: number;
}

export interface AutoRelaxResult {
  relaxPct: number;
  relaxedQuery: ComplexQueryDocument;
  changes: AutoRelaxChange[];
}

export interface ComplexQuerySearchRequest {
  league: string;
  query: ComplexQueryDocument;
  savedQueryId?: number | null;
  sourceLocale?: ClientLocale;
}

export interface ComplexQuerySearchResponse {
  league: string;
  queryId: string;
  tradeUrl: string;
  totalMatches: number;
  fetchedCount: number;
  stats: PriceCheckStats;
  listings: TradeListingRow[];
  queryJson: string;
  hasWeightedGroups: boolean;
  requiresAuthHint: boolean;
  warning: string | null;
  sourceLocale?: ClientLocale;
}

export interface SavedQueryFolderRecord {
  id: number;
  name: string;
  sortOrder: number;
  createdAt: number;
}

export interface SavedQueryRecord {
  id: number;
  folderId: number | null;
  name: string;
  league: string;
  description: string;
  queryJson: string;
  autoRelaxPct: number;
  liveEnabled: boolean;
  soundEnabled: boolean;
  pollFallbackEnabled: boolean;
  lastRunAt: number | null;
  createdAt: number;
  updatedAt: number;
}

export interface SaveQueryInput {
  id?: number | null;
  folderId?: number | null;
  name: string;
  league: string;
  description?: string;
  queryJson: string;
  autoRelaxPct?: number;
  liveEnabled?: boolean;
  soundEnabled?: boolean;
  pollFallbackEnabled?: boolean;
}

export type LiveSearchStatusCode =
  | "connecting"
  | "connected"
  | "reconnecting"
  | "polling"
  | "auth_required"
  | "cloudflare_blocked"
  | "rate_limited"
  | "error"
  | "stopped";

export interface LiveSearchSubscriptionState {
  queryId: number;
  queryName: string;
  league: string;
  mode: "websocket" | "polling" | string;
  status: LiveSearchStatusCode;
  statusCodeLabel: string;
  message: string | null;
  tradeQueryId: string | null;
  tradeUrl: string | null;
  alertsCount: number;
  reconnectAttempt: number;
  pollFallbackEnabled: boolean;
  soundEnabled: boolean;
  updatedAt: number;
}

export interface LiveSearchAlertRecord {
  id: number;
  queryId: number | null;
  queryName: string;
  league: string;
  itemId: string;
  itemName: string;
  baseType: string;
  rarity: string;
  iconUrl: string;
  priceAmount: number;
  priceCurrency: string;
  valueExalt: number | null;
  valueDivine: number | null;
  accountName: string;
  whisper: string | null;
  isSecurable: boolean;
  weightedScore: number | null;
  itemJson: string;
  seen: boolean;
  receivedAt: number;
}

export interface OpenComplexQueryEventPayload {
  queryJson: string;
  suggestedName?: string | null;
  sourceLocale?: ClientLocale | null;
  league?: string | null;
}

// ---------------------------------------------------------------------------
// Slice 5: Unified Client.txt Engine, Mapping Analytics, Campaign & Trade Companion
// ---------------------------------------------------------------------------

export interface ClientLogStatus {
  configuredPath: string;
  fileExists: boolean;
  fileSizeBytes: number;
  watching: boolean;
  lastEventAt: number | null;
  eventsProcessed: number;
  lastZoneName: string | null;
}

export interface ImportTodayResult {
  todayDate: string;
  linesScanned: number;
  eventsParsed: number;
  mapRunsImported: number;
  campaignSplitsImported: number;
  levelingEventsImported: number;
  whispersImported: number;
  detectedCharacter: string | null;
  truncatedByCap: boolean;
}

export interface RegexTestResult {
  valid: boolean;
  matched: boolean;
  error: string | null;
}

export interface MappingSessionRecord {
  id: number;
  league: string;
  characterName: string;
  startedAt: number;
  endedAt: number | null;
  active: boolean;
  startStashSnapshotId: number | null;
  latestStashSnapshotId: number | null;
  notes: string;
  activeElapsedSecs?: number;
  lastActiveAt?: number | null;
}

export interface MapRunRecord {
  id: number;
  sessionId: number;
  league: string;
  characterName: string;
  mapName: string;
  areaCode: string;
  areaLevel: number;
  zoneKind: "hideout" | "town" | "campaign" | "map" | "pinnacle" | string;
  startedAt: number;
  endedAt: number | null;
  durationSecs: number;
  hideoutSecs: number;
  deaths: number;
  netCurrencyExalt: number | null;
  netCurrencyDivine: number | null;
  stashStartSnapshotId: number | null;
  stashEndSnapshotId: number | null;
}

export interface DetectedCharacterProfile {
  characterName: string;
  className: string | null;
  level: number | null;
  lastZoneName: string | null;
  updatedAt: number;
}

export interface LiveMappingStateSnapshot {
  locationKind: "idle" | "hideout" | "town" | "campaign" | "map" | "pinnacle" | string;
  gamePhase?: GamePhase;
  currentZoneName: string | null;
  currentAreaCode: string | null;
  currentAreaLevel: number | null;
  zoneEnteredAt: number | null;
  activeRunId: number | null;
  activeRunMapName: string | null;
  activeRunStartedAt: number | null;
  activeRunElapsedSecs: number;
  activeRunHideoutSecs: number;
  activeRunDeaths: number;
  activeRunInHideout: boolean;
  activeSessionId: number | null;
  isPoE2Running?: boolean;
  sessionPaused?: boolean;
  sessionPauseReason?: "offline" | "idle" | string | null;
  activeSessionElapsedSecs?: number;
  snapshotGeneratedAt?: number;
}

export interface MappingSummaryMetrics {
  mapsCompleted: number;
  activeMapCount: number;
  mapsPerHour: number;
  avgMapSecs: number;
  totalMapSecs: number;
  totalHideoutSecs: number;
  sessionElapsedSecs: number;
  totalDeaths: number;
  hideoutPct: number;
  netCurrencyExalt: number | null;
  netCurrencyDivine: number | null;
  currencyExaltPerHour: number | null;
  currencyDivinePerHour: number | null;
}

export interface CampaignSplitsSummary {
  zonesVisited: number;
  totalCampaignSecs: number;
  avgZoneSecs: number;
  totalDeaths: number;
}

export interface LevelingSplitRow {
  id: number;
  characterName: string;
  className: string;
  level: number;
  zoneName: string;
  splitSecs: number | null;
  elapsedSecs: number;
  recordedAt: number;
}

export interface LevelingSummaryMetrics {
  levelsLogged: number;
  highestLevel: number | null;
  avgSecsPerLevel: number | null;
  fastestSplitSecs: number | null;
  totalElapsedSecs: number;
}

export interface CharacterChoiceSummary {
  characterName: string;
  className: string | null;
  level: number | null;
  levelRowCount: number;
  lastSeenAt: number;
  canPin: boolean;
  canRemove: boolean;
  unverified: boolean;
  isDisqualified: boolean;
}

export interface MappingDashboardPayload {
  league: string;
  liveState: LiveMappingStateSnapshot;
  characterProfile: DetectedCharacterProfile | null;
  pinnedCharacterName: string | null;
  characterChoices: CharacterChoiceSummary[];
  removedCharacterNames: string[];
  pinConflict: boolean;
  identityRevision: number;
  sessions: MappingSessionRecord[];
  selectedSession: MappingSessionRecord | null;
  mappingSummary: MappingSummaryMetrics;
  mapRuns: MapRunRecord[];
  campaignSummary: CampaignSplitsSummary;
  campaignRuns: MapRunRecord[];
  levelingSummary: LevelingSummaryMetrics;
  levelingSplits: LevelingSplitRow[];
}

export interface CampaignRouteMeta {
  id: string;
  name: string;
  isBuiltin: boolean;
  actCount: number;
  zoneCount: number;
}

export interface CampaignStatePayload {
  routeId: string;
  routes: CampaignRouteMeta[];
  data: CampaignGuideData;
  selectedActId: string;
  selectedZoneId: string;
  liveZoneId: string | null;
  stickyActId: string | null;
  stickyZoneId: string | null;
  inTownZoneId: string | null;
  inTownZoneName: string | null;
  lastAutoAdvancedZone: string | null;
  lastAutoAdvancedAt: number | null;
  visitedZoneIds: string[];
  completedStepIds: Record<string, boolean>;
  autoAdvanceEnabled: boolean;
}

export type TradeWhisperAction =
  | "invite"
  | "trade"
  | "busy"
  | "thanks"
  | "kick"
  | "item"
  | "re_whisper";

export interface TradeWhisperRecord {
  id: number;
  direction: "incoming" | "outgoing" | string;
  playerName: string;
  guild: string;
  itemName: string;
  priceAmount: number | null;
  priceCurrency: string;
  league: string;
  stashTab: string;
  stashX: number | null;
  stashY: number | null;
  rawMessage: string;
  status: "active" | "done" | "dismissed" | string;
  inHideout: boolean;
  receivedAt: number;
}

export interface TradeWhisperFilter {
  direction?: "all" | "incoming" | "outgoing";
  status?: "all" | "active" | "done" | "dismissed";
  search?: string;
  limit?: number;
}

export interface TradeActionCopyResult {
  copiedText: string;
  actionLabel: string;
}

export interface PurchasePrefillDraft {
  itemName: string;
  itemBaseType?: string;
  itemCategory?: string;
  rarity?: string;
  priceAmount?: number | null;
  priceCurrency?: string | null;
  counterparty?: string;
  notes?: string;
}

// ---------------------------------------------------------------------------
// Slice 6: Waystone Danger Regex Builder, PoE 2 Cheat Sheets & OBS WebSocket v5
// ---------------------------------------------------------------------------

export type WaystoneTriState = "any" | "only" | "exclude";
export type WaystoneRarityFilter = "any" | "normal" | "magic" | "rare";
export type WaystoneWantMode = "any" | "all";

export interface WaystoneExtraFields {
  minTier?: number | null;
  maxTier?: number | null;
  minRevives?: number | null;
  maxRevives?: number | null;
  maxIir?: number | null;
  maxPackSize?: number | null;
  minMonsterRarity?: number | null;
  maxMonsterRarity?: number | null;
  minMonsterEffectiveness?: number | null;
  maxMonsterEffectiveness?: number | null;
  maxWaystoneChance?: number | null;
  corrupted?: WaystoneTriState;
  unidentified?: WaystoneTriState;
  delirious?: WaystoneTriState;
  overrunByAbyss?: WaystoneTriState;
  rarity?: WaystoneRarityFilter;
  wantMode?: WaystoneWantMode;
}

export interface WaystoneStarterPreset extends WaystoneExtraFields {
  id: string;
  name: string;
  description: string;
  avoidModIds: string[];
  wantModIds: string[];
  minIir: number | null;
  minPackSize: number | null;
  minWaystoneChance: number | null;
}

export interface WaystoneModDefinition {
  id: string;
  label: string;
  statIds: string[];
  matchPatterns: string[];
  regexToken: string;
  compactGroup?: string | null;
  compactPrefix?: string | null;
  compactSuffix?: string | null;
  compactPart?: string | null;
  kind: "avoid" | "want" | string;
  severity: "Deadly" | "Caution" | "Annoying" | "Bonus" | string;
  category: string;
  availability?: "current" | "legacy" | string | null;
  description: string;
}

export interface WaystoneCatalog {
  version: string;
  game: string;
  maxChars: number;
  starterPresets: WaystoneStarterPreset[];
  mods: WaystoneModDefinition[];
}

export interface WaystoneRegexSelection {
  avoidModIds: string[];
  wantModIds: string[];
  customInclude: string;
  customExclude: string;
  minIir: number | null;
  minPackSize: number | null;
  minWaystoneChance: number | null;
  minTier: number | null;
  maxTier: number | null;
  minRevives: number | null;
  maxRevives: number | null;
  maxIir: number | null;
  maxPackSize: number | null;
  minMonsterRarity: number | null;
  maxMonsterRarity: number | null;
  minMonsterEffectiveness: number | null;
  maxMonsterEffectiveness: number | null;
  maxWaystoneChance: number | null;
  corrupted: WaystoneTriState;
  unidentified: WaystoneTriState;
  delirious: WaystoneTriState;
  overrunByAbyss: WaystoneTriState;
  rarity: WaystoneRarityFilter;
  wantMode: WaystoneWantMode;
}

export type WaystoneRegexSelectionInput = Partial<WaystoneRegexSelection>;

export interface CompiledWaystoneClause {
  section: "avoid" | "want" | "props" | "status" | "custom" | string;
  key: string;
  text: string;
  pattern: string;
  negated: boolean;
  label: string;
}

export interface WaystoneSectionCounts {
  avoid: number;
  want: number;
  props: number;
  status: number;
  custom: number;
}

export interface WaystoneValidationError {
  field: string;
  message: string;
}

export interface CompiledWaystoneRegex {
  regex: string;
  charCount: number;
  utf16Len: number;
  maxChars: number;
  exceedsLimit: boolean;
  exceedsUtf16Limit: boolean;
  overageChars: number;
  savedChars: number;
  avoidClause: string | null;
  wantClause: string | null;
  numericClauses: string[];
  clauses: CompiledWaystoneClause[];
  sectionCounts: WaystoneSectionCounts;
  errors: WaystoneValidationError[];
  warning: string | null;
}

export interface WaystoneClauseOutcome {
  section: string;
  key: string;
  label: string;
  text: string;
  pattern: string;
  negated: boolean;
  passed: boolean;
  matchedText: string | null;
  matchedLine: string | null;
  lineNumber: number | null;
  reason: string;
}

export interface WaystoneTestResult {
  status: "match" | "excluded" | "invalid" | string;
  query: string;
  summary: string;
  error: string | null;
  firstFailure: WaystoneClauseOutcome | null;
  failures: WaystoneClauseOutcome[];
  clauses: WaystoneClauseOutcome[];
}

export interface WaystoneExampleItem {
  id: string;
  name: string;
  provenance: string;
  summary: string;
  tooltip: string;
}

export interface WaystoneRegexPresetRecord extends WaystoneRegexSelection {
  id: number;
  name: string;
  generatedRegex: string;
  charCount: number;
  createdAt: number;
  updatedAt: number;
  needsReview?: boolean;
  sidecarWarning?: string | null;
}

export interface UpsertWaystoneRegexPreset extends WaystoneRegexSelection {
  id: number | null;
  name: string;
  generatedRegex: string;
  charCount: number;
}

export interface CheatSheetSocketableEntry {
  id: string;
  name: string;
  kind: "Rune" | "Soul Core" | "Idol" | string;
  iconUrl: string;
  martialWeapon: string;
  armour: string;
  casterOrOther: string;
  notes: string;
}

export interface CheatSheetBossEntry {
  id: string;
  name: string;
  realm: string;
  entryKey: string;
  iconUrl: string;
  howToObtain: string;
  keyMechanics: string[];
  notableDrops: string[];
}

export interface CheatSheetItemStateEntry {
  id: string;
  title: string;
  badge: string;
  iconUrl: string;
  summary: string;
  bullets: string[];
}

export interface CheatSheetTabletEntry {
  id: string;
  name: string;
  mechanic: string;
  iconUrl: string;
  effect: string;
}

export interface CheatSheetOmenEntry {
  id: string;
  name: string;
  iconUrl: string;
  trigger: string;
  effect: string;
}

export interface CheatSheetEssenceEntry {
  id: string;
  name: string;
  domain: string;
  iconUrl: string;
  effect: string;
}

export interface CheatSheetsData {
  version: string;
  game: string;
  socketables: CheatSheetSocketableEntry[];
  pinnacleBosses: CheatSheetBossEntry[];
  itemStates: CheatSheetItemStateEntry[];
  tablets: CheatSheetTabletEntry[];
  omens: CheatSheetOmenEntry[];
  essences: CheatSheetEssenceEntry[];
}

export interface CheatSheetsPayload {
  data: CheatSheetsData;
  usingUserOverride: boolean;
  overrideDir: string;
}

export interface ObsRuntimeStatus {
  enabled: boolean;
  host: string;
  port: number;
  cooldownSecs: number;
  hasPassword: boolean;
  state: "disabled" | "ready" | "saved" | "offline" | "auth_failed" | "buffer_inactive" | "error" | string;
  obsVersion: string | null;
  replayBufferActive: boolean | null;
  lastTriggerAt: number | null;
  lastMessage: string | null;
}

export interface ObsTestResult {
  ok: boolean;
  state: string;
  obsVersion: string | null;
  replayBufferActive: boolean | null;
  replaySaved: boolean;
  message: string;
}
