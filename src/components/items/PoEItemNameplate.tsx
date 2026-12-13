import { useEffect, useState, type ReactNode } from "react";
import { POE2_NAMEPLATE_TEXTURES, resolveAssetUrl } from "@/lib/assets";

export type NameplateThemeKey =
  | "Rare"
  | "Unique"
  | "Magic"
  | "Normal"
  | "Currency"
  | "Gem"
  | "Waystone";

interface NameplatePalette {
  outerBorder: string;
  innerBorder: string;
  topHighlight: string;
  bottomShadow: string;
  plateBg: string;
  titleColor: string;
  subtitleColor: string;
  metalPrimary: string;
  metalBright: string;
  metalDark: string;
  jewelFill: string;
  glowRgba: string;
}

const NAMEPLATE_PALETTES: Record<NameplateThemeKey, NameplatePalette> = {
  Rare: {
    outerBorder: "#8E7438",
    innerBorder: "rgba(218, 184, 102, 0.36)",
    topHighlight: "rgba(246, 224, 152, 0.45)",
    bottomShadow: "rgba(18, 13, 5, 0.85)",
    plateBg:
      "linear-gradient(180deg, #3D3115 0%, #271F0E 48%, #1A1409 100%)",
    titleColor: "#FFFF77",
    subtitleColor: "#FFFF77",
    metalPrimary: "#BA9A4F",
    metalBright: "#F1D98A",
    metalDark: "#4B3B19",
    jewelFill: "#E8C563",
    glowRgba: "rgba(176, 142, 62, 0.34)",
  },
  Unique: {
    outerBorder: "#9E5322",
    innerBorder: "rgba(224, 128, 62, 0.38)",
    topHighlight: "rgba(248, 168, 106, 0.44)",
    bottomShadow: "rgba(20, 9, 4, 0.88)",
    plateBg:
      "linear-gradient(180deg, #4B220D 0%, #301508 50%, #1D0D06 100%)",
    titleColor: "#AF6025",
    subtitleColor: "#AF6025",
    metalPrimary: "#C76E32",
    metalBright: "#F3A363",
    metalDark: "#53250C",
    jewelFill: "#E87A35",
    glowRgba: "rgba(194, 92, 34, 0.36)",
  },
  Magic: {
    outerBorder: "#4B67B0",
    innerBorder: "rgba(130, 160, 238, 0.38)",
    topHighlight: "rgba(175, 198, 255, 0.42)",
    bottomShadow: "rgba(8, 11, 22, 0.88)",
    plateBg:
      "linear-gradient(180deg, #1B2A52 0%, #131D3A 50%, #0D1326 100%)",
    titleColor: "#8888FF",
    subtitleColor: "#8888FF",
    metalPrimary: "#6B89D9",
    metalBright: "#B2C8FF",
    metalDark: "#243563",
    jewelFill: "#7E9EF0",
    glowRgba: "rgba(74, 106, 194, 0.34)",
  },
  Currency: {
    outerBorder: "#877658",
    innerBorder: "rgba(196, 176, 138, 0.34)",
    topHighlight: "rgba(232, 216, 182, 0.38)",
    bottomShadow: "rgba(14, 12, 9, 0.86)",
    plateBg:
      "linear-gradient(180deg, #342B1E 0%, #231D15 50%, #16130E 100%)",
    titleColor: "#AA9E82",
    subtitleColor: "#AA9E82",
    metalPrimary: "#AD9A75",
    metalBright: "#E3D3B2",
    metalDark: "#493F2E",
    jewelFill: "#D2BE93",
    glowRgba: "rgba(154, 134, 98, 0.30)",
  },
  Gem: {
    outerBorder: "#23837D",
    innerBorder: "rgba(72, 212, 203, 0.34)",
    topHighlight: "rgba(128, 238, 232, 0.38)",
    bottomShadow: "rgba(6, 16, 16, 0.88)",
    plateBg:
      "linear-gradient(180deg, #0E3432 0%, #0A2322 50%, #081717 100%)",
    titleColor: "#1BA29B",
    subtitleColor: "#1BA29B",
    metalPrimary: "#33A69E",
    metalBright: "#7CECE4",
    metalDark: "#12423F",
    jewelFill: "#46D6CD",
    glowRgba: "rgba(38, 158, 150, 0.34)",
  },
  Waystone: {
    outerBorder: "#7B6B4F",
    innerBorder: "rgba(176, 154, 114, 0.34)",
    topHighlight: "rgba(218, 198, 158, 0.38)",
    bottomShadow: "rgba(10, 10, 10, 0.90)",
    plateBg:
      "linear-gradient(180deg, #2D2822 0%, #1F1C18 52%, #13110F 100%)",
    titleColor: "#EFE2B4",
    subtitleColor: "#C8B894",
    metalPrimary: "#9A8767",
    metalBright: "#D8C5A0",
    metalDark: "#3B342A",
    jewelFill: "#D9A443",
    glowRgba: "rgba(138, 116, 78, 0.28)",
  },
  Normal: {
    outerBorder: "#645D53",
    innerBorder: "rgba(162, 152, 138, 0.28)",
    topHighlight: "rgba(212, 204, 192, 0.32)",
    bottomShadow: "rgba(10, 9, 8, 0.86)",
    plateBg:
      "linear-gradient(180deg, #292622 0%, #1D1B18 50%, #131210 100%)",
    titleColor: "#C8C8C8",
    subtitleColor: "#C8C8C8",
    metalPrimary: "#8E8579",
    metalBright: "#CFC7BA",
    metalDark: "#3A352F",
    jewelFill: "#ABA193",
    glowRgba: "rgba(128, 120, 108, 0.24)",
  },
};

