import { useEffect, useId, useMemo, useRef, useState } from "react";
import { AlertTriangle, RotateCcw, Trash2, UserCheck, Users } from "lucide-react";
import { PoeButton, PoeCloseButton, PoePanel } from "@/components/poe2";
import { SelectField, type SelectOption } from "@/components/ui/SelectField";
import { useMappingStore } from "@/store/useMappingStore";
import type { CharacterChoiceSummary } from "@/types/app";

interface MyCharacterPickerProps {
  league: string;
  compact?: boolean;
  className?: string;
}

function formatChoiceOptionLabel(c: CharacterChoiceSummary): string {
  const meta: string[] = [];
  if (c.level !== null) meta.push(`Lv.${c.level}`);
  if (c.className) meta.push(c.className);
  if (c.unverified) meta.push("Confirm to pin");
  return meta.length > 0 ? `${c.characterName} · ${meta.join(" ")}` : c.characterName;
}

export function MyCharacterPicker({
  league,
  compact = false,
  className = "",
}: MyCharacterPickerProps) {
  const selectId = useId();
  const dashboard = useMappingStore((s) => s.dashboard);
  const identityBusy = useMappingStore((s) => s.identityBusy);
  const error = useMappingStore((s) => s.error);
  const setPinnedCharacter = useMappingStore((s) => s.setPinnedCharacter);
  const removeCharacterHistory = useMappingStore((s) => s.removeCharacterHistory);
  const allowCharacterDetection = useMappingStore((s) => s.allowCharacterDetection);
  const clearError = useMappingStore((s) => s.clearError);

  const [historyOpen, setHistoryOpen] = useState(false);
  const [confirmTarget, setConfirmTarget] = useState<CharacterChoiceSummary | null>(null);
  const [statusNote, setStatusNote] = useState<string | null>(null);

  const manageTriggerRef = useRef<HTMLButtonElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);
  const statusTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const pinnedName = dashboard?.pinnedCharacterName ?? null;
  const pinConflict = Boolean(dashboard?.pinConflict);
  const profile = dashboard?.characterProfile ?? null;
  const choices = dashboard?.characterChoices ?? [];
  const removedNames = dashboard?.removedCharacterNames ?? [];

  const historyRows = useMemo(
    () => choices.filter((c) => c.levelRowCount > 0),
    [choices],
  );
  const unverifiedCount = useMemo(
    () => choices.filter((c) => c.unverified && c.canPin).length,
    [choices],
  );

  const options = useMemo<SelectOption[]>(() => {
    const autoLabel = pinnedName
      ? "Auto (use confirmed character)"
      : profile
        ? `Auto · ${profile.characterName}`
        : "Auto (confirm character to track)";
    const list: SelectOption[] = [{ value: "", label: autoLabel }];
    const seen = new Set<string>([""]);
    for (const c of choices) {
      if (!c.canPin) continue;
      if (seen.has(c.characterName)) continue;
      seen.add(c.characterName);
      list.push({
        value: c.characterName,
        label: formatChoiceOptionLabel(c),
      });
    }
    if (pinnedName && !seen.has(pinnedName)) {
      list.push({ value: pinnedName, label: `${pinnedName} (Pinned)` });
    }
    return list;
  }, [choices, pinnedName, profile]);

  const showTransientNote = (msg: string) => {
    setStatusNote(msg);
    if (statusTimerRef.current) clearTimeout(statusTimerRef.current);
    statusTimerRef.current = setTimeout(() => setStatusNote(null), 3200);
  };

  useEffect(() => {
    return () => {
      if (statusTimerRef.current) clearTimeout(statusTimerRef.current);
    };
  }, []);

  // Close history popover on Escape or outside click, restoring focus to Manage History trigger
  useEffect(() => {
    if (!historyOpen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        if (confirmTarget) {
          setConfirmTarget(null);
        } else {
          setHistoryOpen(false);
          manageTriggerRef.current?.focus();
        }
      }
    };
    const onPointerDown = (e: PointerEvent) => {
      const target = e.target;
      if (
        target instanceof Node &&
        (panelRef.current?.contains(target) || manageTriggerRef.current?.contains(target))
      ) {
        return;
      }
      setConfirmTarget(null);
      setHistoryOpen(false);
    };
    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("pointerdown", onPointerDown, true);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("pointerdown", onPointerDown, true);
    };
  }, [historyOpen, confirmTarget]);

  // Clear pending confirmation when league changes
  useEffect(() => {
    setConfirmTarget(null);
  }, [league]);

  const handleSelectChange = async (value: string) => {
    if (identityBusy) return;
    clearError();
    const target = value.trim() ? value : null;
    const ok = await setPinnedCharacter(league, target);
    if (ok) {
      showTransientNote(
        target
          ? `Confirmed ${target} for ${league}. Use Import Today's Log anytime to recover earlier splits.`
          : `Switched to Auto (retaining confirmed character).`,
      );
    }
  };

  const handleConfirmRemove = async () => {
    if (!confirmTarget || identityBusy) return;
    clearError();
    const target = confirmTarget;
    const ok = await removeCharacterHistory(league, target.characterName, target.levelRowCount);
    if (ok) {
      setConfirmTarget(null);
      showTransientNote(
        `Removed ${target.levelRowCount} level ${target.levelRowCount === 1 ? "record" : "records"} for ${target.characterName}.`,
      );
    }
  };

  const handleAllowFuture = async (name: string) => {
    if (identityBusy) return;
    clearError();
    const ok = await allowCharacterDetection(league, name);
    if (ok) {
      showTransientNote(`Allowed future detection for ${name}.`);
    }
  };

  const selectedValue = pinnedName ?? "";
  const hasManageContent = historyRows.length > 0 || removedNames.length > 0;

  return (
    <div className={`relative flex flex-col gap-1.5 ${className}`}>
      <div className="flex flex-wrap items-center gap-1.5">
        <label
          htmlFor={selectId}
          className="inline-flex items-center gap-1 text-[11px] font-medium text-[#C5BCB0]"
        >
          <UserCheck className="h-3.5 w-3.5 text-[#A48B62]" />
          <span>My Character</span>
        </label>

        <SelectField
          id={selectId}
          ariaLabel="My Character"
          value={selectedValue}
          options={options}
          compact={compact}
          onChange={(val) => void handleSelectChange(val)}
          wrapperClassName={compact ? "min-w-[170px] max-w-[240px]" : "min-w-[196px] max-w-[270px]"}
          buttonClassName={compact ? "w-full text-[11.5px]" : "h-[32px] w-full text-[12px]"}
        />

        <button
          ref={manageTriggerRef}
          type="button"
          onClick={() => {
            setConfirmTarget(null);
            setHistoryOpen((v) => !v);
          }}
          aria-expanded={historyOpen}
          disabled={identityBusy}
          title="Remove accidental party member level records or re-allow ignored names"
          className="inline-flex h-[28px] items-center gap-1 border border-[#4A4033] bg-[#1A1713] px-2 text-[11px] font-medium text-[#C5BCB0] transition-colors hover:border-[#7E6A4A] hover:text-[#EDE5D5] disabled:opacity-50"
        >
          <Users className="h-3 w-3 text-[#A48B62]" />
          <span>{compact ? "History" : "Manage History"}</span>
          {hasManageContent && (
            <span className="border border-[#3A3227] bg-[#120F0C] px-1 text-[10px] tabular-nums text-[#DFC38E]">
              {historyRows.length + removedNames.length}
            </span>
          )}
        </button>

        {!profile && !pinConflict && (unverifiedCount > 0 || choices.some((c) => c.canPin)) && (
          <span
            className="text-[11px] text-[#D99B38]"
            title="Select your character once in the picker before levels are tracked."
          >
            Confirm your character to track levels
            {unverifiedCount > 0 ? ` (${unverifiedCount} detected)` : ""}
          </span>
        )}
        {profile && unverifiedCount > 0 && !pinnedName && (
          <span
            className="text-[11px] text-[#D99B38]"
            title="Unfamiliar character names need your confirmation before being tracked."
          >
            {unverifiedCount === 1
              ? "1 unverified name in picker"
              : `${unverifiedCount} unverified names in picker`}
          </span>
        )}
      </div>

      {pinConflict && (
        <div
          role="alert"
          className="flex flex-wrap items-center justify-between gap-2 border border-[#8C6429] bg-[#241A10] px-2.5 py-1.5 text-[11.5px] text-[#E6C37A]"
        >
          <span className="inline-flex items-center gap-1.5">
            <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-[#D99B38]" />
            <span>
              Choose your character again —{" "}
              <strong className="font-semibold text-[#EDE5D5]">{pinnedName}</strong> matched
              another player in your log.
            </span>
          </span>
          <PoeButton
            size="xs"
            variant="bronze"
            disabled={identityBusy}
            onClick={() => void handleSelectChange("")}
          >
            Switch to Auto
          </PoeButton>
        </div>
      )}

      {statusNote && (
        <div className="text-[11px] text-[#9dc99d]" role="status">
          {statusNote}
        </div>
      )}

      {error && historyOpen && (
        <div
          role="alert"
          className="flex items-center justify-between gap-2 border border-[#7A3535] bg-[#261414] px-2.5 py-1.5 text-[11px] text-[#F1A3A3]"
        >
          <span className="min-w-0 break-words">{error}</span>
          <PoeCloseButton aria-label="Dismiss error" onClick={clearError} />
        </div>
      )}

      {historyOpen && (
        <div
          ref={panelRef}
          className="absolute top-[calc(100%+4px)] left-0 z-40 w-[min(430px,calc(100vw-48px))]"
        >
          <PoePanel variant="recessed" className="border border-[#6E5D42] bg-[#14110E] p-3 shadow-[0_12px_30px_rgba(0,0,0,0.88)]">
            <div className="mb-2 flex items-center justify-between border-b border-[#2A251F] pb-1.5">
              <div>
                <div className="font-poe text-[13px] font-semibold text-[#EDE5D5]">
                  Character Level History · {league}
                </div>
                <div className="text-[10.5px] text-[#857C6E]">
                  Remove accidental party members from level records. Map runs stay intact.
                </div>
              </div>
              <PoeCloseButton
                aria-label="Close history manager"
                onClick={() => {
                  setConfirmTarget(null);
                  setHistoryOpen(false);
                  manageTriggerRef.current?.focus();
                }}
              />
            </div>

            {confirmTarget && (
              <div
                role="dialog"
                aria-label="Confirm character history removal"
                className="mb-2.5 border border-[#8C6429] bg-[#241A10] p-2.5 text-[11.5px] text-[#EDE5D5]"
              >
                <p className="leading-snug">
                  Remove{" "}
                  <strong className="tabular-nums text-[#DFC38E]">
                    {confirmTarget.levelRowCount}
                  </strong>{" "}
                  level {confirmTarget.levelRowCount === 1 ? "record" : "records"} for{" "}
                  <strong className="text-[#EDE5D5]">{confirmTarget.characterName}</strong> in{" "}
                  <strong className="text-[#EDE5D5]">{league}</strong>? Future detections will be
                  ignored until you allow them. Map history stays.
                </p>
                <div className="mt-2 flex items-center justify-end gap-2">
                  <PoeButton
                    size="xs"
                    variant="iron"
                    disabled={identityBusy}
                    onClick={() => setConfirmTarget(null)}
                  >
                    Cancel
                  </PoeButton>
                  <PoeButton
                    size="xs"
                    variant="crimson"
                    disabled={identityBusy}
                    onClick={() => void handleConfirmRemove()}
                  >
                    {identityBusy ? "Removing…" : "Confirm Remove"}
                  </PoeButton>
                </div>
              </div>
            )}

            {historyRows.length === 0 ? (
              <div className="border border-[#2A251F] bg-[#110F0D] px-2.5 py-2 text-[11.5px] text-[#857C6E]">
                No level history recorded in {league} yet.
              </div>
            ) : (
              <div className="flex max-h-[210px] flex-col gap-1 overflow-y-auto pr-0.5">
                {historyRows.map((choice) => {
                  const isPinnedRow = !choice.canRemove && Boolean(pinnedName);
                  return (
                    <div
                      key={choice.characterName}
                      className="flex items-center justify-between gap-2 border border-[#2A251F] bg-[#1A1713] px-2.5 py-1.5"
                    >
                      <div className="min-w-0">
                        <div className="truncate text-[12px] font-medium text-[#EDE5D5]">
                          {choice.characterName}
                          {choice.level !== null && (
                            <span className="ml-1.5 text-[11px] tabular-nums text-[#DFC38E]">
                              Lv.{choice.level}
                            </span>
                          )}
                          {choice.className && (
                            <span className="ml-1.5 text-[11px] text-[#C5BCB0]">
                              {choice.className}
                            </span>
                          )}
                        </div>
                        <div className="text-[10.5px] tabular-nums text-[#857C6E]">
                          {choice.levelRowCount} level{" "}
                          {choice.levelRowCount === 1 ? "record" : "records"}
                          {isPinnedRow ? " · Active pin (switch to Auto first to remove)" : ""}
                        </div>
                      </div>
                      <PoeButton
                        size="xs"
                        variant="crimson"
                        disabled={identityBusy || !choice.canRemove}
                        title={
                          choice.canRemove
                            ? `Remove ${choice.levelRowCount} level records for ${choice.characterName}`
                            : "Switch to Auto or pin another character before removing this entry."
                        }
                        onClick={() => setConfirmTarget(choice)}
                      >
                        <Trash2 className="h-3 w-3" />
                        <span>Remove from history</span>
                      </PoeButton>
                    </div>
                  );
                })}
              </div>
            )}

            {removedNames.length > 0 && (
              <div className="mt-2.5 border-t border-[#2A251F] pt-2">
                <div className="mb-1 text-[11px] font-semibold text-[#C5BCB0]">
                  Ignored Names
                </div>
                <p className="mb-1.5 text-[10.5px] text-[#857C6E]">
                  Allowing future detection lets new level-ups appear again. Previously removed
                  records require re-importing your log.
                </p>
                <div className="flex max-h-[120px] flex-col gap-1 overflow-y-auto pr-0.5">
                  {removedNames.map((name) => (
                    <div
                      key={name}
                      className="flex items-center justify-between gap-2 border border-[#2A251F] bg-[#110F0D] px-2.5 py-1"
                    >
                      <span className="truncate text-[11.5px] text-[#C5BCB0]">{name}</span>
                      <PoeButton
                        size="xs"
                        variant="bronze"
                        disabled={identityBusy}
                        onClick={() => void handleAllowFuture(name)}
                      >
                        <RotateCcw className="h-3 w-3" />
                        <span>Allow future detection</span>
                      </PoeButton>
                    </div>
                  ))}
                </div>
              </div>
            )}
          </PoePanel>
        </div>
      )}
    </div>
  );
}
