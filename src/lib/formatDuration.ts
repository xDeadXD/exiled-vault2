import { POE2_CLASS_CRESTS } from "@/lib/assets";

export function formatDurationMMSS(totalSecs: number): string {
  const clamped = Math.max(0, Math.round(totalSecs));
  const hrs = Math.floor(clamped / 3600);
  const mins = Math.floor((clamped % 3600) / 60);
  const secs = clamped % 60;
  if (hrs > 0) {
    return `${String(hrs).padStart(2, "0")}:${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
  }
  return `${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
}

export function formatDurationHHMMSS(totalSecs: number): string {
  const clamped = Math.max(0, Math.round(totalSecs));
  const hrs = Math.floor(clamped / 3600);
  const mins = Math.floor((clamped % 3600) / 60);
  const secs = clamped % 60;
  return `${String(hrs).padStart(2, "0")}:${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
}

export function resolveClassCrestUrl(className?: string | null): string {
  const lower = (className ?? "").toLowerCase();
  if (lower.includes("monk") || lower.includes("invoker") || lower.includes("acolyte")) {
    return POE2_CLASS_CRESTS.monk;
  }
  if (lower.includes("ranger") || lower.includes("deadeye") || lower.includes("pathfinder")) {
    return POE2_CLASS_CRESTS.ranger;
  }
  if (lower.includes("sorceress") || lower.includes("stormweaver") || lower.includes("chronomancer")) {
    return POE2_CLASS_CRESTS.sorceress;
  }
  if (lower.includes("warrior") || lower.includes("titan") || lower.includes("warbringer") || lower.includes("smith")) {
    return POE2_CLASS_CRESTS.warrior;
  }
  if (lower.includes("witch") || lower.includes("infernalist") || lower.includes("blood mage") || lower.includes("lich")) {
    return POE2_CLASS_CRESTS.witch;
  }
  return POE2_CLASS_CRESTS.mercenary;
}