export function resolveNameplateTheme(
  rarity: string,
  tradeCategory?: string | null,
  baseType?: string,
): NameplateThemeKey {
  const isWaystone =
    tradeCategory === "map.waystone" ||
    Boolean(baseType && baseType.toLowerCase().includes("waystone"));
  if (isWaystone && rarity !== "Unique") {
    return "Waystone";
  }
  switch (rarity) {
    case "Rare":
      return "Rare";
    case "Unique":
      return "Unique";
    case "Magic":
      return "Magic";
    case "Currency":
      return "Currency";
    case "Gem":
      return "Gem";
    default:
      return "Normal";
  }
}

interface PoEItemNameplateProps {
  name: string;
  baseType?: string;
  rarity: string;
  tradeCategory?: string | null;
  waystoneTier?: number | null;
  /** Optional custom subtitle renderer (e.g. Base vs Category toggle in Price Check). */
  subtitleNode?: ReactNode;
  /** Compact variant for hover PoEItemTooltip headers. */
  compact?: boolean;
  className?: string;
}

function resolveOfficialTextures(
  themeKey: NameplateThemeKey,
  rarity: string,
  isTwoLine: boolean,
): { left: string; middle: string; right: string } {
  if (themeKey === "Waystone") {
    if (rarity === "Rare") return isTwoLine ? POE2_NAMEPLATE_TEXTURES.rareDouble : POE2_NAMEPLATE_TEXTURES.rareSingle;
    if (rarity === "Magic") return POE2_NAMEPLATE_TEXTURES.magic;
    return POE2_NAMEPLATE_TEXTURES.normal;
  }
  switch (themeKey) {
    case "Rare":
      return isTwoLine ? POE2_NAMEPLATE_TEXTURES.rareDouble : POE2_NAMEPLATE_TEXTURES.rareSingle;
    case "Unique":
      return isTwoLine ? POE2_NAMEPLATE_TEXTURES.uniqueDouble : POE2_NAMEPLATE_TEXTURES.uniqueSingle;
    case "Magic":
      return POE2_NAMEPLATE_TEXTURES.magic;
    case "Currency":
      return POE2_NAMEPLATE_TEXTURES.currency;
    case "Gem":
      return POE2_NAMEPLATE_TEXTURES.gem;
    default:
      return POE2_NAMEPLATE_TEXTURES.normal;
  }
}

/**
 * Authentic 3-part Path of Exile 2 in-game item nameplate:
 * - Uses verified official PoE 2 3-part header textures (left cap, center bar, right cap)
 *   cached locally via `evasset://localhost` / Vite dev proxy.
 * - Falls back seamlessly to the hand-crafted beveled metallic SVG filigree frame if offline.
 */
