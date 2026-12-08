import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { HudApp } from "./HudApp";
import "./styles/index.css";

createRoot(document.getElementById("hud-root")!).render(
  <StrictMode>
    <HudApp />
  </StrictMode>,
);
