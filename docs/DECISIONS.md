# Architectural & Design Decision Log

| Date | Decision | Rationale |
| --- | --- | --- |
| 2026-12-27 | **5 Factions & 5 Basic Lands:** Verdant (*Forest*), Frost (*Lands of Ice*), Shadow (*Shadow Lands*), Ember (*Sand Dunes*), Dawn (*Green Plains*). | Clear color identity and unlimited free Basic Lands so every player can always build legal mana bases. |
| 2026-12-27 | ***Dark Night* stays a Shadow Spell.** | Preserves its iconic Shadow Spell role rather than diluting it into a Basic Land. |
| 2026-12-27 | **14-card boosters earned every 30 min of active play** + 2-pack Renowned+ & 19-pack Crown pity timers + <3 owned preference. | Generous, offline-first progression with zero microtransactions and anti-idle fairness. |
| 2026-12-27 | **10-year per-set supply economy (1,000 cards) with power-scaled caps** (`ownership_cap = mint_cap + 20`). | Keeps rare cards genuinely scarce across a 10-year lifespan (~1 hr/day) while allowing local trading. |
| 2026-12-27 | **Added 40 Faerie + 40 Crystal cards** (`Store N`, max 3 Crystal / 4 with *Prismatic Hourglass*, `Amplified:` Spells). | Deepens Verdant/Frost/multi-faction synergy and brings the base set to an exact 1,000 cards. |
| 2026-12-27 | **MTG Arena-inspired play feel & UX** (auto-tap preview + undo, highlights, smart auto-pass + Full Control, bulk combat, `GameEvent` stream). | Fast, snappy mobile and desktop play without sacrificing stack-level control. |
| 2026-12-27 | **Unified Touch + Xbox/Android Gamepad (XInput) + Mouse & Keyboard** with generic glyphs and live hot-plugging. | Full feature parity across Android phones, tablets, Android TV, and Windows PCs. |
| 2026-12-27 | **Clean Git hygiene & WebP-only Git LFS:** No build outputs or secrets; commit only final approved art once as `.webp` via LFS. | Keeps repository fast, auditable, and easy to roll back. |
| 2026-12-27 | **Flagged card name *Black Magician*** (Verdant/Shadow review). | Noted for Tim's final naming review before public release. |
| 2026-12-28 | **Randomized fresh-install starter decks** (40 cards, 1–2 factions, 17 basics, ≥15 Soldiers, ≥2 removal/interaction, no Crown, `[24.0, 36.0]` power band, minted from device supply). | Gives every new install a unique, immediately playable, fair deck without bypassing supply caps. |
| 2026-12-28 | **Public Repository & MIT License (`Copyright (c) 2026 Melodium House`).** | Repo made public at Tim's request under the MIT License (requiring copyright/attribution retention in copies). |
| 2026-12-28 | **Publisher & Credits Screen ("By Melodium House" / `MelodiumHouse.com`).** | Melodium House listed in README, Cargo metadata, app metadata, and an in-game Credits screen driven by `data/credits.json` with open-source attributions. |
| 2026-12-28 | **`v0.4.0` Data-Driven Balance Pass (56 cards tuned, 4 of Tim's cards numbers-only).** | Fair 600-match Hard MCTS constructed benchmark brought all 5 factions into 48.3%–53.8% (5.5% spread) and tightened randomized starter decks to `[28.5, 33.5]` while preserving exact 10-year supply (10.01 yrs) and mana curve. |
| 2026-12-28 | **Strict Same-Version LAN Multiplayer Handshake.** | Both LAN peers must match on `game_semver`, `protocol_version`, `card_data_sha256`, and `rules_engine_hash` before deck commit or trading; incompatible peers stay visible in discovery greyed out with their version label. |