export function PoEItemNameplate({
  name,
  baseType,
  rarity,
  tradeCategory,
  waystoneTier,
  subtitleNode,
  compact = false,
  className = "",
}: PoEItemNameplateProps) {
  const themeKey = resolveNameplateTheme(rarity, tradeCategory, baseType);
  const p = NAMEPLATE_PALETTES[themeKey];
  const titleText = name.trim() || baseType?.trim() || "Unknown Item";
  const hasSubtitle = Boolean(
    subtitleNode || (baseType && baseType.trim() !== "" && baseType.trim() !== titleText),
  );
  const isTwoLine = hasSubtitle;

  const rawTex = resolveOfficialTextures(themeKey, rarity, isTwoLine);
  const leftUrl = resolveAssetUrl(rawTex.left);
  const midUrl = resolveAssetUrl(rawTex.middle);
  const rightUrl = resolveAssetUrl(rawTex.right);

  const [texFailed, setTexFailed] = useState(false);
  useEffect(() => {
    setTexFailed(false);
  }, [leftUrl, midUrl, rightUrl]);

  const useOfficialTextures = !texFailed && Boolean(leftUrl && midUrl && rightUrl);

  // Tint Waystone title subtly by rarity (Rare gold vs Magic blue vs Normal ivory)
  const resolvedTitleColor =
    themeKey === "Waystone"
      ? rarity === "Magic"
        ? "#8888FF"
        : rarity === "Normal"
          ? "#C8C8C8"
          : rarity === "Rare"
            ? "#FFFF77"
            : p.titleColor
      : p.titleColor;

  const endcapW = compact ? 30 : 38;
  const minH = compact ? (isTwoLine ? 52 : 38) : isTwoLine ? 72 : 48;

  if (useOfficialTextures) {
    return (
      <div
        style={{
          minHeight: `${minH}px`,
          backgroundColor: "#120F0C",
        }}
        className={`relative flex w-full items-stretch justify-between overflow-hidden select-none ${className}`}
      >
        {/* Center repeating official PoE 2 bar texture */}
        <div
          aria-hidden="true"
          style={{
            backgroundImage: `url("${midUrl}")`,
            backgroundRepeat: "repeat-x",
            backgroundPosition: "center",
            backgroundSize: "auto 100%",
          }}
          className="pointer-events-none absolute inset-y-0 right-4 left-4"
        />

        {/* Official Left Cap */}
        <img
          src={leftUrl!}
          alt=""
          aria-hidden="true"
          onError={() => setTexFailed(true)}
          className="pointer-events-none relative z-[1] shrink-0 object-contain object-left"
          style={{ height: `${minH}px`, width: "auto" }}
        />

        {/* Subtle radial readability vignette behind title */}
        <div
          aria-hidden="true"
          style={{
            background:
              "radial-gradient(ellipse 75% 110% at 50% 50%, rgba(8,7,6,0.34) 0%, transparent 78%)",
          }}
          className="pointer-events-none absolute inset-0 z-[2]"
        />

        {/* Centered Embossed Cinzel Serif Typography */}
        <div
          className={`relative z-[3] flex min-w-0 flex-1 flex-col items-center justify-center px-1.5 text-center ${
            compact ? "py-1" : "py-1.5"
          }`}
        >
          <div
            style={{
              color: resolvedTitleColor,
              textShadow: "0 1px 3px rgba(0,0,0,0.96), 0 0 10px rgba(0,0,0,0.75)",
            }}
            className={`font-poe w-full truncate font-normal leading-[1.15] tracking-[0.03em] ${
              compact ? "text-[16px]" : "text-[21px]"
            }`}
          >
            {titleText}
          </div>

          {subtitleNode ? (
            <div className="mt-0.5 max-w-full">{subtitleNode}</div>
          ) : (
            baseType &&
            baseType.trim() !== titleText && (
              <div
                style={{
                  color: p.subtitleColor,
                  textShadow: "0 1px 2px rgba(0,0,0,0.95)",
                }}
                className={`font-poe mt-0.5 w-full truncate font-normal leading-[1.15] tracking-[0.025em] opacity-95 ${
                  compact ? "text-[13px]" : "text-[15.5px]"
                }`}
              >
                {baseType}
              </div>
            )
          )}
        </div>

        {/* Optional Carved Waystone Tier Pill */}
        {themeKey === "Waystone" &&
          waystoneTier !== null &&
          waystoneTier !== undefined &&
          !compact && (
            <span
              style={{
                borderColor: p.outerBorder,
                color: "#F3D999",
              }}
              className="absolute top-1.5 right-9 z-[4] rounded-[2px] border bg-[#14110D]/90 px-1.5 py-[1px] text-[9.5px] font-bold tracking-wider uppercase tabular-nums shadow-sm"
            >
              T{waystoneTier}
            </span>
          )}

        {/* Official Right Cap */}
        <img
          src={rightUrl!}
          alt=""
          aria-hidden="true"
          onError={() => setTexFailed(true)}
          className="pointer-events-none relative z-[1] shrink-0 object-contain object-right"
          style={{ height: `${minH}px`, width: "auto" }}
        />
      </div>
    );
  }

  return (
    <div
      style={{
        minHeight: `${minH}px`,
        background: p.plateBg,
        borderColor: p.outerBorder,
        boxShadow: `inset 0 1px 0 ${p.topHighlight}, inset 0 -1px 0 ${p.bottomShadow}, inset 0 0 0 1px ${p.innerBorder}, 0 4px 14px rgba(0,0,0,0.65)`,
      }}
      className={`relative flex w-full items-center justify-center overflow-hidden rounded-[2px] border ${className}`}
    >
      {/* Subtle radial metallic sheen behind the serif title */}
      <div
        aria-hidden="true"
        style={{
          background: `radial-gradient(ellipse 64% 120% at 50% 48%, ${p.glowRgba} 0%, transparent 74%)`,
        }}
        className="pointer-events-none absolute inset-0"
      />

      {/* Inner double-ruled top & bottom antique metallic hairlines */}
      <div
        aria-hidden="true"
        style={{
          background: `linear-gradient(90deg, transparent 4%, ${p.metalPrimary} 22%, ${p.metalBright} 50%, ${p.metalPrimary} 78%, transparent 96%)`,
        }}
        className="pointer-events-none absolute top-[3px] right-8 left-8 h-px opacity-50"
      />
      <div
        aria-hidden="true"
        style={{
          background: `linear-gradient(90deg, transparent 4%, ${p.metalPrimary} 22%, ${p.metalBright} 50%, ${p.metalPrimary} 78%, transparent 96%)`,
        }}
        className="pointer-events-none absolute right-8 bottom-[3px] left-8 h-px opacity-40"
      />

      {/* Left Ornamental Filigree Endcap */}
      <NameplateEndcap
        side="left"
        width={endcapW}
        metalPrimary={p.metalPrimary}
        metalBright={p.metalBright}
        metalDark={p.metalDark}
        jewelFill={p.jewelFill}
      />

      {/* Right Mirrored Ornamental Filigree Endcap */}
      <NameplateEndcap
        side="right"
        width={endcapW}
        metalPrimary={p.metalPrimary}
        metalBright={p.metalBright}
        metalDark={p.metalDark}
        jewelFill={p.jewelFill}
      />

      {/* Optional Carved Waystone Tier Pill */}
      {themeKey === "Waystone" && waystoneTier !== null && waystoneTier !== undefined && !compact && (
        <span
          style={{
            borderColor: p.outerBorder,
            color: "#F3D999",
          }}
          className="absolute top-1.5 right-9 z-10 rounded-[2px] border bg-[#14110D]/90 px-1.5 py-[1px] text-[9.5px] font-bold tracking-wider uppercase tabular-nums shadow-sm"
        >
          T{waystoneTier}
        </span>
      )}

      {/* Centered Embossed Cinzel Serif Typography */}
      <div
        style={{
          paddingLeft: `${endcapW + 8}px`,
          paddingRight: `${endcapW + 8}px`,
        }}
        className={`relative z-10 flex min-w-0 flex-1 flex-col items-center justify-center text-center ${
          compact ? "py-1.5" : "py-2"
        }`}
      >
        <div
          style={{
            color: resolvedTitleColor,
            textShadow: "0 1px 3px rgba(0,0,0,0.92), 0 0 12px rgba(0,0,0,0.45)",
          }}
          className={`font-poe w-full truncate font-normal leading-tight tracking-[0.03em] ${
            compact ? "text-[16px]" : "text-[21px]"
          }`}
        >
          {titleText}
        </div>

        {subtitleNode ? (
          <div className="mt-0.5 max-w-full">{subtitleNode}</div>
        ) : (
          baseType &&
          baseType.trim() !== titleText && (
            <div
              style={{
                color: p.subtitleColor,
                textShadow: "0 1px 2px rgba(0,0,0,0.9)",
              }}
              className={`font-poe mt-0.5 w-full truncate font-normal leading-tight tracking-[0.025em] opacity-95 ${
                compact ? "text-[13px]" : "text-[15.5px]"
              }`}
            >
              {baseType}
            </div>
          )
        )}
      </div>
    </div>
  );
}

