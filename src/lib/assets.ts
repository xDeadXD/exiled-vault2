import { CAMPAIGN_REWARD_ICON_URLS } from "@/lib/campaignIcons";
import { POE2_ACT_MAP_BACKGROUNDS } from "@/lib/classArt";
import { isTauriRuntime } from "@/lib/tauri";

/**
 * Curated, live-verified Path of Exile 2 official (`web.poecdn.com`) & `poe2db.tw` CDN artwork.
 * In Tauri desktop runtime, every URL routes through the hardened Rust `evasset` disk cache
 * (`app_data_dir/assets_cache/`). In Vite dev preview, it routes through `/ev-proxy/*`.
 */
export const POE2_CORE_CURRENCY_ICONS = {
  divine:
    "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvQ3VycmVuY3kvQ3VycmVuY3lNb2RWYWx1ZXMiLCJzY2FsZSI6MSwicmVhbG0iOiJwb2UyIn1d/2986e220b3/CurrencyModValues.png",
  exalt:
    "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvQ3VycmVuY3kvQ3VycmVuY3lBZGRNb2RUb1JhcmUiLCJzY2FsZSI6MSwicmVhbG0iOiJwb2UyIn1d/ad7c366789/CurrencyAddModToRare.png",
  chaos:
    "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvQ3VycmVuY3kvQ3VycmVuY3lSZXJvbGxSYXJlIiwic2NhbGUiOjEsInJlYWxtIjoicG9lMiJ9XQ/c0ca392a78/CurrencyRerollRare.png",
  annul:
    "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvQ3VycmVuY3kvQW5udWxsT3JiIiwic2NhbGUiOjEsInJlYWxtIjoicG9lMiJ9XQ/2daba8ccca/AnnullOrb.png",
  mirror:
    "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvQ3VycmVuY3kvQ3VycmVuY3lEdXBsaWNhdGUiLCJzY2FsZSI6MSwicmVhbG0iOiJwb2UyIn1d/26bc31680e/CurrencyDuplicate.png",
} as const;

