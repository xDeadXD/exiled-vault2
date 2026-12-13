import type { CampaignStep } from "@/types/app";

/**
 * Live-verified (HTTP 200) PoE2DB remote Quest Item & WorldMap icons for Campaign Guide
 * reward badges and Act Tracker HUD detour banners (zero local PoE art files; routed
 * through `AssetImage` -> `evasset://localhost` local disk cache).
 */
export const POE2_CAMPAIGN_REWARD_ICONS = {
  // Spirit Skulls (+30 / +30 / +40 Spirit = 100 Permanent Spirit)
  gembloomSkull:
    "https://cdn.poe2db.tw/image/Art/2DItems/QuestItems/CrystalSkull_Spirit_01a.webp",
  gemrotSkull:
    "https://cdn.poe2db.tw/image/Art/2DItems/QuestItems/CrystalSkull_Spirit_02a.webp",
  gemcrustSkull:
    "https://cdn.poe2db.tw/image/Art/2DItems/QuestItems/CrystalSkull_Spirit_02b.webp",

  // Weapon Set Passive Skill Books & Sacrificial Heart
  bookOfSpecialisation:
    "https://cdn.poe2db.tw/image/Art/2DItems/QuestItems/SkillBook.webp",
  sacrificialHeart:
    "https://cdn.poe2db.tw/image/Art/2DItems/QuestItems/SacrificialHeart.webp",

  // Life / Resistance / Mana / Stat Vials & Karui Tattoos
  mysteriousVial:
    "https://cdn.poe2db.tw/image/Art/2DItems/QuestItems/DjinnFlaskFull.webp",
  candlemassEssence:
    "https://cdn.poe2db.tw/image/Art/2DItems/QuestItems/SacredWaterVialQuestItem.webp",
  venomDraught:
    "https://cdn.poe2db.tw/image/Art/2DItems/QuestItems/VenomVials.webp",
  coldResist:
    "https://cdn.poe2db.tw/image/Art/2DItems/QuestItems/CroneWolfHead.webp",
  lightningResist:
    "https://cdn.poe2db.tw/image/Art/2DItems/QuestItems/CrystalGoddess.webp",
  fireResist:
    "https://cdn.poe2db.tw/image/Art/2DItems/QuestItems/RattlecagesHeart.webp",
  manaRune:
    "https://cdn.poe2db.tw/image/Art/2DItems/QuestItems/GrandManaRuneCharged.webp",
  karuiTattoo:
    "https://cdn.poe2db.tw/image/Art/2DItems/QuestItems/SharkFinKaomTotem.webp",
  flaskUpgrade:
    "https://cdn.poe2db.tw/image/Art/2DItems/Flasks/Basetypes/FlaskLife01.webp",

  // Charm Slot & Relics
  charmMedallion:
    "https://cdn.poe2db.tw/image/Art/2DItems/QuestItems/MedallionCombined.webp",
  sunClanRelic:
    "https://cdn.poe2db.tw/image/Art/2DItems/QuestItems/MedallionHyenaHalf.webp",
  kabalaClanRelic:
    "https://cdn.poe2db.tw/image/Art/2DItems/QuestItems/MedallionSerpentHalf.webp",

  // Crafting Benches & Permanent Hub Unlocks
  reforgingHammer:
    "https://cdn.poe2db.tw/image/Art/2DItems/QuestItems/ReforgingHammer.webp",
  renlysTools:
    "https://cdn.poe2db.tw/image/Art/2DItems/QuestItems/RenlysTools.webp",
  hammerOfKamasa:
    "https://cdn.poe2db.tw/image/Art/2DItems/QuestItems/Crafting_VaalHammer.webp",
  wellOfSouls:
    "https://cdn.poe2db.tw/image/art/textures/interface/2d/2dart/uiimages/ingame/worldmap/mapbuttonabysshub.webp",
  hideoutUnlock:
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/WorldMap/WorldMapContentCamp.webp",

  // Runeforging, Verisium Anvil & Act Runestones
  verisiumAnvil:
    "https://cdn.poe2db.tw/image/Art/2DItems/Hideout/VerisiumAnvil.webp",
  verisiumIngot:
    "https://cdn.poe2db.tw/image/Art/2DItems/QuestItems/VerisiumIngot.webp",
  runestoneA1:
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/WorldMap/Act1/WorldMapGrimTangleRune.webp",
  runestoneA2:
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/WorldMap/Act2/WorldMapHeadRune.webp",
  runestoneA3:
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/WorldMap/Act3/WorldMapOrokRunstone.webp",
  lesserRune:
    "https://cdn.poe2db.tw/image/Art/2DItems/Currency/Runes/EnhanceRuneTier1.webp",

  // Ascendancy Trials & Gems
  djinnBarya:
    "https://cdn.poe2db.tw/image/Art/2DItems/Currency/Sanctum/BalbalaCoin1.webp",
  inscribedUltimatum:
    "https://cdn.poe2db.tw/image/Art/2DItems/Maps/UltimatumTrialItem.webp",
  uncutSkillGem:
    "https://cdn.poe2db.tw/image/Art/2DItems/Gems/UncutSkillGem.webp",

  // Official PoE 2 WorldMap Permanent Upgrade Skull fallback (never generic Sparkles)
  upgradeSkull:
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/WorldMap/WorldMapContentBossUpgrade.webp",
} as const;

export type CampaignRewardIconKey = keyof typeof POE2_CAMPAIGN_REWARD_ICONS;

export const CAMPAIGN_REWARD_ICON_URLS: string[] = Object.values(POE2_CAMPAIGN_REWARD_ICONS);

