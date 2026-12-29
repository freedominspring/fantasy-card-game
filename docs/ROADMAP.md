# Project Roadmap

## Completed Milestones

### `v0.1.0` — Core Rules Engine & 1,000-Card Compiler (`feat/core-engine`)
- Authoritative `fcg-core` rules engine with strict LIFO stack, two-step combat, all 12 keywords, Legend/Gear/evasion rules.
- 100%-coverage `rules_parser` compiling all 1,000 cards (including 40 Faerie + 40 Crystal cards) with zero ignored text.
- Initial developer CLI (`fcg-cli`).

### `v0.2.0` — Progression, 10-Year Economy, Trading & LAN P2P (`feat/progression-and-net`)
- 14-card 30-min boosters, pity timers, <3 owned preference, empty-tier rollover, full-set exhaustion rewards.
- Verified 10-year supply simulation (102,944 non-basic supply → 7,345 packs → **10.01 years** at 1 hr/day).
- 5-chapter campaign + XP/levels 1–30+, monotonic anti-idle `ActivePlayTimer`.
- Atomic 2PC `TradeSession` + SHA-256 hash-chained `TradeLedger`.
- Offline LAN P2P cross-play protocol (`fcg-net`) with deterministic Windows/Android match-log hash parity.

### `v0.3.0` — Determinized MCTS AI, Arena UX, Randomized Starter Decks & Windows/Android Client Layer (`feat/mcts-ai-and-arena-ux`)
- MTG Arena-inspired UX API (`ux.rs`): auto-tap preview + undo, highlights, smart auto-pass + Full Control, bulk combat, rope timer, `GameEvent` stream.
- Information Set / Determinized MCTS AI (`fcg-ai`): Hard MCTS beats Easy Heuristic **85.0%** (17–3 in mirror matches), plus 6-chapter campaign opponent decks and 5-faction balance report.
- Randomized fresh-install starter deck generator (`starter.rs`) verified across **10,000** generated decks (100% legal, castable, in power band, within supply) + AI self-play spread report.
- Unified Touch + Xbox/Android Gamepad + Mouse & Keyboard input router (`fcg-client`), 4 responsive layout profiles (Portrait, Landscape, Android TV, Desktop), `cfg`-gated `platform.rs`, GitHub Actions CI/release workflow, and full contributor documentation (`docs/`, `CONTRIBUTING.md`).

---

### `v0.4.0` — Data-Driven Balance Pass, MIT License & Strict LAN Version Handshake (`feat/balance-pass`)
- Built fair AI-constructed deckbuilder (`fcg-ai/src/deckbuilder.rs`) and parallel 8-core round-robin runner (`sim.rs`).
- Tuned 56 cards (including 4 of Tim's cards, numbers-only) so all 5 factions land at **48.3%–53.8%** across 600 Hard MCTS vs. Hard MCTS matches, while keeping `validate.py` (0 errors), exact mana curve, and 10.01-year supply economy intact. See `docs/BALANCE.md`.
- Tightened randomized starter-deck power band to `[28.5, 33.5]` with combat-weighted scoring and double-pip color-screw protection, collapsing starter spread from 7.4%–90.7% to 37.5%–62.5% (median 50.0%, 10,000/10,000 passing).
- Added strict same-version LAN multiplayer handshake (`VersionIdentity`: `game_semver`, `protocol_version`, `card_data_sha256`, `rules_engine_hash`) and greyed-out discovery status for incompatible peers.
- Made repository public under the **MIT License** (`Copyright (c) 2026 Melodium House`).

---

### `v0.5.0` — Graphical Bevy Client, Procedural SFX/Animations, Victory/Stats, Credits & Windows Build (`feat/bevy-client-and-builds`)
- Wired `fcg-client` to **Bevy 0.15 + `gilrs`** (`--features gui --bin fantasy-card-game`) with Main Menu, Singleplayer Match vs. Easy/Normal/Hard AI, Portrait/Landscape/Android TV/Desktop layouts, runtime card art loading from local `assets/cards/` (with placeholders), and Touch + Mouse/KB + Xbox/Android Gamepad + TV Remote support.
- Added **100%-coverage `GameEvent` -> Animation (`anim.rs`) + Procedural SFX (`audio.rs`, `data/sfx.json`)** with per-faction cast/attack flavors, Master/SFX/Music sliders + Mute, and an automated coverage test.
- Added pure, testable **`MatchStats`** (`fcg-core/src/stats.rs`) and **Victory / Defeat / Draw screen** with fanfare SFX, life graph, MVP card, XP/level-up bar, booster timer progress, and Rematch / Continue Campaign / Back to Menu navigation.
- Added data-driven **Credits screen** (`data/credits.json`: *"By Melodium House"*, *MelodiumHouse.com*, MIT attribution, open-source crate & font licenses; browser open on Windows/Android, text-only on Android TV).
- Added Android Leanback TV manifest (`android/AndroidManifest.xml`), cross-compiled portable **Windows x64 `.zip`** (`x86_64-pc-windows-gnu`), and published pre-release with `SHA256SUMS.txt` on GitHub Releases.

---

## Next Milestone

### `v0.6.0` — Android `.apk` Packaging (NDK/SDK CI), Deck Builder, Booster Opener & LAN Lobby UI
- Wire `fcg-client` to **Bevy** + `gilrs` rendering the `GameEvent` animation stream, 750×1050 framed WebP card art, hover/long-press card inspector, and animated stack/combat lanes.
- Build Deck Builder, Booster Pack Opener, Campaign Map, and LAN Duel/Trade Lobby screens with full Touch, Gamepad, and Mouse & Keyboard support.
- Package signed **Windows x86_64 `.exe`** and **Android `.apk`** (with Leanback Android TV manifest & banner) via GitHub Actions.
- Balance pass on outlier cards flagged by the 5-faction round-robin and randomized starter-deck self-play reports.

### v0.7.1 (Completed — 2026-12-28)
- [x] Host-provided legal targets for the LAN guest target picker
- [x] Exact PermanentId selection for duplicate battlefield cards
- [x] Controller and keyboard access to How to Play and every other UI control

### v0.7.0 (Completed — 2026-12-28)
- [x] Target-picker overlay (touch / gamepad / mouse)
- [x] On-screen numpad for LAN IP entry (phone & TV)
- [x] Card-travel splines and particle effects
- [x] Tutorial / hint overlay for new players
- [x] Hover/zoom preview, Auto-Pass toggle, phase indicator
