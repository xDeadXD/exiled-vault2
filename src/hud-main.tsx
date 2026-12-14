import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { HudApp } from "./HudApp";
import { ErrorBoundary } from "./components/ui/ErrorBoundary";
import {
  dismissOverlayToGame,
  setHudInteractiveRects,
  setHudPointerDragging,
} from "./lib/tauri";
import "./styles/index.css";

function releaseHudInputSafetyLock() {
  void setHudPointerDragging(false).catch(() => {});
  void setHudInteractiveRects([]).catch(() => {});
  void dismissOverlayToGame("hud").catch(() => {});
}

createRoot(document.getElementById("hud-root")!).render(
  <StrictMode>
    <ErrorBoundary compactHud onError={releaseHudInputSafetyLock}>
      <HudApp />
    </ErrorBoundary>
  </StrictMode>,
);
