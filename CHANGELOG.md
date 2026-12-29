# Changelog

All notable changes to this project are documented here. This project adheres to [Semantic Versioning](https://semver.org/).

## [0.3.0] - 2026-12-28
### Added
- **MTG Arena-inspired engine UX API (`fcg-core/src/ux.rs`):** Auto-tap mana solver preview + `Action::UndoManaTap`, highlight queries (`playable_hand_indices`, `valid_targets_for_hand_card`, `legal_attackers`, `legal_blockers_for_attacker`), smart auto-pass with `PhaseStops` + `full_control`, bulk `Action::AttackWithAll` / `Action::NoBlocks`, `TurnTimerConfig`/`TurnTimerState` rope hook, and structured `GameEvent` animation stream.
- **Determinized MCTS AI (`fcg-ai`):** Information Set MCTS (`mcts.rs`), rich board/hand/Crystal/lethal evaluator (`eval.rs`), Easy/Normal/Hard difficulties, 6-chapter campaign opponent deck-builder (`campaign_decks.rs`), and CLI benchmarks (`mcts-bench`, `balance`, `starter-balance`). Hard MCTS achieves **85.0% win rate** (17–3) vs. Easy Heuristic in mirror matches.
- **Randomized Fresh-Install Starter Decks (`fcg-progression/src/starter.rs`):** Per-install seeded 40-card 1–2 faction starter deck generator (17 matching basics, ≥15 Soldiers, ≥2 removal/interaction, no Crown, `[24.0, 36.0]` power band, minted from device supply) verified across **10,000** generated decks.
- **Windows & Android Client Layer (`fcg-client`):** Unified Touch + Xbox/Android/Windows XInput Gamepad + Mouse & Keyboard `InputRouter` with generic glyphs, hot-plugging, and remapping; 4 responsive layout profiles (`PortraitPhone`, `LandscapePhone`, `AndroidTv` with 5% safe-area, `DesktopWindow`); and `#[cfg]`-gated `platform.rs`.
- **CI & Contributor Documentation:** `.github/workflows/release.yml`, `scripts/ci-check.sh`, `CONTRIBUTING.md`, and full `docs/` suite (`ONBOARDING`, `DESIGN`, `RULES`, `ARCHITECTURE`, `ART_STYLE`, `CONTROLS`, `PARITY`, `DECISIONS`, `ROADMAP`, `GLOSSARY`).

## [0.2.0] - 2026-12-28
### Added
- **Progression & 10-Year Economy (`fcg-progression`):** 14-card 30-min boosters, 2-pack Renowned+ & 19-pack Crown pity timers, <3 owned preference, empty-tier rollover, full-set exhaustion rewards, monotonic anti-idle `ActivePlayTimer`, 5-chapter campaign + XP/levels 1–30+, and verified 10-year supply simulation (10.01 years at 1 hr/day).
- **Atomic Trading & LAN P2P (`fcg-net`):** 2PC `TradeSession` + SHA-256 hash-chained `TradeLedger`, LAN `DiscoveryBeacon`, 6-digit pairing, hidden-info-safe `PlayerView`, and deterministic Windows/Android cross-play parity test.

## [0.1.0] - 2026-12-28
### Added
- **Core Rules Engine (`fcg-core`):** Authoritative turn/stack/two-step combat engine, all 12 keywords, Crystal (`Store N`, `Amplified:`) & Faerie mechanics, and 100%-coverage `rules_parser` compiling all 1,000 cards with zero ignored text.
- **Developer CLI (`fcg-cli`):** Initial seeded duel runner.
