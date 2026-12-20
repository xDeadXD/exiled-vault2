import { PoeButton, PoePanel, PoePlate, PoeInputWell, PoeTabBar, type PoePlateTone } from "@/components/poe2";
import { useEffect, useMemo, useState } from "react";
import {
  Compass,
  Crown,
  Flame,
  Gem,
  ScrollText,
  Search,
  ShieldAlert,
  Sparkles,
  X,
} from "lucide-react";
import { AssetImage } from "@/components/ui/AssetImage";
import { useSlice6Store } from "@/store/useSlice6Store";

type SheetTab = "socketables" | "bosses" | "atlas";

interface CheatSheetsPanelProps {
  onOpenWaystoneBuilder?: () => void;
}

const SOCKETABLE_KIND_BADGE: Record<string, PoePlateTone> = {
  Rune: "gold",
  "Soul Core": "magic",
  Idol: "gem",
};

function renderInlineCodeText(text: string) {
  if (!text.includes("`")) return text;
  const segments = text.split(/(`[^`]+`)/g);
  return (
    <>
      {segments.map((seg, i) => {
        if (seg.startsWith("`") && seg.endsWith("`") && seg.length > 2) {
          return (
            <code
              key={i}
              className="poe-inset border border-[#3B3328] bg-[#1E1A15] px-1 py-[0.5px] font-mono text-[10.5px] text-[#DFC38E]"
            >
              {seg.slice(1, -1)}
            </code>
          );
        }
        return <span key={i}>{seg}</span>;
      })}
    </>
  );
}

export function CheatSheetsPanel({ onOpenWaystoneBuilder }: CheatSheetsPanelProps) {
  const payload = useSlice6Store((s) => s.cheatSheets);
  const loading = useSlice6Store((s) => s.cheatSheetsLoading);
  const hydrateCheatSheets = useSlice6Store((s) => s.hydrateCheatSheets);

  const [activeTab, setActiveTab] = useState<SheetTab>("socketables");
  const [searchQuery, setSearchQuery] = useState("");
  const [socketableKind, setSocketableKind] = useState<"All" | "Rune" | "Soul Core" | "Idol">(
    "All",
  );

  useEffect(() => {
    void hydrateCheatSheets();
  }, [hydrateCheatSheets]);

  const data = payload?.data ?? null;
  const q = searchQuery.trim().toLowerCase();

  const filteredSocketables = useMemo(() => {
    if (!data) return [];
    return data.socketables.filter((item) => {
      if (socketableKind !== "All" && item.kind !== socketableKind) return false;
      if (!q) return true;
      return (
        item.name.toLowerCase().includes(q) ||
        item.kind.toLowerCase().includes(q) ||
        item.martialWeapon.toLowerCase().includes(q) ||
        item.armour.toLowerCase().includes(q) ||
        item.casterOrOther.toLowerCase().includes(q) ||
        item.notes.toLowerCase().includes(q)
      );
    });
  }, [data, socketableKind, q]);

  const allSocketablesMatchingQuery = useMemo(() => {
    if (!data) return 0;
    if (!q) return data.socketables.length;
    return data.socketables.filter(
      (item) =>
        item.name.toLowerCase().includes(q) ||
        item.kind.toLowerCase().includes(q) ||
        item.martialWeapon.toLowerCase().includes(q) ||
        item.armour.toLowerCase().includes(q) ||
        item.casterOrOther.toLowerCase().includes(q) ||
        item.notes.toLowerCase().includes(q),
    ).length;
  }, [data, q]);

  const filteredBosses = useMemo(() => {
    if (!data) return [];
    if (!q) return data.pinnacleBosses;
    return data.pinnacleBosses.filter(
      (b) =>
        b.name.toLowerCase().includes(q) ||
        b.realm.toLowerCase().includes(q) ||
        b.entryKey.toLowerCase().includes(q) ||
        b.howToObtain.toLowerCase().includes(q) ||
        b.keyMechanics.some((k) => k.toLowerCase().includes(q)) ||
        b.notableDrops.some((d) => d.toLowerCase().includes(q)),
    );
  }, [data, q]);

  const filteredItemStates = useMemo(() => {
    if (!data) return [];
    if (!q) return data.itemStates;
    return data.itemStates.filter(
      (s) =>
        s.title.toLowerCase().includes(q) ||
        s.badge.toLowerCase().includes(q) ||
        s.summary.toLowerCase().includes(q) ||
        s.bullets.some((b) => b.toLowerCase().includes(q)),
    );
  }, [data, q]);

  const filteredTablets = useMemo(() => {
    if (!data) return [];
    if (!q) return data.tablets;
    return data.tablets.filter(
      (t) =>
        t.name.toLowerCase().includes(q) ||
        t.mechanic.toLowerCase().includes(q) ||
        t.effect.toLowerCase().includes(q),
    );
  }, [data, q]);

  const filteredOmens = useMemo(() => {
    if (!data) return [];
    if (!q) return data.omens;
    return data.omens.filter(
      (o) =>
        o.name.toLowerCase().includes(q) ||
        o.trigger.toLowerCase().includes(q) ||
        o.effect.toLowerCase().includes(q),
    );
  }, [data, q]);

  const filteredEssences = useMemo(() => {
    if (!data) return [];
    if (!q) return data.essences;
    return data.essences.filter(
      (e) =>
        e.name.toLowerCase().includes(q) ||
        e.domain.toLowerCase().includes(q) ||
        e.effect.toLowerCase().includes(q),
    );
  }, [data, q]);

  const atlasMatchCount =
    filteredItemStates.length +
    filteredTablets.length +
    filteredOmens.length +
    filteredEssences.length;

  if (loading && !data) {
    return (
      <div className="poe-inset flex flex-1 items-center justify-center border border-[#2A251F] bg-[#161412] p-10 text-[12.5px] text-[#857C6E]">
        Loading Path of Exile 2 quick reference sheets…
      </div>
    );
  }

  if (!data) {
    return (
      <div className="poe-inset flex flex-1 items-center justify-center border border-[#2A251F] bg-[#161412] p-10 text-[12.5px] text-[#857C6E]">
        Unable to load PoE 2 Cheat Sheets data.
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-4">
      {/* Search and reference categories */}
      <PoePanel variant="recessed" className="poe-card flex flex-col gap-3">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="relative min-w-[260px] flex-1">
            <Search className="pointer-events-none absolute top-1/2 left-3 h-3.5 w-3.5 -translate-y-1/2 text-[#857C6E]" />
            <PoeInputWell
              type="text"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="Instant search across all PoE 2 sheets (e.g. Soul Core, Arbiter, Spirit, Desecrated, Omen, Essence)..."
              className="poe-field h-[34px] w-full pr-8 pl-9"
            />
            {searchQuery && (
              <PoeButton
                size="xs"
                variant="ghost"
                onClick={() => setSearchQuery("")}
                aria-label="Clear cheat sheet search"
                className="poe-icon-action absolute right-2.5"
              >
                <X className="h-3.5 w-3.5" />
              </PoeButton>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-2">
            {payload?.usingUserOverride && (
              <PoePlate
                tone="gem"
                title={`Loaded from ${payload.overrideDir}`}
              >
                User JSON Override
              </PoePlate>
            )}
            <PoePlate tone="gold">
              PoE 2 · {data.version}
            </PoePlate>
            {onOpenWaystoneBuilder && (
              <PoeButton
                variant="bronze"
                onClick={onOpenWaystoneBuilder}
              >
                <ShieldAlert className="h-3.5 w-3.5" />
                <span>Waystone Regex</span>
              </PoeButton>
            )}
          </div>
        </div>

        <PoeTabBar
          aria-label="Cheat sheets"
          value={activeTab}
          onValueChange={setActiveTab}
          tabs={(
            [
              {
                id: "socketables" as const,
                label: "Runes, Soul Cores & Idols",
                count: allSocketablesMatchingQuery,
              },
              {
                id: "bosses" as const,
                label: "Endgame Pinnacle Bosses",
                count: filteredBosses.length,
              },
              {
                id: "atlas" as const,
                label: "Atlas, Tablets, Essences & Omens",
                count: atlasMatchCount,
              },
            ] as const
          ).map(({ id, label, count }) => ({
            value: id,
            label: <>{label}<PoePlate tone={activeTab === id ? "gold" : "iron"}>{count}</PoePlate></>,
          }))}
          />
      </PoePanel>

      {/* TAB 1: Runes, Soul Cores & Idols */}
      {activeTab === "socketables" && (
        <PoePanel variant="recessed" className="poe-card overflow-hidden">
          <div className="poe-strip flex flex-wrap items-center justify-between gap-2 px-4 py-2.5">
            <div className="flex items-center gap-2">
              <Gem className="h-4 w-4 text-[#A48B62]" />
              <span className="text-[12.5px] font-semibold text-[#EDE5D5]">
                Socketable Modifiers by Equipment Slot
              </span>
            </div>

            <div className="flex items-center gap-1">
              {(["All", "Rune", "Soul Core", "Idol"] as const).map((k) => {
                const active = socketableKind === k;
                return (
                  <PoeButton
                    size="xs"
                    variant={active ? "gold" : "iron"}
                    key={k}
                    onClick={() => setSocketableKind(k)}
                  >
                    {k}
                  </PoeButton>
                );
              })}
            </div>
          </div>

          {filteredSocketables.length === 0 ? (
            <div className="p-8 text-center text-[12.5px] text-[#857C6E]">
              No Runes, Soul Cores, or Idols match &ldquo;{searchQuery}&rdquo;.
            </div>
          ) : (
            <div className="overflow-x-auto">
              <table className="w-full border-collapse text-left text-[12px]">
                <thead>
                  <tr className="border-b border-[#2A251F] bg-[#12100E] text-[10.5px] font-semibold tracking-wider text-[#857C6E] uppercase">
                    <th className="px-3.5 py-2.5">Socketable</th>
                    <th className="px-3 py-2.5">Martial Weapons</th>
                    <th className="px-3 py-2.5">Armour</th>
                    <th className="px-3 py-2.5">Caster / Other</th>
                    <th className="px-3 py-2.5">Notes</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-[#231F1A]">
                  {filteredSocketables.map((entry) => (
                    <tr
                      key={entry.id}
                      className="transition-colors hover:bg-[#1E1B17]"
                    >
                      <td className="px-3.5 py-2.5 align-middle">
                        <div className="flex items-center gap-2.5">
                          <div className="poe-inset flex h-[32px] w-[32px] shrink-0 items-center justify-center border border-[#2C261F] bg-[#0D0C0A]">
                            <AssetImage
                              src={entry.iconUrl}
                              alt={entry.name}
                              width={26}
                              height={26}
                              loading="eager"
                              className="h-[26px] w-[26px] object-contain"
                              fallback={<Gem className="h-4 w-4 text-[#6E5D42]" />}
                            />
                          </div>
                          <div className="min-w-0">
                            <div className="font-medium text-[#EDE5D5]">{entry.name}</div>
                            <PoePlate tone={SOCKETABLE_KIND_BADGE[entry.kind]} className="poe-tag mt-0.5">
                              {entry.kind}
                            </PoePlate>
                          </div>
                        </div>
                      </td>
                      <td className="px-3 py-2.5 align-middle text-[#EDE5D5] tabular-nums">
                        {entry.martialWeapon}
                      </td>
                      <td className="px-3 py-2.5 align-middle text-[#C5BCB0] tabular-nums">
                        {entry.armour}
                      </td>
                      <td className="px-3 py-2.5 align-middle text-[#C5BCB0] tabular-nums">
                        {entry.casterOrOther}
                      </td>
                      <td className="max-w-[260px] px-3 py-2.5 align-middle text-[11.5px] text-[#857C6E]">
                        {entry.notes}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </PoePanel>
      )}

      {/* TAB 2: Endgame Pinnacle Bosses */}
      {activeTab === "bosses" && (
        <div>
          {filteredBosses.length === 0 ? (
            <div className="poe-inset border border-[#2A251F] bg-[#161412] p-8 text-center text-[12.5px] text-[#857C6E]">
              No PoE 2 Pinnacle Bosses match &ldquo;{searchQuery}&rdquo;.
            </div>
          ) : (
            <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
              {filteredBosses.map((boss) => (
                <article
                  key={boss.id}
                  className="poe-inset flex flex-col gap-3 border border-[#2A251F] bg-[#161412] p-4 transition-colors hover:border-[#4A4033]"
                >
                  <div className="poe-boss-heading flex flex-wrap items-start justify-between gap-3 border-b border-[#2A251F] pb-3">
                    <div className="flex items-center gap-3">
                      <div className="poe-inset flex h-[46px] w-[46px] shrink-0 items-center justify-center border border-[#6E5D42]/70 bg-[#0D0C0A] shadow-[inset_0_0_12px_rgba(164,139,98,0.12)]">
                        <AssetImage
                          src={boss.iconUrl}
                          alt={boss.name}
                          width={36}
                          height={36}
                          loading="eager"
                          className="h-[36px] w-[36px] object-contain"
                          fallback={<Crown className="h-5 w-5 text-[#A48B62]" />}
                        />
                      </div>
                      <div>
                        <h3 className="font-display text-[17px] font-semibold leading-tight text-[#EDE5D5]">
                          {boss.name}
                        </h3>
                        <div className="mt-0.5 text-[11.5px] text-[#A48B62]">{boss.realm}</div>
                      </div>
                    </div>

                    <PoePlate tone="gold" className="shrink-0">
                      {boss.entryKey}
                    </PoePlate>
                  </div>

                  <div className="poe-inset border border-[#2A251F] bg-[#12100E] px-3 py-2 text-[11.5px] leading-relaxed text-[#C5BCB0]">
                    <span className="font-semibold text-[#A48B62]">How to Obtain: </span>
                    {boss.howToObtain}
                  </div>

                  <div>
                    <div className="mb-1.5 text-[10.5px] font-semibold tracking-wider text-[#857C6E] uppercase">
                      Key Mechanics &amp; Survival
                    </div>
                    <ul className="space-y-1 text-[12px] leading-relaxed text-[#C5BCB0]">
                      {boss.keyMechanics.map((mech, idx) => (
                        <li key={idx} className="flex items-start gap-2">
                          <span className="mt-1.5 h-1.5 w-1.5 shrink-0 bg-[#A48B62]" />
                          <span>{mech}</span>
                        </li>
                      ))}
                    </ul>
                  </div>

                  <div className="mt-auto border-t border-[#2A251F] pt-2.5">
                    <div className="mb-1.5 text-[10.5px] font-semibold tracking-wider text-[#857C6E] uppercase">
                      Notable Drops
                    </div>
                    <div className="flex flex-wrap gap-1.5">
                      {boss.notableDrops.map((drop) => (
                        <PoePlate
                          tone="gold"
                          key={drop}
                        >
                          {drop}
                        </PoePlate>
                      ))}
                    </div>
                  </div>
                </article>
              ))}
            </div>
          )}
        </div>
      )}

      {/* TAB 3: Atlas Item States, Precursor Tablets, Ritual Omens & Essences */}
      {activeTab === "atlas" && (
        <div className="flex flex-col gap-5">
          {atlasMatchCount === 0 ? (
            <div className="poe-inset border border-[#2A251F] bg-[#161412] p-8 text-center text-[12.5px] text-[#857C6E]">
              No PoE 2 Atlas, Tablet, Omen, or Essence entries match &ldquo;{searchQuery}&rdquo;.
            </div>
          ) : (
            <>
              {/* PoE 2 Item States */}
              {filteredItemStates.length > 0 && (
                <section className="flex flex-col gap-2.5">
                  <div className="flex items-center gap-2">
                    <Flame className="h-4 w-4 text-[#A48B62]" />
                    <h3 className="font-display text-[15px] font-semibold text-[#EDE5D5]">
                      PoE 2 Crafting &amp; Item States
                    </h3>
                  </div>
                  <div className="grid grid-cols-1 gap-3 lg:grid-cols-2">
                    {filteredItemStates.map((st) => (
                      <div
                        key={st.id}
                        className="poe-inset flex flex-col gap-2.5 border border-[#2A251F] bg-[#161412] p-3.5"
                      >
                        <div className="flex items-center justify-between gap-2">
                          <div className="flex items-center gap-2.5">
                            <div className="poe-inset flex h-[34px] w-[34px] shrink-0 items-center justify-center border border-[#2C261F] bg-[#0D0C0A]">
                              <AssetImage
                                src={st.iconUrl}
                                alt={st.title}
                                width={26}
                                height={26}
                                loading="eager"
                                className="h-[26px] w-[26px] object-contain"
                                fallback={<Flame className="h-4 w-4 text-[#A48B62]" />}
                              />
                            </div>
                            <h4 className="font-display text-[14.5px] font-semibold text-[#EDE5D5]">
                              {st.title}
                            </h4>
                          </div>
                          <PoePlate tone="gold">
                            {st.badge}
                          </PoePlate>
                        </div>
                        <p className="text-[12px] leading-relaxed text-[#C5BCB0]">{st.summary}</p>
                        <ul className="space-y-1 text-[11.5px] text-[#9A9184]">
                          {st.bullets.map((b, i) => (
                            <li key={i} className="flex items-start gap-2">
                              <span className="mt-1.5 h-1 w-1 shrink-0 bg-[#A48B62]" />
                              <span>{renderInlineCodeText(b)}</span>
                            </li>
                          ))}
                        </ul>
                      </div>
                    ))}
                  </div>
                </section>
              )}

              {/* Precursor Tablets */}
              {filteredTablets.length > 0 && (
                <section className="flex flex-col gap-2.5">
                  <div className="flex items-center gap-2">
                    <Compass className="h-4 w-4 text-[#A48B62]" />
                    <h3 className="font-display text-[15px] font-semibold text-[#EDE5D5]">
                      Atlas Precursor Tablets
                    </h3>
                  </div>
                  <div className="grid grid-cols-1 gap-2.5 md:grid-cols-2">
                    {filteredTablets.map((tab) => (
                      <div
                        key={tab.id}
                        className="poe-inset flex items-start gap-3 border border-[#2A251F] bg-[#161412] p-3"
                      >
                        <div className="poe-inset flex h-[36px] w-[36px] shrink-0 items-center justify-center border border-[#2C261F] bg-[#0D0C0A]">
                          <AssetImage
                            src={tab.iconUrl}
                            alt={tab.name}
                            width={28}
                            height={28}
                            loading="eager"
                            className="h-[28px] w-[28px] object-contain"
                            fallback={<Compass className="h-4 w-4 text-[#A48B62]" />}
                          />
                        </div>
                        <div className="min-w-0">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="text-[12.5px] font-semibold text-[#EDE5D5]">
                              {tab.name}
                            </span>
                            <PoePlate tone="gold">
                              {tab.mechanic}
                            </PoePlate>
                          </div>
                          <p className="mt-1 text-[11.5px] leading-relaxed text-[#C5BCB0]">
                            {tab.effect}
                          </p>
                        </div>
                      </div>
                    ))}
                  </div>
                </section>
              )}

              {/* Ritual Omens */}
              {filteredOmens.length > 0 && (
                <PoePanel variant="recessed" className="poe-card overflow-hidden">
                  <div className="poe-strip flex items-center gap-2 px-4 py-2.5">
                    <ScrollText className="h-4 w-4 text-[#A48B62]" />
                    <h3 className="font-display text-[15px] font-semibold text-[#EDE5D5]">
                      Ritual Omens (Active in Inventory)
                    </h3>
                  </div>
                  <div className="overflow-x-auto">
                    <table className="w-full border-collapse text-left text-[12px]">
                      <thead>
                        <tr className="border-b border-[#2A251F] bg-[#12100E] text-[10.5px] font-semibold tracking-wider text-[#857C6E] uppercase">
                          <th className="px-3.5 py-2">Omen</th>
                          <th className="px-3 py-2">Trigger</th>
                          <th className="px-3 py-2">Effect</th>
                        </tr>
                      </thead>
                      <tbody className="divide-y divide-[#231F1A]">
                        {filteredOmens.map((omen) => (
                          <tr key={omen.id} className="hover:bg-[#1E1B17]">
                            <td className="px-3.5 py-2">
                              <div className="flex items-center gap-2.5">
                                <div className="poe-inset flex h-[28px] w-[28px] shrink-0 items-center justify-center border border-[#2C261F] bg-[#0D0C0A]">
                                  <AssetImage
                                    src={omen.iconUrl}
                                    alt={omen.name}
                                    width={22}
                                    height={22}
                                    className="h-[22px] w-[22px] object-contain"
                                    fallback={<ScrollText className="h-3.5 w-3.5 text-[#A48B62]" />}
                                  />
                                </div>
                                <span className="font-medium text-[#EDE5D5]">{omen.name}</span>
                              </div>
                            </td>
                            <td className="px-3 py-2 text-[11.5px] text-[#DFC38E]">
                              {omen.trigger}
                            </td>
                            <td className="px-3 py-2 text-[11.5px] text-[#C5BCB0]">
                              {omen.effect}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                </PoePanel>
              )}

              {/* PoE 2 Essences */}
              {filteredEssences.length > 0 && (
                <PoePanel variant="recessed" className="poe-card overflow-hidden">
                  <div className="poe-strip flex items-center gap-2 px-4 py-2.5">
                    <Sparkles className="h-4 w-4 text-[#A48B62]" />
                    <h3 className="font-display text-[15px] font-semibold text-[#EDE5D5]">
                      PoE 2 Essences (Deterministic Normal → Magic / Magic → Rare)
                    </h3>
                  </div>
                  <div className="overflow-x-auto">
                    <table className="w-full border-collapse text-left text-[12px]">
                      <thead>
                        <tr className="border-b border-[#2A251F] bg-[#12100E] text-[10.5px] font-semibold tracking-wider text-[#857C6E] uppercase">
                          <th className="px-3.5 py-2">Essence</th>
                          <th className="px-3 py-2">Mod Tag</th>
                          <th className="px-3 py-2">Guaranteed Outcome</th>
                        </tr>
                      </thead>
                      <tbody className="divide-y divide-[#231F1A]">
                        {filteredEssences.map((ess) => (
                          <tr key={ess.id} className="hover:bg-[#1E1B17]">
                            <td className="px-3.5 py-2">
                              <div className="flex items-center gap-2.5">
                                <div className="poe-inset flex h-[28px] w-[28px] shrink-0 items-center justify-center border border-[#2C261F] bg-[#0D0C0A]">
                                  <AssetImage
                                    src={ess.iconUrl}
                                    alt={ess.name}
                                    width={22}
                                    height={22}
                                    className="h-[22px] w-[22px] object-contain"
                                    fallback={<Sparkles className="h-3.5 w-3.5 text-[#A48B62]" />}
                                  />
                                </div>
                                <span className="font-medium text-[#EDE5D5]">{ess.name}</span>
                              </div>
                            </td>
                            <td className="px-3 py-2">
                              <PoePlate tone="gold">
                                {ess.domain}
                              </PoePlate>
                            </td>
                            <td className="px-3 py-2 text-[11.5px] text-[#C5BCB0]">
                              {ess.effect}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                </PoePanel>
              )}
            </>
          )}
        </div>
      )}
    </div>
  );
}