/**
 * Resolves the authentic PoE2DB Quest Item / WorldMap icon URL for a campaign step
 * (used in both Campaign Guide step reward chips and Act Tracker HUD detour banners).
 */
export function resolveCampaignStepIconUrl(
  step: CampaignStep,
  actId?: string | null,
): string {
  if (step.rewardIconUrl && step.rewardIconUrl.trim()) {
    return step.rewardIconUrl.trim();
  }
  if (step.rewardIconKey && step.rewardIconKey in POE2_CAMPAIGN_REWARD_ICONS) {
    return POE2_CAMPAIGN_REWARD_ICONS[step.rewardIconKey as CampaignRewardIconKey];
  }

  const label = (step.rewardLabel ?? "").toLowerCase();
  const text = (step.text ?? "").toLowerCase();
  const act = (actId ?? "").toLowerCase();

  switch (step.rewardCategory) {
    case "spirit":
      if (act.includes("5") || label.includes("40") || text.includes("gemcrust") || text.includes("blighted")) {
        return POE2_CAMPAIGN_REWARD_ICONS.gemcrustSkull;
      }
      if (act.includes("3") || text.includes("ignagduk") || text.includes("gemrot") || text.includes("azak")) {
        return POE2_CAMPAIGN_REWARD_ICONS.gemrotSkull;
      }
      return POE2_CAMPAIGN_REWARD_ICONS.gembloomSkull;

    case "passive":
      if (text.includes("sacrificial heart") || text.includes("utzaal")) {
        return POE2_CAMPAIGN_REWARD_ICONS.sacrificialHeart;
      }
      return POE2_CAMPAIGN_REWARD_ICONS.bookOfSpecialisation;

    case "life":
      if (act.includes("5") || label.includes("5%") || text.includes("mysterious vial") || text.includes("cisterns")) {
        return POE2_CAMPAIGN_REWARD_ICONS.mysteriousVial;
      }
      return POE2_CAMPAIGN_REWARD_ICONS.candlemassEssence;

    case "resistance":
      if (label.includes("cold") || text.includes("beira")) {
        return POE2_CAMPAIGN_REWARD_ICONS.coldResist;
      }
      if (label.includes("lightning") || text.includes("garukhan")) {
        return POE2_CAMPAIGN_REWARD_ICONS.lightningResist;
      }
      if (label.includes("fire") || text.includes("blackjaw")) {
        return POE2_CAMPAIGN_REWARD_ICONS.fireResist;
      }
      return POE2_CAMPAIGN_REWARD_ICONS.karuiTattoo;

    case "bench":
      if (label.includes("reforg") || text.includes("varric") || text.includes("blood basin")) {
        return POE2_CAMPAIGN_REWARD_ICONS.reforgingHammer;
      }
      if (label.includes("salvage") || text.includes("renly")) {
        return POE2_CAMPAIGN_REWARD_ICONS.renlysTools;
      }
      if (label.includes("forgemaster") || text.includes("kamasa") || text.includes("oswald")) {
        return POE2_CAMPAIGN_REWARD_ICONS.hammerOfKamasa;
      }
      if (label.includes("well of souls") || text.includes("desecrat")) {
        return POE2_CAMPAIGN_REWARD_ICONS.wellOfSouls;
      }
      if (label.includes("hideout")) {
        return POE2_CAMPAIGN_REWARD_ICONS.hideoutUnlock;
      }
      return POE2_CAMPAIGN_REWARD_ICONS.reforgingHammer;

    case "rune":
      if (text.includes("verisium anvil")) return POE2_CAMPAIGN_REWARD_ICONS.verisiumAnvil;
      if (label.includes("alloy") || label.includes("ancient")) {
        return POE2_CAMPAIGN_REWARD_ICONS.verisiumIngot;
      }
      if (act.includes("3") || text.includes("mystic refuge") || label.includes("runic stone")) {
        return POE2_CAMPAIGN_REWARD_ICONS.runestoneA3;
      }
      if (act.includes("2")) return POE2_CAMPAIGN_REWARD_ICONS.runestoneA2;
      if (step.permanent) return POE2_CAMPAIGN_REWARD_ICONS.runestoneA1;
      return POE2_CAMPAIGN_REWARD_ICONS.lesserRune;

    case "charm":
      if (text.includes("sun clan")) return POE2_CAMPAIGN_REWARD_ICONS.sunClanRelic;
      if (text.includes("kabala")) return POE2_CAMPAIGN_REWARD_ICONS.kabalaClanRelic;
      return POE2_CAMPAIGN_REWARD_ICONS.charmMedallion;

    case "ascendancy":
      if (act.includes("3") || text.includes("chaos") || text.includes("ultimatum")) {
        return POE2_CAMPAIGN_REWARD_ICONS.inscribedUltimatum;
      }
      return POE2_CAMPAIGN_REWARD_ICONS.djinnBarya;

    case "stat":
      if (label.includes("mana") || text.includes("mana")) {
        return POE2_CAMPAIGN_REWARD_ICONS.manaRune;
      }
      if (label.includes("flask") || text.includes("flask")) {
        return POE2_CAMPAIGN_REWARD_ICONS.flaskUpgrade;
      }
      if (text.includes("venom") || label.includes("venom")) {
        return POE2_CAMPAIGN_REWARD_ICONS.venomDraught;
      }
      return POE2_CAMPAIGN_REWARD_ICONS.karuiTattoo;

    case "gem":
      return POE2_CAMPAIGN_REWARD_ICONS.uncutSkillGem;

    default:
      return POE2_CAMPAIGN_REWARD_ICONS.upgradeSkull;
  }
}
