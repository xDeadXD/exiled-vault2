import { useEffect, useRef, useState } from "react";
import { PoePlate } from "@/components/poe2";
import { useMappingStore } from "@/store/useMappingStore";
import { useAppStore } from "@/store/useAppStore";
import {
  activeContext,
  invalidate,
  requestComparison,
  watchContext,
} from "@/lib/buildAdvisor/ipc";
import type { TradeListingRow } from "@/types/app";
import type { Comparison, Context, Candidate, Row } from "@/types/buildAdvisor";
import { avoidanceMetrics, statTone } from "./statDisplay";
import "./build.css";

const format = (v: number) =>
  v.toLocaleString("en-US", { maximumFractionDigits: 2 });
const signed = (v: number) => (v > 0 ? "+" + format(v) : format(v));
const pct = (v: number) => (v > 0 ? "+" : "") + v.toFixed(1) + "%";
const label = (key: string) =>
  key === "EnergyShield"
    ? "ES"
    : key === "Ward"
      ? "Runic Ward"
      : key.replace(/ResistMax$/, " Max Res").replace(/Resist$/, " Res");
const characterOrder = [
  "Main Skill DPS",
  "DPS",
  "Armour",
  "Physical Max Hit",
  "Elemental Max Hit",
  "EnergyShield",
  "Evasion",
  ...avoidanceMetrics,
  "Ward",
  "Life",
  "Spirit",
  "Fire Max Hit",
  "Cold Max Hit",
  "Lightning Max Hit",
];
function visibleRows(c: Comparison) {
  const main = c.rows.find((r) => r.total && r.metric === "Main Skill DPS");
  return c.rows
    .filter((r) => {
      if (!r.total) return true;
      if (
        r.metric === "DPS" &&
        main &&
        r.before === main.before &&
        r.after === main.after
      )
        return false;
      return (
        r.delta !== 0 ||
        r.metric === c.metric ||
        r.metric === "Main Skill DPS" ||
        r.metric.endsWith("Max Hit") ||
        r.metric === "Armour" ||
        avoidanceMetrics.includes(r.metric) ||
        c.rows.some((s) => !s.total && s.metric === r.metric)
      );
    })
    .sort((a, b) => {
      const rank = (r: Row) => {
        if (!r.total) return r.delta === 0 ? 100 : 90;
        const pos = characterOrder.indexOf(r.metric);
        if (r.metric === "Main Skill DPS" || r.metric === "DPS") return pos;
        if (r.metric === c.metric) return 2;
        if (avoidanceMetrics.includes(r.metric)) {
          // Keep the two headline chances directly below primary Evasion.
          return c.metric === "Evasion"
            ? 3 + avoidanceMetrics.indexOf(r.metric) / avoidanceMetrics.length
            : pos + 3;
        }
        if (
          r.delta === 0 &&
          !["Elemental Max Hit", "Physical Max Hit", "Armour"].includes(
            r.metric,
          )
        )
          return 70;
        return pos < 0 ? 30 : pos + 3;
      };
      return rank(a) - rank(b);
    });
}
function rowLabel(r: Row) {
  if (
    !r.total ||
    r.metric.endsWith("Max Hit") ||
    avoidanceMetrics.includes(r.metric) ||
    r.metric === "Skill Level" ||
    r.metric === "Main Skill DPS"
  )
    return label(r.metric);
  if (r.metric === "DPS") return "Combined DPS";
  return "Total " + label(r.metric);
}
const names = [
  "itemClass",
  "rarity",
  "name",
  "baseType",
  "category",
  "stackSize",
  "maxStackSize",
  "itemLevel",
  "quality",
  "corrupted",
  "properties",
  "requirements",
  "enchantMods",
  "runeMods",
  "implicitMods",
  "fracturedMods",
  "explicitMods",
  "craftedMods",
  "desecratedMods",
  "tooltipState",
];
export function listingCandidate(row: TradeListingRow): Candidate | null {
  if (row.itemJson.length > 131072) return null;
  try {
    const data = JSON.parse(row.itemJson);
    if (!data?.baseType) return null;
    const gear = Object.fromEntries(names.map((k) => [k, data[k]]));
    return {
      source: "listing",
      twice: row.twiceCorrupted,
      json: JSON.stringify({ ...gear, flavourText: [], note: null }),
    };
  } catch {
    return null;
  }
}
type Props = { text?: string; listing?: TradeListingRow };
export default function ComparisonHost(props: Props) {
  const [context, setContext] = useState<Context | null>(null);
  const identity = useMappingStore((s) => s.dashboard?.identityRevision);
  const league = useAppStore((s) => s.settings.league);
  const locale = useAppStore((s) => s.settings.gameLanguage);
  const key = JSON.stringify([identity, league, locale]);
  const [ready, setReady] = useState("");
  useEffect(() => {
    let live = true;
    let seq = 0;
    const stop = watchContext(() => {
      const job = ++seq;
      setContext(null);
      void activeContext().then((c) => {
        if (live && job === seq) {
          setContext(c);
          setReady(key);
        }
      });
    });
    return () => {
      live = false;
      stop();
    };
  }, [key]);
  useEffect(() => {
    if (ready && ready !== key) invalidate();
  }, [ready, key]);
  if (!context || ready !== key) return null;
  return <ActiveComparison key={context.token} context={context} {...props} />;
}

