# ExileVault II

A lightweight, native Windows overlay & companion application for **Path of Exile 2**, built with **Tauri v2 (Rust)**, **React 19 / TypeScript / Tailwind CSS v4**, and **SQLite**.

> **Strict GGG Terms of Service Compliance:** ExileVault II never reads game memory, never injects DLLs, never sniffs packets, and enforces at most **one client/server action per manual user input**.

---

## Features

- **In-Game Price Checker (`Ctrl+D`):** Full PoE 2 clipboard parser (`Ctrl+C` / `Ctrl+Alt+C`), official PoE 2 rarity nameplates, hover modifier cards (Affix Type, Tier, Modifier Level, Roll Range & Quality), slot-aware Smart Value auto-selection, inline Combined Complex-Query groups (`SUM` / `CNT >= K`), and instant `poe.ninja` Currency Exchange Cards across all 14 categories.
- **Complex Query Builder & Live Search:** Nested `AND` / `NOT` / `IF` / `COUNT` / `WEIGHT` stat groups, saved query folders, raw JSON import/export, one-click Auto-Relax, and WebSocket / Polite Polling Live Search alerts.
- **Live Economy & Currency Converter:** 14 PoE 2 Exchange categories from `poe.ninja`, 7-day sparklines, Market Watch movers, live `Divine <-> Exalt` ratio ticker, and bidirectional Currency Converter.
- **Stash Value Tracker & Specialty Slot Overlay:** Guided 10-Stash Setup (`~price 99 waystone-1..10` or private Unit-Price-Only mode), `Player` vs `Merchant` presets, and click-through live price overlays across `Abyss`, `Currency`, `Socketables` (all 5 sub-tabs), `Essence`, `Breach`, `Delirium`, `Ritual`, and `Fragments` (Hideout-only auto-sync with automatic suppression on empty/regular tabs).
- **Merchant Ledger, Campaign Guide & Mapping:** Encrypted local session storage, rate-guarded Merchant sales history, `Ctrl+Shift+B` purchase capture, auto-advancing Campaign Guide & Act Tracker HUD (auto-hides in Endgame), Endgame-gated Session Wealth (`curr/h`) HUD, Mapping Summary, and Trade Companion whisper cards (hidden when idle).
- **Waystone Regex, Cheat Sheets & OBS Death Replay:** 250-character Waystone search regex builder with Price Check danger callouts, PoE 2 Cheat Sheets, OBS WebSocket v5 automatic death clips, PoE-focused-only `F5` (`/hideout`) & `F6` (`/dnd`), and minimize-to-tray support.

---

## Screenshots

<img width="954" height="599" alt="{78AE4605-5279-4C61-A76D-6A19EF458806}" src="https://github.com/user-attachments/assets/c597c595-b2cb-4f1c-bc7c-b38014b8e743" />
<img width="954" height="598" alt="{3DE18F12-7845-424C-8498-4A5383CD890D}" src="https://github.com/user-attachments/assets/69d5c4e9-20e9-40bb-b89c-492cc9b4ba8b" />
<img width="1920" height="1080" alt="{C872EE8D-5099-48F8-A112-3781AD9AA7DD}" src="https://github.com/user-attachments/assets/6a136138-df9d-4abe-98b4-7f08b4862122" />
<img width="1920" height="1080" alt="{EEC36E25-CFB0-4D4E-B71F-E6B3D99C1F8B}" src="https://github.com/user-attachments/assets/aed80fa3-46ef-4fee-b78b-6b3fe6c15b96" />
<img width="1920" height="1080" alt="{CFB39E3B-8183-4012-BB38-7330B41A20F1}" src="https://github.com/user-attachments/assets/7be1a0be-f3c2-4fdd-b7ea-bf7185ae3d8a" />

---

## Default Hotkeys

| Hotkey | Action |
| :--- | :--- |
| `Ctrl+D` | Price Check hovered item at cursor |
| `Shift+Space` | Toggle main ExileVault II window over PoE 2 |
| `F8` | Toggle Floating HUD Edit / Drag mode |
| `Ctrl+Shift+V` | Toggle Stash Slot Price Overlay |
| `Alt+Left` / `Alt+Right` | Cycle Stash Overlay tabs |
| `Alt+Down` / `Alt+Up` | Cycle Specialty sub-tabs / Currency display (`Auto` / `Div` / `Ex`) |
| `Ctrl+Shift+B` | Quick Purchase Capture (Merchant Ledger) |
| `Ctrl+Shift+C` | Manual Stash Clipboard Scan (private tabs) |
| `F5` / `F6` | `/hideout` and `/dnd` (active **only** while PoE 2 is focused) |
| `Esc` | Close interactive overlay and restore focus to PoE 2 |

---

## Screenshots

<img width="954" height="599" alt="{78AE4605-5279-4C61-A76D-6A19EF458806}" src="https://github.com/user-attachments/assets/c597c595-b2cb-4f1c-bc7c-b38014b8e743" />
<img width="954" height="598" alt="{3DE18F12-7845-424C-8498-4A5383CD890D}" src="https://github.com/user-attachments/assets/69d5c4e9-20e9-40bb-b89c-492cc9b4ba8b" />
<img width="1920" height="1080" alt="{C872EE8D-5099-48F8-A112-3781AD9AA7DD}" src="https://github.com/user-attachments/assets/6a136138-df9d-4abe-98b4-7f08b4862122" />
<img width="1920" height="1080" alt="{EEC36E25-CFB0-4D4E-B71F-E6B3D99C1F8B}" src="https://github.com/user-attachments/assets/aed80fa3-46ef-4fee-b78b-6b3fe6c15b96" />
<img width="1920" height="1080" alt="{CFB39E3B-8183-4012-BB38-7330B41A20F1}" src="https://github.com/user-attachments/assets/7be1a0be-f3c2-4fdd-b7ea-bf7185ae3d8a" />
<img width="813" height="831" alt="image" src="https://github.com/user-attachments/assets/5558f54b-c0db-410a-928e-466e08a4b9a9" />
<img width="812" height="1268" alt="image" src="https://github.com/user-attachments/assets/b207aca4-48a9-45b0-851e-b49de98a9da6" />

---

## Build From Source (Windows)

### Prerequisites
- **Node.js 22+**
- **Rust (`rustup` with `stable-x86_64-pc-windows-msvc`)**
- **Visual Studio Build Tools (C++ Desktop Development + Windows SDK)**
- **Microsoft Edge WebView2 Runtime**

### Commands
```powershell
npm install
npm run tauri dev
```

Build Windows installers (`.msi` and `.exe`):
```powershell
npx tsc --noEmit
npm run build
npm run tauri build
```

---

## Attribution & Disclaimer
- Path of Exile 2 UI markers, world-map icons, nameplate textures, and illustrations cached from [poe2db.tw](https://poe2db.tw) are used under **CC BY-NC-SA 3.0**.
- Official item and currency artwork is (c) **Grinding Gear Games** (`web.poecdn.com`).
- Live economy data is powered by [poe.ninja](https://poe.ninja).
- ExileVault II is an independent community tool and is not affiliated with Grinding Gear Games.
