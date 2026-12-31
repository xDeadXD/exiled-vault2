import { useEffect, useMemo, useRef, useState } from "react";
import { BookOpen, ClipboardPaste, FileUp, Link, Trash2 } from "lucide-react";
import {
  PoeButton,
  PoeInputWell,
  PoePanel,
  PoePlate,
  PoeTabBar,
} from "@/components/poe2";
import { FlatSelect } from "@/components/ui/FlatSelect";
import { isTauriRuntime } from "@/lib/tauri";
import { parseFullPoe2ClipboardText } from "@/lib/clipboardParser";
import { advisor, subscribeBuilds } from "@/lib/buildAdvisor/ipc";
import { useAppStore } from "@/store/useAppStore";
import { useMappingStore } from "@/store/useMappingStore";
import type {
  Build,
  Detail,
  Library,
  Mutation,
  Preferences,
} from "@/types/buildAdvisor";
import "@/components/build/build.css";
import { avoidanceLabels, statTone } from "@/components/build/statDisplay";

const blank: Preferences = {
  listings: false,
  primary: "",
  offence: "",
  actual: false,
};
const positions = [
  "Weapon 1",
  "Weapon 2",
  "Helmet",
  "Body Armour",
  "Gloves",
  "Boots",
  "Amulet",
  "Ring 1",
  "Ring 2",
  "Belt",
  "Flask 1",
  "Flask 2",
  "Charm 1",
  "Charm 2",
  "Charm 3",
  "Charm 4",
  "Charm 5",
  "Charm 6",
];
const stats = [
  "FullDPS",
  "CombinedDPS",
  "TotalDPS",
  "TotalEHP",
  "PhysicalMaximumHitTaken",
  "FireMaximumHitTaken",
  "ColdMaximumHitTaken",
  "LightningMaximumHitTaken",
  "ChaosMaximumHitTaken",
  "Speed",
  "CritChance",
  "CritMultiplier",
  "Life",
  "Mana",
  "BlockChance",
  "EffectiveBlockChance",
  "Armour",
  "EnergyShield",
  "Evasion",
  ...Object.keys(avoidanceLabels),
  "Ward",
  "Spirit",
  "SpiritUnreserved",
  "FireResist",
  "ColdResist",
  "LightningResist",
  "ChaosResist",
  "Str",
  "Dex",
  "Int",
];
type Source = "url" | "code" | "pickXml";
function Options({
  value,
  save,
  disabled,
}: {
  value: Preferences;
  save: (p: Preferences) => void;
  disabled: boolean;
}) {
  return (
    <div className="advisor-body">
      <label>
        Damage profile
        <FlatSelect
          ariaLabel="Damage profile"
          disabled={disabled}
          value={value.offence}
          onChange={(offence) => save({ ...value, offence })}
          options={[
            { value: "", label: "Automatic" },
            { value: "off", label: "Item stats only" },
            { value: "attack", label: "Weapon attack" },
            { value: "alternating", label: "Alternating attacks" },
            { value: "spell", label: "Spell" },
          ]}
        />
      </label>
      <label>
        Primary defence
        <FlatSelect
          ariaLabel="Primary defence"
          disabled={disabled}
          value={value.primary}
          onChange={(primary) => save({ ...value, primary })}
          options={[
            "",
            "Armour",
            "Evasion",
            "EnergyShield",
            "Ward",
            "Life",
            "Spirit",
          ].map((v) => ({
            value: v,
            label:
              v === "EnergyShield"
                ? "Energy Shield"
                : v === "Ward"
                  ? "Runic Ward"
                  : v || "Automatic",
          }))}
        />
      </label>
      <label>
        <input
          disabled={disabled}
          type="checkbox"
          checked={value.actual}
          onChange={(e) => save({ ...value, actual: e.target.checked })}
        />{" "}
        Use actual quality by default
      </label>
      <label>
        <input
          disabled={disabled}
          type="checkbox"
          checked={value.listings}
          onChange={(e) => save({ ...value, listings: e.target.checked })}
        />{" "}
        Show gains in listings
      </label>
    </div>
  );
}
function Overview({
  base,
  current,
  overrides = [],
  pick,
}: {
  base: Build;
  current?: Detail["current"];
  overrides?: string[];
  pick?: (s: string) => void;
}) {
  const gear = current ?? base.gear;
  return (
    <div className="advisor-body">
      <div className="advisor-line">
        <strong>
          {[
            base.ascendancy || base.className,
            base.level && "Level " + base.level,
            base.skill,
          ]
            .filter(Boolean)
            .join(" · ") || "Imported build"}
        </strong>
        <PoePlate>Set {base.weaponSet || 1}</PoePlate>
      </div>
      <h3>At import</h3>
      <div className="advisor-stats">
        {stats
          .filter(
            (k) =>
              base.stats[k] != null &&
              !(
                k !== "EvadeChance" &&
                k.endsWith("EvadeChance") &&
                base.stats[k] === base.stats.EvadeChance
              ),
          )
          .map((k) => (
            <div key={k} data-advisor-tone={statTone(k)}>
              <small>
                {avoidanceLabels[k] ??
                  (k === "Ward"
                    ? "Runic Ward"
                    : k
                        .replace("MaximumHitTaken", " Max Hit")
                        .replace(/([a-z])([A-Z])/g, "$1 $2"))}
              </small>
              <b>
                {base.stats[k].toLocaleString("en-US", {
                  maximumFractionDigits: 1,
                })}
                {k.endsWith("Resist") || k.endsWith("Chance") ? "%" : ""}
              </b>
            </div>
          ))}
      </div>
      <h3>Equipped slots</h3>
      {base.conflict && (
        <p role="alert">Check your selected skill and weapon set in PoB2.</p>
      )}
      {gear["Weapon 1"] &&
        !gear["Weapon 1"].raw["Weapon DPS"] &&
        !["wand", "staff", "sceptre"].includes(gear["Weapon 1"].kind) && (
          <p className="advisor-muted">Paste equipped weapon to compare DPS.</p>
        )}
      <div className="advisor-slots">
        {[...new Set([...positions, ...Object.keys(gear)])].map((k) => (
          <button
            type="button"
            disabled={!pick || k === "Ring 3"}
            key={k}
            onClick={() => pick?.(k)}
            title={gear[k]?.name}
          >
            <small>
              {k}
              {overrides.includes(k) ? " · Updated estimate" : ""}
            </small>
            <span>{gear[k]?.name || "—"}</span>
          </button>
        ))}
      </div>
    </div>
  );
}