export const POE2_ECONOMY_CATEGORY_ICONS: Record<string, string> = {
  currency: POE2_CORE_CURRENCY_ICONS.divine,
  essences:
    "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvQ3VycmVuY3kvRXNzZW5jZS9MaWZlRXNzZW5jZUxlc3NlciIsInNjYWxlIjoxLCJyZWFsbSI6InBvZTIifV0/fb88bb3951/LifeEssenceLesser.png",
  delirium:
    "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvTWFwcy9EZWxpcml1bUZyYWdtZW50Iiwic2NhbGUiOjEsInJlYWxtIjoicG9lMiJ9XQ/9298d81279/DeliriumFragment.png",
  breach:
    "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvQ3VycmVuY3kvQnJlYWNoL0JyZWFjaHN0b25lIiwic2NhbGUiOjEsInJlYWxtIjoicG9lMiJ9XQ/d60587d724/Breachstone.png",
  abyss:
    "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvQ3VycmVuY3kvQWJ5c3MvR25hd2VkSmF3Ym9uZSIsInNjYWxlIjoxLCJyZWFsbSI6InBvZTIifV0/6d343a5e8d/GnawedJawbone.png",
  "atziris-temple":
    "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvQ3VycmVuY3kvSW5jdXJzaW9uQ3JhZnRpbmdPcmJzL0luY3Vyc2lvbkdyZWF0ZXJWYWFsT3JiIiwic2NhbGUiOjEsInJlYWxtIjoicG9lMiJ9XQ/7ba6f79f63/IncursionGreaterVaalOrb.png",
  fragments:
    "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvUXVlc3RJdGVtcy9WYWFsR29sZGVuRmlndXJlS2V5Iiwic2NhbGUiOjEsInJlYWxtIjoicG9lMiJ9XQ/3973ea9ab1/VaalGoldenFigureKey.png",
  runes:
    "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvQ3VycmVuY3kvUnVuZXMvRmlyZVJ1bmVUaWVyMSIsInNjYWxlIjoxLCJyZWFsbSI6InBvZTIifV0/fdc8d95dd7/FireRuneTier1.png",
  ritual:
    "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvQ3VycmVuY3kvUml0dWFsL1Zvb2Rvb0tpbmdFZmZpZ3kiLCJzY2FsZSI6MSwicmVhbG0iOiJwb2UyIn1d/0b02c113cc/VoodooKingEffigy.png",
  "soul-cores":
    "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvQ3VycmVuY3kvU291bENvcmVzL1NvdWxDb3JlU3BlY2lhbEdsb3ZlcyIsInNjYWxlIjoxLCJyZWFsbSI6InBvZTIifV0/bfd1353fac/SoulCoreSpecialGloves.png",
  idols:
    "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvQ3VycmVuY3kvUml0dWFsL1JpdHVhbE1hamVzdGljQmVhc3RzIiwic2NhbGUiOjEsInJlYWxtIjoicG9lMiJ9XQ/db3cfd505d/RitualMajesticBeasts.png",
  "uncut-gems":
    "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvR2Vtcy9VbmN1dFNraWxsR2VtIiwic2NhbGUiOjEsInJlYWxtIjoicG9lMiJ9XQ/97f0ceba15/UncutSkillGem.png",
  expedition:
    "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvQ3VycmVuY3kvRXhwZWRpdGlvbjIvRXhwZWRpdGlvbkxvZ2Jvb2s1Iiwic2NhbGUiOjEsInJlYWxtIjoicG9lMiJ9XQ/841a5e9622/ExpeditionLogbook5.png",
  verisium:
    "https://assets.poe.ninja/poe2/items/stackablecurrency/refinedverisium.webp",
  forgemarks:
    "https://assets.poe.ninja/poe2/items/stackablecurrency/ezomytebossbloodvial.webp",
  gems:
    "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvR2Vtcy9OZXcvTmV3U3VwcG9ydC9MaW5lYWdlL0xpbmVhZ2VMaWZldGFwIiwic2NhbGUiOjEsInJlYWxtIjoicG9lMiJ9XQ/4d9a20ab28/LineageLifetap.png",
};

export const POE2_HERO_ART = {
  bannerGemling:
    "https://cdn.poe2db.tw/image/Art/2DArt/BaseClassIllustrations/GemlingAscendancy.webp",
  bannerMercenary:
    "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/mercenarybaseillustration.webp",
} as const;

export const POE2_CLASS_CRESTS = {
  mercenary:
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonMercenaryNormal.webp",
  monk: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonMonkNormal.webp",
  ranger:
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonRangerNormal.webp",
  sorceress:
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonSorceressNormal.webp",
  warrior:
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonWarriorNormal.webp",
  witch:
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonWitchNormal.webp",
} as const;

export const POE2_WORLDMAP_ASSETS = {
  waypointActive:
    "https://cdn.poe2db.tw/image/art/textures/interface/2d/2dart/uiimages/ingame/worldmap/areanodewaypointvisited.webp",
  areaNode:
    "https://cdn.poe2db.tw/image/art/textures/interface/2d/2dart/uiimages/ingame/worldmap/areanode.webp",
  townNode:
    "https://cdn.poe2db.tw/image/art/textures/interface/2d/2dart/uiimages/ingame/worldmap/areanodetown.webp",
  bossSkull:
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/WorldMap/WorldMapContentBoss.webp",
  bossUpgradeSkull:
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/WorldMap/WorldMapContentBossUpgrade.webp",
  actBossSkull:
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/WorldMap/WorldMapContentActBoss.webp",
  chest:
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/WorldMap/WorldMapContentChest.webp",
  treeOfSouls:
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/WorldMap/Act1/WorldMapContentTreeOfSouls.webp",
  renlyForge:
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/WorldMap/Act1/WorldMapContentRenlyForge.webp",
  ritual:
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/WorldMap/Act1/WorldMapContentRitual.webp",
  unaLute:
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/WorldMap/Act1/WorldMapContentUnaLute.webp",
} as const;

