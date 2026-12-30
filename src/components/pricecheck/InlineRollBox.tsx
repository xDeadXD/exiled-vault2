import { useEffect, useId, useRef, useState } from "react";
import { formatInlineRoll, parseInlineRoll, type RollBounds, type RollPolicy } from "@/lib/inlineRoll";
import { RANGE_AUTO_SEARCH_DEBOUNCE_MS, usePriceCheckStore } from "@/store/usePriceCheckStore";

interface InlineRollProps {
  id: string;
  league: string;
  label: string;
  bounds: RollBounds;
  policy: RollPolicy;
  plus?: boolean;
  placeholder?: string;
  minimumOnly?: boolean;
  commit: (bounds: RollBounds, delay: number | null) => void;
}

const hint = "38 (min) · 30-45 (range) · 45-45 (exact) · --45 (max) · -60 -- -50 (negatives)";
const stop = (event: React.SyntheticEvent) => event.stopPropagation();

export function InlineRollBox(props: InlineRollProps) {
  const epoch = usePriceCheckStore(s => s.draftEpoch);
  const committed = formatInlineRoll(props.bounds, props.policy);
  return <RollDraft key={`${epoch}:${props.id}:${committed}`} {...props} epoch={epoch} committed={committed} />;
}

function RollDraft({ id, league, label, committed, epoch, policy, plus, placeholder, minimumOnly, commit }:
  InlineRollProps & { epoch: number; committed: string }) {
  const [draft, setDraft] = useState<string | null>(null);
  const dirty = useRef(false);
  const errorId = useId();
  const pending = usePriceCheckStore(s => s.setDraftPending);
  useEffect(() => () => pending(id, false, epoch), [pending, id, epoch]);

  const text = draft ?? committed;
  const result = parseInlineRoll(text, policy);
  const problem = draft === null ? "" : result.kind === "invalid" ? result.reason :
    result.kind === "incomplete" ? "Finish the value" :
    minimumOnly && result.bounds.max !== null ? "Enter only a minimum" : "";
  const help = minimumOnly ? "Enter one minimum per modifier" :
    policy.domain === "negated" ? hint.replace("38 (min)", "38 (max −38)") :
    policy.domain === "nonnegative" ? hint.replace("-60 -- -50 (negatives)", "-45 (max)") : hint;

  function revert() {
    dirty.current = false;
    setDraft(null);
    pending(id, false, epoch);
  }
  function finish(enter: boolean) {
    const state = usePriceCheckStore.getState();
    if (state.draftEpoch !== epoch || problem) return;
    if (dirty.current && result.kind === "valid") {
      revert();
      commit(result.bounds, enter ? null : RANGE_AUTO_SEARCH_DEBOUNCE_MS);
    }
    if (enter) void usePriceCheckStore.getState().runSearch(league);
  }

  return <>
    {plus && result.kind === "valid" && result.bounds.min !== null && result.bounds.min >= 0 ? "+" : null}
    <input type="text" className="poe-roll" aria-label={label} title={help}
      placeholder={placeholder} spellCheck={false} autoComplete="off" value={text}
      aria-invalid={Boolean(problem)} aria-describedby={problem ? errorId : undefined}
      style={{ width: `calc(${Math.max(2, text.length)}ch + 10px)` }}
      onPointerDown={stop} onClick={stop} onDoubleClick={stop} onFocus={stop}
      onChange={e => {
        const next = e.currentTarget.value;
        dirty.current = next !== committed;
        setDraft(dirty.current ? next : null);
        pending(id, dirty.current, epoch);
      }}
      onBlur={() => finish(false)}
      onKeyDown={e => {
        if (e.key === "Escape" && !dirty.current && !e.nativeEvent.isComposing) return;
        e.stopPropagation();
        if (e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) return;
        if (e.key === "Escape") { e.preventDefault(); revert(); }
        if (e.key === "Enter") { e.preventDefault(); if (!e.repeat) finish(true); }
      }} />
    {minimumOnly && <button type="button" className="poe-scope" onClick={() => {
      revert();
      commit({ min: null, max: null }, RANGE_AUTO_SEARCH_DEBOUNCE_MS);
    }}>Clear</button>}
    {problem && <small id={errorId} className="poe-roll-error">{problem}</small>}
  </>;
}