function ActiveComparison({
  context,
  text,
  listing,
}: Props & { context: Context }) {
  const marker = useRef<HTMLSpanElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const [rows, setRows] = useState<Comparison[]>([]);
  const [slot, setSlot] = useState("");
  const [actual, setActual] = useState(context.preferences.actual);
  const [hover, setHover] = useState(false);
  const [pinned, setPinned] = useState(false);
  const [visible, setVisible] = useState(false);
  const [inspected, setInspected] = useState(false);
  const [focused, setFocused] = useState(false);
  const suppress = useRef(false);
  const timer = useRef<number | undefined>(undefined);
  const show = hover || pinned || focused;
  const wanted =
    !listing || inspected || show || (context.preferences.listings && visible);
  useEffect(() => {
    const row = marker.current?.previousElementSibling;
    if (!listing || !row) return;
    let off: number | undefined;
    const enter = () => {
      clearTimeout(off);
      setInspected(true);
    };
    const leave = () => {
      off = window.setTimeout(() => setInspected(false), 350);
    };
    row.addEventListener("pointerenter", enter);
    row.addEventListener("pointerleave", leave);
    row.addEventListener("focusin", enter);
    row.addEventListener("focusout", leave);
    if (row.matches(":hover")) enter();
    const observer = context.preferences.listings
      ? new IntersectionObserver((entries) =>
          setVisible(entries[0].isIntersecting),
        )
      : null;
    observer?.observe(row);
    return () => {
      clearTimeout(off);
      observer?.disconnect();
      row.removeEventListener("pointerenter", enter);
      row.removeEventListener("pointerleave", leave);
      row.removeEventListener("focusin", enter);
      row.removeEventListener("focusout", leave);
    };
  }, [listing, context]);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  useEffect(() => {
    setRows([]);
    if (!wanted) return;
    const candidate: Candidate | null = listing
      ? listingCandidate(listing)
      : text
        ? { source: "clipboard", text }
        : null;
    if (candidate)
      return requestComparison(context, candidate, actual, setRows);
  }, [context, wanted, actual, text, listing]);
  const selected = rows.find((r) => r.slot === slot) ?? rows[0];
  const displayRows = selected ? visibleRows(selected) : [];
  const close = () => {
    clearTimeout(timer.current);
    setPinned(false);
    setHover(false);
    setFocused(false);
    suppress.current = true;
    button.current?.focus({ preventScroll: true });
    suppress.current = false;
  };
  return (
    <>
      {listing && <span ref={marker} hidden />}
      {selected && (
        <div
          className={
            listing ? "advisor-shell advisor-listing" : "advisor-shell"
          }
          onMouseEnter={() => {
            clearTimeout(timer.current);
            timer.current = window.setTimeout(() => setHover(true), 150);
          }}
          onMouseLeave={() => {
            clearTimeout(timer.current);
            setHover(false);
          }}
          onBlur={(e) => {
            if (!e.currentTarget.contains(e.relatedTarget)) setFocused(false);
          }}
          onKeyDown={(e) => {
            if (show && e.key === "Escape") {
              e.stopPropagation();
              e.preventDefault();
              close();
            }
          }}
        >
          <button
            ref={button}
            type="button"
            className="advisor-trigger"
            aria-expanded={show}
            onFocus={() => {
              if (!suppress.current) setFocused(true);
            }}
            onClick={() => (pinned ? close() : setPinned(true))}
          >
            <PoePlate
              tone={
                selected.tier === "Downgrade"
                  ? "crimson"
                  : selected.tier === "High Gain"
                    ? "rare"
                    : selected.gain && selected.gain > 0
                      ? "gold"
                      : "iron"
              }
            >
              {selected.tier ?? "Compare"}
            </PoePlate>
            {selected.gain != null && selected.metric ? (
              <span>
                {pct(selected.gain)}{" "}
                <span data-advisor-tone={statTone(selected.metric)}>
                  {label(selected.metric)}
                </span>
              </span>
            ) : (
              <span>{selected.slot}</span>
            )}
            {!!selected.warnings.length && (
              <span className="advisor-warning">
                ⚠{" "}
                {selected.warnings.some((w) => w.includes("resistance"))
                  ? "Res"
                  : "Check"}
              </span>
            )}
            <small>Estimate</small>
          </button>
          {show && (
            <div className="advisor-diff poe-scroll font-poe">
              <div className="advisor-line">
                <strong>Equipped vs Candidate</strong>
                {rows.map((r) => (
                  <button
                    key={r.slot}
                    type="button"
                    aria-pressed={r.slot === selected.slot}
                    onClick={() => {
                      setSlot(r.slot);
                      setPinned(true);
                    }}
                  >
                    {r.slot}
                  </button>
                ))}
                <button
                  type="button"
                  onClick={() => {
                    setPinned(true);
                    setActual(!actual);
                  }}
                >
                  {actual ? "As equipped" : "Q20 where possible"}
                </button>
              </div>
              <p className="advisor-impact-title">
                {selected.skill && <strong>{selected.skill} · </strong>}
                {selected.equipped || "Empty slot"}
              </p>
              {!!selected.warnings.length && (
                <p className="advisor-warning">
                  {selected.warnings.map((warning, i) => (
                    <span key={i}>
                      {i > 0 && " · "}
                      {warning
                        .split(/\b(Fire|Cold|Lightning|Chaos|Str|Dex|Int)\b/)
                        .map((part, j) =>
                          j % 2 === 0 ? (
                            part
                          ) : (
                            <span key={j} data-advisor-tone={statTone(part)}>
                              {part}
                            </span>
                          ),
                        )}
                    </span>
                  ))}
                </p>
              )}
              <div className="advisor-row">
                <small>{displayRows[0]?.total ? "Character" : "Item"}</small>
                <small>Equipped</small>
                <small>Candidate</small>
                <small>Change</small>
              </div>
              {displayRows.map((r, index) => {
                const points =
                  r.metric.endsWith("Resist") ||
                  r.metric.endsWith("ResistMax") ||
                  (avoidanceMetrics.includes(r.metric) &&
                    r.metric !== "Deflection Rating") ||
                  [
                    "Cast Speed",
                    "Spell Crit",
                    "Spell Damage",
                    "Elemental Damage",
                    "Global Armour",
                    "Global Evasion",
                    "Evasion to Deflection",
                    "Armour to Deflection",
                  ].includes(r.metric) ||
                  r.metric === "Crit Chance" ||
                  r.metric === "Block";
                return (
                  <div
                    className={
                      "advisor-row" +
                      (r.total && characterOrder.includes(r.metric)
                        ? " advisor-key-stat"
                        : "")
                    }
                    key={String(r.total) + r.metric}
                  >
                    {!r.total && displayRows[index - 1]?.total && (
                      <small className="advisor-slot-heading">Item stats</small>
                    )}
                    <span
                      className="advisor-stat-name"
                      data-advisor-tone={statTone(r.metric)}
                    >
                      {rowLabel(r)}
                    </span>
                    <span>
                      {format(
                        r.metric.endsWith("Max Hit") ||
                          (r.metric.endsWith("DPS") && r.total)
                          ? Math.round(r.before)
                          : r.before,
                      )}
                      {points ? "%" : ""}
                    </span>
                    <span>
                      {format(
                        r.metric.endsWith("Max Hit") ||
                          (r.metric.endsWith("DPS") && r.total)
                          ? Math.round(r.after)
                          : r.after,
                      )}
                      {points ? "%" : ""}
                    </span>
                    <span
                      className={
                        r.delta > 0
                          ? "advisor-good"
                          : r.delta < 0
                            ? "advisor-warning"
                            : ""
                      }
                    >
                      {signed(
                        r.metric.endsWith("Max Hit") ||
                          (r.metric.endsWith("DPS") && r.total)
                          ? Math.round(r.after) - Math.round(r.before)
                          : r.delta,
                      )}
                      {points
                        ? " pp"
                        : r.percent !== null && r.delta !== 0
                          ? " (" + pct(r.percent) + ")"
                          : ""}
                    </span>
                  </div>
                );
              })}
              {selected.assumptions?.map((note) => (
                <small key={note}>{note}</small>
              ))}
              {selected.basis && <small>{selected.basis}</small>}
              {selected.rows
                .filter((r) => r.delta !== 0 && r.scaling)
                .map((r) => (
                  <small key={r.metric}>
                    <span data-advisor-tone={statTone(r.metric)}>
                      {label(r.metric)}
                    </span>{" "}
                    scaling ×{format(r.scaling![1])}
                    {r.scaling![0] !== r.scaling![1] &&
                      " (limited from ×" + format(r.scaling![0]) + ")"}
                    {r.metric === "Life" &&
                      " · Includes Life from other sources."}
                  </small>
                ))}
              <small>
                Estimates use known item stats and your imported totals.
                Conditional effects may differ.
              </small>
            </div>
          )}
        </div>
      )}
    </>
  );
}