export const POE2_STASH_TAB_ICONS: Record<string, string> = {
  abyss:
    "https://cdn.poe2db.tw/image/art/textures/interface/2d/2dart/uiimages/ingame/worldmap/mapbuttonabysshub.webp",
  currency: POE2_CORE_CURRENCY_ICONS.divine,
  socketables: POE2_ECONOMY_CATEGORY_ICONS.runes,
  essence: POE2_ECONOMY_CATEGORY_ICONS.essences,
  breach:
    "https://cdn.poe2db.tw/image/art/2dart/uiimages/ingame/atlasscreen/atlasiconcontent/atlasiconcontentbreach.webp",
  delirium:
    "https://cdn.poe2db.tw/image/art/2dart/uiimages/ingame/atlasscreen/atlasiconcontent/atlasiconcontentdelirium.webp",
  ritual:
    "https://cdn.poe2db.tw/image/art/2dart/uiimages/ingame/atlasscreen/atlasiconcontent/atlasiconcontentritual.webp",
  fragments: POE2_ECONOMY_CATEGORY_ICONS.fragments,
  expedition:
    "https://cdn.poe2db.tw/image/art/2dart/uiimages/ingame/atlasscreen/atlasiconcontent/atlasiconcontentexpedition.webp",
  gems_overflow: POE2_ECONOMY_CATEGORY_ICONS["uncut-gems"],
};

export const POE2_NAMEPLATE_TEXTURES = {
  rareDouble: {
    left: "https://cdn.poe2db.tw/image/item/popup2/header-double-rare-left.webp",
    middle: "https://cdn.poe2db.tw/image/item/popup2/header-double-rare-middle.webp",
    right: "https://cdn.poe2db.tw/image/item/popup2/header-double-rare-right.webp",
  },
  rareSingle: {
    left: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/ItemsHeaderRareSingleLineLeft.webp",
    middle: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/ItemsHeaderRareSingleLineMiddle.webp",
    right: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/ItemsHeaderRareSingleLineRight.webp",
  },
  uniqueDouble: {
    left: "https://cdn.poe2db.tw/image/item/popup2/header-double-unique-left.webp",
    middle: "https://cdn.poe2db.tw/image/item/popup2/header-double-unique-middle.webp",
    right: "https://cdn.poe2db.tw/image/item/popup2/header-double-unique-right.webp",
  },
  uniqueSingle: {
    left: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/ItemsHeaderUniqueSingleLineLeft.webp",
    middle: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/ItemsHeaderUniqueSingleLineMiddle.webp",
    right: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/ItemsHeaderUniqueSingleLineRight.webp",
  },
  magic: {
    left: "https://cdn.poe2db.tw/image/item/popup2/header-magic-left.webp",
    middle: "https://cdn.poe2db.tw/image/item/popup2/header-magic-middle.webp",
    right: "https://cdn.poe2db.tw/image/item/popup2/header-magic-right.webp",
  },
  normal: {
    left: "https://cdn.poe2db.tw/image/item/popup2/header-normal-left.webp",
    middle: "https://cdn.poe2db.tw/image/item/popup2/header-normal-middle.webp",
    right: "https://cdn.poe2db.tw/image/item/popup2/header-normal-right.webp",
  },
  currency: {
    left: "https://cdn.poe2db.tw/image/item/popup2/header-currency-left.webp",
    middle: "https://cdn.poe2db.tw/image/item/popup2/header-currency-middle.webp",
    right: "https://cdn.poe2db.tw/image/item/popup2/header-currency-right.webp",
  },
  gem: {
    left: "https://cdn.poe2db.tw/image/item/popup2/header-gem-left.webp",
    middle: "https://cdn.poe2db.tw/image/item/popup2/header-gem-middle.webp",
    right: "https://cdn.poe2db.tw/image/item/popup2/header-gem-right.webp",
  },
} as const;

