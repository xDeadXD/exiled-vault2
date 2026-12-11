export interface BaseClassArtDef {
  id: string;
  name: string;
  splashUrl: string;
  crestUrl: string;
  /** Default focal crop for hero banners */
  objectPosition: string;
}

export interface AscendancyArtDef {
  id: string;
  name: string;
  baseClass: string;
  splashUrl: string;
  objectPosition: string;
}

export const CLASS_OVERRIDE_STORAGE_KEY = "exilevault2.class_override.v1";
export const CLASS_OVERRIDE_EVENT = "exilevault-class-override";

/**
 * Modular PoE 2 Base Class Registry (all remote `cdn.poe2db.tw` URLs — zero local art files).
 * To update for PoE 2 1.0 (Duelist & Shadow + 4 Ascendancies), simply swap their verified URLs here.
 */
export const POE2_BASE_CLASSES: BaseClassArtDef[] = [
  { id: "mercenary", name: "Mercenary", splashUrl: "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/mercenarybaseillustration.webp", crestUrl: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonMercenaryNormal.webp", objectPosition: "50% 20%" },
  { id: "warrior", name: "Warrior", splashUrl: "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/warriorbaseillustration.webp", crestUrl: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonWarriorNormal.webp", objectPosition: "50% 18%" },
  { id: "ranger", name: "Ranger", splashUrl: "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/rangerbaseillustration.webp", crestUrl: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonRangerNormal.webp", objectPosition: "50% 18%" },
  { id: "sorceress", name: "Sorceress", splashUrl: "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/sorceressbaseillustration.webp", crestUrl: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonSorceressNormal.webp", objectPosition: "50% 18%" },
  { id: "witch", name: "Witch", splashUrl: "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/witchbaseillustration.webp", crestUrl: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonWitchNormal.webp", objectPosition: "50% 18%" },
  { id: "monk", name: "Monk", splashUrl: "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/monkbaseillustration.webp", crestUrl: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonMonkNormal.webp", objectPosition: "50% 18%" },
  { id: "huntress", name: "Huntress", splashUrl: "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/huntressbaseillustration.webp", crestUrl: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonHuntressNormal.webp", objectPosition: "50% 18%" },
  { id: "druid", name: "Druid", splashUrl: "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/druidbaseillustration.webp", crestUrl: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonDruidNormal.webp", objectPosition: "50% 18%" },
  { id: "duelist", name: "Duelist", splashUrl: "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/duelistbaseillustration.webp", crestUrl: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonDuelistNormal.webp", objectPosition: "50% 18%" },
  { id: "shadow", name: "Shadow", splashUrl: "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/shadowbaseillustration.webp", crestUrl: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonShadowNormal.webp", objectPosition: "50% 18%" },
];

export const POE2_ASCENDANCIES: AscendancyArtDef[] = [
  {
    "id": "gemling legionnaire",
    "name": "Gemling Legionnaire",
    "baseClass": "mercenary",
    "splashUrl": "https://cdn.poe2db.tw/image/Art/2DArt/BaseClassIllustrations/GemlingAscendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "witchhunter",
    "name": "Witchhunter",
    "baseClass": "mercenary",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/witchhunterascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "tactician",
    "name": "Tactician",
    "baseClass": "mercenary",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/tacticianascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "titan",
    "name": "Titan",
    "baseClass": "warrior",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/titanascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "warbringer",
    "name": "Warbringer",
    "baseClass": "warrior",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/warbringerascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "smith of kitava",
    "name": "Smith of Kitava",
    "baseClass": "warrior",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/smithofkitavaascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "deadeye",
    "name": "Deadeye",
    "baseClass": "ranger",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/deadeyeascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "pathfinder",
    "name": "Pathfinder",
    "baseClass": "ranger",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/pathfinderascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "stormweaver",
    "name": "Stormweaver",
    "baseClass": "sorceress",
    "splashUrl": "https://cdn.poe2db.tw/image/poe2/stormweaver.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "chronomancer",
    "name": "Chronomancer",
    "baseClass": "sorceress",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/chronomancerascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "disciple of varashta",
    "name": "Disciple of Varashta",
    "baseClass": "sorceress",
    "splashUrl": "https://cdn.poe2db.tw/image/classes/varashta1.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "infernalist",
    "name": "Infernalist",
    "baseClass": "witch",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/infernalistascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "blood mage",
    "name": "Blood Mage",
    "baseClass": "witch",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/bloodmageascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "lich",
    "name": "Lich",
    "baseClass": "witch",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/lichascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "abyssal lich",
    "name": "Abyssal Lich",
    "baseClass": "witch",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/lichascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "invoker",
    "name": "Invoker",
    "baseClass": "monk",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/invokerascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "acolyte of chayula",
    "name": "Acolyte of Chayula",
    "baseClass": "monk",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/acolyteofchayulaascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "amazon",
    "name": "Amazon",
    "baseClass": "huntress",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/amazonascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "ritualist",
    "name": "Ritualist",
    "baseClass": "huntress",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/huntressbaseillustration.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "oracle",
    "name": "Oracle",
    "baseClass": "druid",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/oracleascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "shaman",
    "name": "Shaman",
    "baseClass": "druid",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/shamanascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "knight",
    "name": "Knight",
    "baseClass": "duelist",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/duelistbaseillustration.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "master at arms",
    "name": "Master at Arms",
    "baseClass": "duelist",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/duelistbaseillustration.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "infiltrator",
    "name": "Infiltrator",
    "baseClass": "shadow",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/shadowbaseillustration.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "assassin",
    "name": "Assassin",
    "baseClass": "shadow",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/shadowbaseillustration.webp",
    "objectPosition": "50% 20%"
  }
];

/** Verified remote `cdn.poe2db.tw` atmospheric Act map backgrounds (no local PoE image assets). */
export const POE2_ACT_MAP_BACKGROUNDS: Record<string, string> = {
  "interlude-1": "https://cdn.poe2db.tw/image/0.3.0/Eye_of_the_Storm.webp",
  "interlude-3": "https://cdn.poe2db.tw/image/0.3.0/Estazuntis_Vault.webp",
  "interlude-2": "https://cdn.poe2db.tw/image/0.3.0/Temporal_Sandstorm.webp",
  "act-5": "https://cdn.poe2db.tw/image/0.3.0/Estazuntis_Vault.webp",
  "act-6": "https://cdn.poe2db.tw/image/0.3.0/Temporal_Sandstorm.webp",
  "act-3": "https://cdn.poe2db.tw/image/0.3.0/Estazuntis_Vault.webp",
  "act-4": "https://cdn.poe2db.tw/image/0.3.0/Eye_of_the_Storm.webp",
  "act-2": "https://cdn.poe2db.tw/image/0.3.0/Temporal_Sandstorm.webp",
  "act-1": "https://cdn.poe2db.tw/image/0.3.0/Eye_of_the_Storm.webp"
};

const BASE_BY_ID = new Map(POE2_BASE_CLASSES.map((c) => [c.id, c]));

function normalizeClassKey(raw?: string | null): string {
  return (raw ?? "")
    .trim()
    .toLowerCase()
    .replace(/[_-]+/g, " ")
    .replace(/\s+/g, " ");
}

export function resolveCharacterArt(className?: string | null): {
  splashUrl: string;
  crestUrl: string;
  objectPosition: string;
  displayLabel: string;
  isAscended: boolean;
} {
  const norm = normalizeClassKey(className);
  if (norm) {
    // 1. Exact or substring Ascendancy match (ascended characters get their Ascendancy splash!)
    const asc =
      POE2_ASCENDANCIES.find((a) => a.id === norm) ??
      POE2_ASCENDANCIES.find((a) => norm.includes(a.id) || a.id.includes(norm));
    if (asc) {
      const parent = BASE_BY_ID.get(asc.baseClass) ?? POE2_BASE_CLASSES[0];
      return {
        splashUrl: asc.splashUrl || parent.splashUrl,
        crestUrl: parent.crestUrl,
        objectPosition: asc.objectPosition,
        displayLabel: asc.name,
        isAscended: true,
      };
    }

    // 2. Unascended Base Class match (uses Base Class splash art!)
    const base =
      BASE_BY_ID.get(norm) ??
      POE2_BASE_CLASSES.find((b) => norm.includes(b.id));
    if (base) {
      return {
        splashUrl: base.splashUrl,
        crestUrl: base.crestUrl,
        objectPosition: base.objectPosition,
        displayLabel: base.name,
        isAscended: false,
      };
    }
  }

  // Fallback before first Client.txt level-up is seen
  const def = POE2_BASE_CLASSES[0];
  return {
    splashUrl: def.splashUrl,
    crestUrl: def.crestUrl,
    objectPosition: def.objectPosition,
    displayLabel: def.name,
    isAscended: false,
  };
}

export function resolveActMapBackgroundUrl(actId?: string | null): string {
  if (actId && POE2_ACT_MAP_BACKGROUNDS[actId]) {
    return POE2_ACT_MAP_BACKGROUNDS[actId];
  }
  const low = (actId ?? "").toLowerCase();
  if (low.includes("2")) return POE2_ACT_MAP_BACKGROUNDS["act-2"];
  if (low.includes("3")) return POE2_ACT_MAP_BACKGROUNDS["act-3"];
  if (low.includes("4")) return POE2_ACT_MAP_BACKGROUNDS["act-4"];
  if (low.includes("5")) return POE2_ACT_MAP_BACKGROUNDS["act-5"];
  if (low.includes("6")) return POE2_ACT_MAP_BACKGROUNDS["act-6"];
  return POE2_ACT_MAP_BACKGROUNDS["act-1"];
}

export function getStoredClassOverride(): string | null {
  try {
    const v = window.localStorage.getItem(CLASS_OVERRIDE_STORAGE_KEY);
    return v && v.trim() ? v.trim() : null;
  } catch {
    return null;
  }
}

export function setStoredClassOverride(className: string | null): void {
  try {
    if (className && className.trim()) {
      window.localStorage.setItem(CLASS_OVERRIDE_STORAGE_KEY, className.trim());
    } else {
      window.localStorage.removeItem(CLASS_OVERRIDE_STORAGE_KEY);
    }
    window.dispatchEvent(new CustomEvent(CLASS_OVERRIDE_EVENT, { detail: className }));
  } catch {
    // ignore storage errors
  }
}
