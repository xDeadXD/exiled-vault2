import { evaluateWaystoneTooltipLocal } from "@/lib/waystoneRegex";
import type { WaystoneCatalog, WaystoneRegexSelectionInput, WaystoneTestResult } from "@/types/app";

interface WorkerRequest {
  id: number;
  catalog: WaystoneCatalog;
  selection: WaystoneRegexSelectionInput;
  tooltip: string;
  gameLanguage?: string | null;
}

interface WorkerResponse {
  id: number;
  result: WaystoneTestResult;
}

self.onmessage = (event: MessageEvent<WorkerRequest>) => {
  const { id, catalog, selection, tooltip, gameLanguage } = event.data;
  try {
    const result = evaluateWaystoneTooltipLocal(catalog, selection, tooltip, gameLanguage);
    (self as unknown as Worker).postMessage({ id, result } satisfies WorkerResponse);
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    const result: WaystoneTestResult = {
      status: "invalid",
      query: "",
      summary: msg,
      error: msg,
      firstFailure: null,
      failures: [],
      clauses: [],
    };
    (self as unknown as Worker).postMessage({ id, result } satisfies WorkerResponse);
  }
};