export const PREFETCH_CORE_ASSET_URLS: string[] = [
  ...Object.values(POE2_CORE_CURRENCY_ICONS),
  ...Object.values(POE2_ECONOMY_CATEGORY_ICONS),
  ...Object.values(POE2_STASH_TAB_ICONS),
  ...Object.values(POE2_NAMEPLATE_TEXTURES).flatMap((t) => [t.left, t.middle, t.right]),
  POE2_HERO_ART.bannerGemling,
  POE2_CLASS_CRESTS.mercenary,
  ...Object.values(POE2_WORLDMAP_ASSETS),
  ...Object.values(POE2_ACT_MAP_BACKGROUNDS),
  ...CAMPAIGN_REWARD_ICON_URLS,
];

const ALLOWED_HOSTS = new Set([
  "cdn.poe2db.tw",
  "web.poecdn.com",
  "poe.ninja",
  "assets.poe.ninja",
]);

/**
 * Validates that a remote asset URL uses strict HTTPS (no credentials or custom port)
 * on one of ExileVault II's allowed PoE 2 CDN hosts.
 */
export function isAllowedAssetUrl(rawUrl: string | null | undefined): boolean {
  if (!rawUrl) return false;
  const trimmed = rawUrl.trim();
  if (!trimmed) return false;
  const canonical = trimmed.startsWith("/gen/image/")
    ? `https://web.poecdn.com${trimmed}`
    : trimmed;
  let parsed: URL;
  try {
    parsed = new URL(canonical);
  } catch {
    return false;
  }
  if (parsed.protocol !== "https:") return false;
  if (parsed.username || parsed.password || parsed.port) return false;
  return ALLOWED_HOSTS.has(parsed.hostname.toLowerCase());
}

/**
 * Normalizes a raw PoE 2 asset URL and routes it through the hardened Rust `evasset`
 * local disk cache protocol in Tauri runtime, or the Vite dev proxy in browser preview.
 */
export function resolveAssetUrl(rawUrl: string | null | undefined): string | null {
  if (!rawUrl) return null;
  const trimmed = rawUrl.trim();
  if (!trimmed) return null;

  const canonical = trimmed.startsWith("/gen/image/")
    ? `https://web.poecdn.com${trimmed}`
    : trimmed;

  let parsed: URL;
  try {
    parsed = new URL(canonical);
  } catch {
    return null;
  }

  if (parsed.protocol !== "https:") return null;
  if (parsed.username || parsed.password || parsed.port) return null;
  const host = parsed.hostname.toLowerCase();
  if (!ALLOWED_HOSTS.has(host)) return null;

  if (isTauriRuntime()) {
    // Tauri v2 maps custom URI schemes on Windows WebView2 to http://<scheme>.localhost/
    const isWindows =
      typeof navigator !== "undefined" && /windows/i.test(navigator.userAgent);
    const origin = isWindows ? "http://evasset.localhost" : "evasset://localhost";
    return `${origin}/proxy?url=${encodeURIComponent(canonical)}`;
  }

  // Dev browser QA fallback through Vite dev proxy (zero CORS issues, real live assets)
  if (import.meta.env.DEV) {
    const pathAndQuery = `${parsed.pathname}${parsed.search}`;
    if (host === "cdn.poe2db.tw") return `/ev-proxy/poe2db${pathAndQuery}`;
    if (host === "web.poecdn.com") return `/ev-proxy/poecdn${pathAndQuery}`;
    if (host === "poe.ninja") return `/ev-proxy/poe-ninja${pathAndQuery}`;
    if (host === "assets.poe.ninja") return `/ev-proxy/ninja-assets${pathAndQuery}`;
  }

  return canonical;
}
