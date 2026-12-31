import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime, listenTauriEvent } from "@/lib/tauri";
import type { Candidate, Comparison, Context } from "@/types/buildAdvisor";

export async function advisor<T>(
  command: string,
  args: Record<string, unknown> = {},
): Promise<T> {
  if (import.meta.env.DEV && !isTauriRuntime()) {
    const dev = await import("./preview");
    return (await dev.previewCommand(command, args)) as T;
  }
  return invoke<T>(command, args);
}

export function subscribeBuilds(refresh: () => void) {
  let disposed = false;
  const changed = () => {
    if (!disposed) refresh();
  };
  const unlisten = listenTauriEvent("build-advisor-changed", changed);
  void unlisten.then(changed);
  if (import.meta.env.DEV)
    window.addEventListener("build-advisor-changed", changed);
  return () => {
    disposed = true;
    void unlisten.then((stop) => stop());
    if (import.meta.env.DEV)
      window.removeEventListener("build-advisor-changed", changed);
  };
}

type Work = {
  candidate: Candidate;
  key: string;
  context: Context;
  actual: boolean;
  consumers: Set<(v: Comparison[]) => void>;
  size: number;
};
const queue = new Map<string, Work>();
const results = new Map<string, Comparison[]>();
let busy = false;
let epoch = 0;

async function drain() {
  if (busy || !queue.size) return;
  busy = true;
  const started = epoch;
  const batch: Work[] = [];
  let size = 0;
  for (const work of queue.values()) {
    if (batch.length === 16 || size + work.size > 524288) break;
    if (
      batch.length &&
      (work.context.token !== batch[0].context.token ||
        work.actual !== batch[0].actual)
    )
      continue;
    queue.delete(work.key);
    batch.push(work);
    size += work.size;
  }
  try {
    const data = await advisor<Comparison[][]>("build_compare_batch", {
      token: batch[0].context.token,
      actual: batch[0].actual,
      candidates: batch.map((w) => w.candidate),
    });
    if (started !== epoch) return;
    batch.forEach((w, i) => {
      if (!w.consumers.size) return;
      if (results.size >= 128) results.delete(results.keys().next().value!);
      results.set(w.key, data[i] ?? []);
      w.consumers.forEach((cb) => cb(data[i] ?? []));
    });
  } catch {
    if (started !== epoch) return;
    batch.forEach((w) => w.consumers.forEach((cb) => cb([])));
  } finally {
    busy = false;
    void drain();
  }
}
export function requestComparison(
  context: Context,
  candidate: Candidate,
  actual: boolean,
  cb: (rows: Comparison[]) => void,
) {
  const key = JSON.stringify([context.token, actual, candidate]);
  const cached = results.get(key);
  if (cached) {
    cb(cached);
    return;
  }
  const size = new TextEncoder().encode(
    candidate.source === "clipboard" ? candidate.text : candidate.json,
  ).length;
  if (size > 131072) return;
  const work = queue.get(key) ?? {
    candidate,
    key,
    context,
    actual,
    size,
    consumers: new Set(),
  };
  work.consumers.add(cb);
  queue.set(key, work);
  queueMicrotask(drain);
  return () => {
    work.consumers.delete(cb);
    if (!work.consumers.size && queue.get(key) === work) queue.delete(key);
  };
}

let session: Promise<Context | null> | undefined;
let close: (() => void) | undefined;
const observers = new Set<() => void>();
export function watchContext(onChange: () => void) {
  observers.add(onChange);
  close ??= subscribeBuilds(invalidate);
  if (session) onChange();
  return () => {
    observers.delete(onChange);
    if (!observers.size) {
      close?.();
      close = undefined;
      invalidate();
    }
  };
}
export function invalidate() {
  epoch++;
  session = undefined;
  queue.clear();
  results.clear();
  observers.forEach((f) => f());
}
export function activeContext() {
  return (session ??= advisor<Context | null>("build_context").catch(
    () => null,
  ));
}