export default function BuildAdvisorScreen() {
  const desktop = isTauriRuntime();
  const league = useAppStore((s) => s.settings.league);
  const identity = useMappingStore((s) => s.dashboard?.identityRevision);
  const [lib, setLib] = useState<Library>();
  const [id, setId] = useState("");
  const [detail, setDetail] = useState<Detail>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [importing, setImporting] = useState(false);
  const [source, setSource] = useState<Source>(desktop ? "url" : "code");
  const [draft, setDraft] = useState("");
  const [label, setLabel] = useState("");
  const [enable, setEnable] = useState(false);
  const [bind, setBind] = useState(false);
  const [prefs, setPrefs] = useState(blank);
  const [preview, setPreview] = useState<Build>();
  const [files, setFiles] = useState<{ token: string; name: string }[]>();
  const [slot, setSlot] = useState("");
  const [paste, setPaste] = useState("");
  const replacement = useMemo(() => {
    if (!paste.trim()) return "";
    try {
      const p = parseFullPoe2ClipboardText(paste);
      return p?.name || p?.baseType || "";
    } catch {
      return "";
    }
  }, [paste]);
  const [deleting, setDeleting] = useState(false);
  const request = useRef("");
  const file = useRef<HTMLInputElement>(null);
  const version = useRef(0);
  const profile = lib?.profiles.find((p) => p.id === id);
  const active = lib?.profiles.find((p) => p.id === lib.active);
  const showImport = importing || !lib?.profiles.length;
  function cancel() {
    const token = request.current;
    request.current = "";
    if (token) void advisor("build_import_cancel", { token }).catch(() => {});
    setPreview(undefined);
    setBusy(false);
    setError("");
    setDraft("");
    setBind(false);
    setPrefs(blank);
    setEnable(false);
  }
  useEffect(() => {
    setLib(undefined);
    setId("");
    setImporting(false);
    cancel();
    const stop = subscribeBuilds(() => {
      const seq = ++version.current;
      void advisor<Library>("build_list")
        .then((l) => {
          if (seq !== version.current) return;
          setLib(l);
          setId((prev) =>
            l.profiles.some((p) => p.id === prev)
              ? prev
              : (l.active ?? l.profiles[0]?.id ?? ""),
          );
        })
        .catch(() => setError("Couldn’t read your build library."));
    });
    return () => {
      stop();
      version.current++;
      const token = request.current;
      request.current = "";
      if (token) void advisor("build_import_cancel", { token }).catch(() => {});
    };
  }, [league, identity]);
  useEffect(() => {
    let live = true;
    setDetail(undefined);
    setSlot("");
    setPaste("");
    setDeleting(false);
    if (id)
      void advisor<Detail>("build_get", { id })
        .then((d) => {
          if (live) setDetail(d);
        })
        .catch(() => {
          if (live) setError("Re-import build. This snapshot is unavailable.");
        });
    return () => {
      live = false;
    };
  }, [id, lib?.generation]);
  async function change(change: Mutation) {
    if (!lib || busy) return;
    setBusy(true);
    setError("");
    try {
      await advisor("build_change", {
        generation: lib.generation,
        league: lib.league,
        id: profile?.id,
        rev: profile?.rev,
        change,
      });
      if (change.action === "import") {
        setId("");
        setImporting(false);
        cancel();
      }
    } catch (e) {
      setError(
        typeof e === "string"
          ? e
          : e instanceof Error
            ? e.message
            : "Couldn’t save this build.",
      );
    } finally {
      setBusy(false);
    }
  }
  async function inspect(kind: string, input: string) {
    const token = crypto.randomUUID();
    request.current = token;
    setBusy(true);
    setError("");
    try {
      const b = await advisor<Build>("build_import_preview", {
        token,
        source: kind,
        input,
      });
      if (request.current === token) {
        setPreview(b);
        setPrefs({ ...blank, offence: b.inferredOffence });
        setLabel(
          [b.ascendancy || b.className, b.skill]
            .filter(Boolean)
            .join(" · ")
            .slice(0, 64) || "My build",
        );
        setDraft("");
      }
    } catch (e) {
      if (request.current === token)
        setError(
          typeof e === "string" ? e : "Check the build export and try again.",
        );
    } finally {
      if (request.current === token) setBusy(false);
    }
  }
  const toggle = (
    <label>
      <input
        type="checkbox"
        checked={!!lib?.enabled}
        disabled={busy || (!active && !lib?.enabled)}
        onChange={(e) =>
          void change({ action: "enable", enable: e.target.checked })
        }
      />{" "}
      Enable Upgrade Comparison
    </label>
  );
  return (
    <section className="advisor poe-scroll">
      <PoePanel heading="Active Build">
        <div className="advisor-line advisor-summary">
          <BookOpen size={18} />
          <strong>{active?.label ?? "No active build"}</strong>
          <PoePlate>{league}</PoePlate>
          {active?.binding && <span>{active.binding}</span>}
          <div className="grow" />
          {toggle}
          {!showImport && (
            <PoeButton variant="bronze" onClick={() => setImporting(true)}>
              Import build
            </PoeButton>
          )}
        </div>
      </PoePanel>
      {error && (
        <p className="advisor-error" role="alert">
          {error}
        </p>
      )}
      {lib && showImport && (
        <div className="advisor-columns">
          <PoePanel heading={preview ? "Import preview" : "Import a build"}>
            {preview ? (
              <Overview base={preview} />
            ) : (
              <div className="advisor-body">
                <PoeTabBar<Source>
                  aria-label="Import source"
                  value={source}
                  onValueChange={(v) => {
                    cancel();
                    setSource(v);
                  }}
                  tabs={[
                    {
                      value: "url",
                      label: (
                        <>
                          <Link size={14} /> pobb.in
                        </>
                      ),
                      disabled: !desktop,
                    },
                    { value: "code", label: "Export code" },
                    {
                      value: "pickXml",
                      label: (
                        <>
                          <FileUp size={14} /> XML file
                        </>
                      ),
                    },
                  ]}
                />
                {source === "pickXml" ? (
                  <>
                    <input
                      ref={file}
                      hidden
                      type="file"
                      accept=".xml"
                      onChange={async (e) => {
                        const f = e.target.files?.[0];
                        e.target.value = "";
                        if (!f) return;
                        if (
                          f.size > 8388608 ||
                          !f.name.toLowerCase().endsWith(".xml")
                        ) {
                          setError("Choose an XML file up to 8 MiB.");
                          return;
                        }
                        try {
                          await inspect(
                            "xml",
                            new TextDecoder("utf-8", { fatal: true }).decode(
                              await f.arrayBuffer(),
                            ),
                          );
                        } catch {
                          setError("Check the file encoding.");
                        }
                      }}
                    />
                    <div className="advisor-line">
                      <PoeButton
                        variant="bronze"
                        disabled={busy}
                        onClick={() =>
                          desktop
                            ? void inspect("pickXml", "")
                            : file.current?.click()
                        }
                      >
                        Choose XML file
                      </PoeButton>
                      {desktop && (
                        <PoeButton
                          disabled={busy}
                          onClick={() =>
                            void advisor<typeof files>("build_discover")
                              .then(setFiles)
                              .catch(() => setError("Couldn’t open Documents."))
                          }
                        >
                          Find builds in Documents
                        </PoeButton>
                      )}
                    </div>
                    {files?.length === 0 && <p>No local builds found.</p>}
                    {files?.map((f) => (
                      <PoeButton
                        key={f.token}
                        disabled={busy}
                        onClick={() => void inspect("discovered", f.token)}
                      >
                        {f.name}
                      </PoeButton>
                    ))}
                  </>
                ) : (
                  <>
                    <textarea
                      value={draft}
                      spellCheck={false}
                      maxLength={source === "url" ? 100 : 2796204}
                      rows={source === "url" ? 2 : 6}
                      aria-label="Build export"
                      placeholder={
                        source === "url"
                          ? "https://pobb.in/…"
                          : "Paste your PoB2 export code"
                      }
                      onChange={(e) => setDraft(e.target.value)}
                    />
                    <PoeButton
                      variant="bronze"
                      disabled={busy || !draft.trim()}
                      onClick={() => void inspect(source, draft)}
                    >
                      Preview build
                    </PoeButton>
                  </>
                )}
                {busy && <span role="status">Reading build…</span>}
                {(busy || importing) && (
                  <PoeButton
                    onClick={() => {
                      cancel();
                      setImporting(false);
                    }}
                  >
                    Cancel
                  </PoeButton>
                )}
              </div>
            )}
          </PoePanel>
          <PoePanel
            variant="recessed"
            heading={preview ? "Save build" : "Gear comparisons"}
          >
            {preview ? (
              <>
                <div className="advisor-body">
                  <PoeInputWell
                    aria-label="Build name"
                    value={label}
                    maxLength={64}
                    onChange={(e) => setLabel(e.target.value)}
                  />
                  {lib.who && (
                    <label>
                      <input
                        type="checkbox"
                        checked={bind}
                        onChange={(e) => setBind(e.target.checked)}
                      />{" "}
                      Link to {lib.who}
                    </label>
                  )}
                  {!lib.enabled && (
                    <label>
                      <input
                        type="checkbox"
                        checked={enable}
                        onChange={(e) => setEnable(e.target.checked)}
                      />{" "}
                      Enable Upgrade Comparison
                    </label>
                  )}
                </div>
                {preview.inferredOffence && (
                  <small className="advisor-summary">
                    Suggested from {preview.skill} ·{" "}
                    {preview.inferredOffence === "attack"
                      ? "Weapon attack"
                      : "Spell"}
                  </small>
                )}
                <Options value={prefs} save={setPrefs} disabled={busy} />
                <div className="advisor-line advisor-summary">
                  <PoeButton
                    variant="gold"
                    disabled={busy || !label.trim()}
                    onClick={() =>
                      void change({
                        action: "import",
                        token: request.current,
                        label: label.trim(),
                        binding: bind ? lib.who : null,
                        enable,
                        preferences: prefs,
                      })
                    }
                  >
                    Save build
                  </PoeButton>
                  <PoeButton disabled={busy} onClick={cancel}>
                    Cancel
                  </PoeButton>
                </div>
              </>
            ) : null}
            <div className="advisor-body">
              <p>
                Compare a copied item with your equipped gear. Review damage,
                defences and resistance changes before swapping.
              </p>
              <p className="advisor-muted">
                {desktop
                  ? "Snapshots may contain notes. They’re encrypted for this Windows account. Your original files stay unchanged."
                  : "Browser previews last for this session. Open the desktop app for saved builds and link imports."}
              </p>
            </div>
          </PoePanel>
        </div>
      )}
      {lib && !showImport && (
        <div className="advisor-columns">
          <PoePanel heading="Saved builds">
            <div className="advisor-line advisor-summary">
              <FlatSelect
                ariaLabel="Saved builds"
                value={id}
                options={lib.profiles.map((p) => ({
                  value: p.id,
                  label: p.label + (p.binding ? " · " + p.binding : ""),
                }))}
                onChange={(v) => {
                  setId(v);
                  setError("");
                }}
              />
              {profile && (
                <PoeButton
                  disabled={busy}
                  variant="bronze"
                  onClick={() =>
                    void change({ action: profile.active ? "clear" : "select" })
                  }
                >
                  {profile.active ? "Deselect" : "Use build"}
                </PoeButton>
              )}
              <PoeButton
                aria-label="Delete build"
                disabled={busy}
                onClick={() => setDeleting(true)}
              >
                <Trash2 size={14} />
              </PoeButton>
            </div>
            {deleting && (
              <div className="advisor-line advisor-summary">
                Delete {profile?.label}?
                <PoeButton
                  disabled={busy}
                  variant="crimson"
                  onClick={() => void change({ action: "delete" })}
                >
                  Delete
                </PoeButton>
                <PoeButton onClick={() => setDeleting(false)}>Keep</PoeButton>
              </div>
            )}
            {detail && (
              <Overview
                {...detail}
                pick={(k) => {
                  setSlot(k);
                  setPaste("");
                  setError("");
                }}
              />
            )}
          </PoePanel>
          {detail && (
            <div className="flex flex-col gap-3">
              <PoePanel heading="Equipped item">
                <div className="advisor-body">
                  <FlatSelect
                    ariaLabel="Equipped slot"
                    value={slot}
                    placeholder="Choose a slot"
                    options={positions.map((value) => ({
                      value,
                      label: value,
                    }))}
                    onChange={(v) => {
                      setSlot(v);
                      setPaste("");
                    }}
                  />
                  {slot && (
                    <small>
                      Equipped · {detail.current[slot]?.name || "Empty"}
                    </small>
                  )}
                  <textarea
                    disabled={!slot}
                    aria-label="Copied item"
                    placeholder="Paste the item you copied with Ctrl+C"
                    rows={4}
                    value={paste}
                    maxLength={65536}
                    onChange={(e) => setPaste(e.target.value)}
                  />
                  {replacement && <small>Replacement · {replacement}</small>}
                  <div className="advisor-line">
                    <PoeButton
                      variant="bronze"
                      disabled={busy || !slot || !paste.trim()}
                      onClick={() =>
                        void change({ action: "override", slot, text: paste })
                      }
                    >
                      <ClipboardPaste size={14} /> Update slot
                    </PoeButton>
                    {detail.overrides.includes(slot) && (
                      <PoeButton
                        disabled={busy}
                        onClick={() =>
                          void change({ action: "override", slot, text: null })
                        }
                      >
                        Reset to import
                      </PoeButton>
                    )}
                  </div>
                </div>
              </PoePanel>
              <PoePanel heading="Preferences">
                <Options
                  disabled={busy}
                  value={detail.preferences}
                  save={(preferences) =>
                    void change({ action: "options", preferences })
                  }
                />
              </PoePanel>
            </div>
          )}
        </div>
      )}
    </section>
  );
}