/**
 * Multi-layered gothic filigree endcap modeled directly on Path of Exile 2's in-game tooltip frames:
 * layered dark shadow base, double-scroll metallic volutes, inset medallion crest, and corner rivets.
 */
function NameplateEndcap({
  side,
  width,
  metalPrimary,
  metalBright,
  metalDark,
  jewelFill,
}: {
  side: "left" | "right";
  width: number;
  metalPrimary: string;
  metalBright: string;
  metalDark: string;
  jewelFill: string;
}) {
  return (
    <svg
      width={width}
      height="100%"
      viewBox="0 0 36 52"
      preserveAspectRatio="none"
      fill="none"
      aria-hidden="true"
      className={`pointer-events-none absolute top-0 bottom-0 ${
        side === "left" ? "left-0" : "right-0 -scale-x-100"
      }`}
    >
      {/* Recessed dark vignette backing for endcap relief */}
      <path
        d="M0 0 H28 C24 8, 22 17, 22 26 C22 35, 24 44, 28 52 H0 Z"
        fill={metalDark}
        opacity="0.48"
      />
      {/* Corner forged bracket frame */}
      <path
        d="M2 2 H24 M2 2 V50 H24"
        stroke={metalPrimary}
        strokeWidth="1.25"
        opacity="0.72"
      />
      {/* Outer gothic spiral flourish */}
      <path
        d="M4 5 C14 5, 23 11, 26 26 C23 41, 14 47, 4 47"
        stroke={metalPrimary}
        strokeWidth="1.6"
        strokeLinecap="round"
        opacity="0.92"
      />
      {/* Specular highlight rim along outer flourish */}
      <path
        d="M5 6 C14 6.5, 22 12, 24.5 26"
        stroke={metalBright}
        strokeWidth="0.8"
        strokeLinecap="round"
        opacity="0.78"
      />
      {/* Inner coiled scroll crest */}
      <path
        d="M7 10.5 C14 11.5, 19.5 17, 20 26 C19.5 35, 14 40.5, 7 41.5"
        stroke={metalPrimary}
        strokeWidth="1.05"
        strokeLinecap="round"
        opacity="0.68"
      />
      {/* Top & bottom subtle flare tips */}
      <path
        d="M22 4 L29 4 M22 48 L29 48"
        stroke={metalBright}
        strokeWidth="1"
        strokeLinecap="round"
        opacity="0.58"
      />
      {/* Central embossed medallion ring */}
      <circle
        cx="11.5"
        cy="26"
        r="6.2"
        fill={metalDark}
        stroke={metalPrimary}
        strokeWidth="1.35"
      />
      <circle
        cx="11.5"
        cy="26"
        r="3.8"
        stroke={metalBright}
        strokeWidth="0.75"
        opacity="0.75"
      />
      {/* Center inset gem/rivet */}
      <path
        d="M11.5 23.3 L14.2 26 L11.5 28.7 L8.8 26 Z"
        fill={jewelFill}
        opacity="0.92"
      />
      {/* Upper & lower micro rivets */}
      <circle cx="5.5" cy="9.5" r="1.15" fill={metalBright} opacity="0.68" />
      <circle cx="5.5" cy="42.5" r="1.15" fill={metalBright} opacity="0.68" />
    </svg>
  );
}
