import { useState } from "react";
import { FolderSearch, PackageOpen } from "lucide-react";
import { PoeButton, PoePanel, PoePlate } from "@/components/poe2";
import { isTauriRuntime } from "@/lib/tauri";
import { advisor } from "@/lib/buildAdvisor/ipc";
import "./build.css";

export default function BuildEnginePanel() {
  const [state, setState] = useState("");
  const [busy, setBusy] = useState(false);
  async function detect(browse: boolean) {
    setBusy(true);
    try {
      const local = await advisor<{
        version: string;
        architecture: string;
      } | null>("pob2_detect_local", { browse });
      setState(
        local
          ? `Local PoB2 Detected · v${local.version} · ${local.architecture}`
          : "No compatible desktop installation found.",
      );
    } catch {
      setState("Couldn’t inspect that folder. Choose the PoB2 program folder.");
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="advisor poe-scroll">
      <PoePanel heading="PoB2 Engine">
        <div className="advisor-body">
          <div className="advisor-line">
            <PackageOpen aria-hidden size={22} />
            <strong>Optional add-on</strong>
            <PoePlate tone="iron">Not Installed</PoePlate>
            <span>0 bytes</span>
          </div>
          <p>
            Exact comparisons aren't available for this version yet. Estimates
            still work.
          </p>
          <p className="advisor-muted">
            You can check for an existing desktop installation. ExileVault won’t
            launch it or change any files.
          </p>
          {isTauriRuntime() ? (
            <div className="advisor-line">
              <PoeButton
                disabled={busy}
                variant="bronze"
                onClick={() => void detect(false)}
              >
                <FolderSearch size={15} /> Detect Local PoB2
              </PoeButton>
              <PoeButton disabled={busy} onClick={() => void detect(true)}>
                Choose portable folder
              </PoeButton>
            </div>
          ) : (
            <p>Open the desktop app to detect a local installation.</p>
          )}
          <p role="status">{busy ? "Checking installed programs…" : state}</p>
        </div>
      </PoePanel>
    </section>
  );
}
