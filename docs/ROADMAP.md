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

## Next Milestone

### `v0.4.0` — Graphical Bevy Client, Windows `.exe` & Android `.apk`
- Wire `fcg-client` to **Bevy** + `gilrs` rendering the `GameEvent` animation stream, 750×1050 framed WebP card art, hover/long-press card inspector, and animated stack/combat lanes.
- Build Deck Builder, Booster Pack Opener, Campaign Map, and LAN Duel/Trade Lobby screens with full Touch, Gamepad, and Mouse & Keyboard support.
- Package signed **Windows x86_64 `.exe`** and **Android `.apk`** (with Leanback Android TV manifest & banner) via GitHub Actions.
- Balance pass on outlier cards flagged by the 5-faction round-robin and randomized starter-deck self-play reports.
