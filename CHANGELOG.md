# Changelog

All notable changes to this project are documented here. This project adheres to [Semantic Versioning](https://semver.org/).

## [0.8.3] - 2026-12-31

- Replaced the default synthesized effects with 48 original sounds, including separate attacks and casts for each faction, card handling, boosters and match results.
- Timed swings and impacts to combat animations. Blocking plays a shield clash, and a hit that also changes life plays once. Reduced motion gives immediate audio feedback.
- Gave attacks and rewards priority over repeated clicks and automatic passes. Mute stops sounds already playing.
- Included the sound files in the optional Windows source archive. Update both devices to 0.8.3 for LAN play.

## [0.8.2] - 2026-12-31

- Added a matching card emblem to Windows shortcuts, the game window, taskbar, setup wizard, Android launcher and Android TV. Android supports round, adaptive and themed icons.
- Added a Windows setup wizard with in-place upgrades, offline repair, feature changes, uninstall and separate desktop and Start menu options.
- Added a second installation with its own profile, shortcuts, maintenance tools and Windows registration. Removing either copy keeps both sets of saves.
- Setup can install a ZIP of the matching source code. Extract it outside the game folder before editing.
- Added a direct setup EXE alongside the setup ZIP and Android APK. Windows release checks exercise installation, source contents, repair and independent removal.
- Update both devices to 0.8.2 for LAN play.

## [0.8.1] - 2026-12-30

- Fixed a stall on the rival's turn when Pass was the only legal move during combat. Auto-pass starts on. Turn it off to step through every response.
- AI opponents use available basic lands, deploy a useful first soldier and account for combat damage when deciding whether to attack. Rejected AI actions now have a legal fallback.
- Fixed automatic payment that could spend life unnecessarily, miss valid color combinations or tap the same land twice for a single ability.
- Added opening-turn checks to the Windows release tests. Update both devices to 0.8.1 for LAN play.

## [0.8.0 builds 4–5] - 2026-12-30

- Added a gamepad dashboard, animated focus, contextual prompts, direct zone navigation, smooth scrolling and saved controller settings. Android now handles native joystick axes, triggers and controller connection changes.
- Added a duel menu that pauses solo play and asks for confirmation before leaving or conceding. LAN matches stay live.
- Redesigned deck creation with a faction and card mix preview, automatic backups, ownership-aware swaps, a searchable card grid, and on-screen text entry for controllers and touch.

## [0.8.0] - 2026-12-29

- Moved Pass to the centre of a fixed mobile command bar, increased touch target sizes and respected Android navigation insets. Android Back closes overlays or focuses Menu in a duel. Pass now opens the required discard choices.
- Added individual attacker reveals, source highlights, life impacts and a combat recap in Moves and results. Guests receive only public combat hit details.
- Fixed a rendering freeze when cards or menu buttons scrolled fully off screen, including after rotating the phone.
- Fixed repeated free equipment moves by the AI, blocked LAN joins, and freezes or overflows from damaged quest and booster counters.

- Added a responsive animated tabletop, hand gestures, combat and damage effects, pack reveals, animated results and a saved reduced-motion option. Added Android TV native button support and a card inspector for the collection.

- Completed the 1,000-face card pack and filled the 58 missing descriptions and illustration briefs. Added the composer, launcher artwork, pack installer and checksums.
- Fixed combat response windows, multi-target spells, damage assignment and event logging. Changed 0666, 0682, 0795 and 0819 to Replies.
- Added offline daily quests, a weekly track, saved deck copies, editable names, ownership checks, card locks, collection filters and auto-fill.
- Applied campaign opponent lists and actual XP, card and booster rewards. Protected unreadable saves, fixed Android storage and kept tests out of live profiles.
- Updated LAN protocol to 3. Both players must update. Added explicit duel acceptance, guest results, trade recovery and stale move checks.

## [0.7.1] - 2026-12-28
### Fixed
- **LAN guest targeting:** The host now sends the guest's engine-legal actions; the guest picker shows only legal targets, and stale choices are rejected.
- **Duplicate permanents:** Each battlefield tile, including tokens, is bound to its exact PermanentId. All permanents are rendered instead of only the first eight per side.
- **Controller and keyboard parity:** A shared focus ring reaches every control on every screen, including the main-menu How to Play button, audio settings, campaign battles, collection, boosters, LAN lobby and trading. Xbox A activates the focused control, and focus is trapped within open overlays.
- **LAN guest actions:** Guests can activate permanent abilities and attack with all eligible soldiers.

### Added
- Card inspection with Y or I, inspection of opened booster cards, keyboard and controller scrolling, and paged trading for the entire collection.
- **All Legal Moves:** A picker for discards, individual attacks, blocks, and other engine-legal moves.

## [0.7.0] - 2026-12-28
### Added
- **Target-picker overlay:** Playing a targeted spell, Soldier/Relic with an enters-play target, or activating an ability on a battlefield permanent opens a picker listing only engine-legal targets/modes (legal_actions). Works with touch, mouse, and D-pad/arrows + A/Enter; B/Esc cancels. Board permanents that are valid targets are outlined in red.
- **On-screen numpad for LAN IP entry:** 4x4 numpad (digits, dot, delete, clear, connect) on the LAN lobby for phones and Android TV, navigable by touch, mouse, and controller/D-pad.
- **Card-travel splines & particle bursts:** Quadratic Bezier travel animations for attacks, spells, summons, and draws, plus deterministic particle bursts for attacks, spells, summons, and destruction, layered over the board.
- **Tutorial / hint overlay:** 9-step "How to Play" shown on first launch (remembered in the profile) and reopenable from the main menu; each step has a simple line and an optional deeper rule.
- **Arena-style board polish:** Hover/zoom card preview with art, rules, and supply cap; Auto-Pass toggle that passes only when passing is the only legal action (never skips combat/discard decisions); clear phase indicator strip showing the current phase, whose turn it is, priority, and stack size.

## [0.6.0] - 2026-12-28
### Added
- **LAN Multiplayer Lobby & Live Transport (`fcg-net::transport`, `fcg-client::lan_session`):** Real same-network UDP broadcast discovery (`41900`) + non-blocking TCP P2P host/guest sessions (`41901`) on Android and Windows, with strict `VersionIdentity` handshake. Incompatible peers remain visible in the lobby greyed out with their version label and exact mismatch reason.
- **LAN Head-to-Head Matches & Atomic Trading UI:** Host-authoritative head-to-head LAN matches via `PlayerView` state sync, plus interactive two-phase atomic LAN trading (offer -> lock -> confirm -> atomic commit) enforcing card ownership, rejecting duplicate serials, appending to the hash-chained `TradeLedger`, and strictly preserving per-device supply/mint caps.
- **Campaign Mode, XP & Levels:** Playable 6-chapter campaign (`Prologue` + 5 faction chapters) with chapter unlocks, XP & level progression, boss bonus boosters, and persistent local `PlayerProfile`.
- **Collection, Deck Builder & Per-Card Supply Caps:** Filterable 1,000-card collection and 40-card deck builder enforcing ownership and max-4-copy rules, with every card displaying its live per-device supply cap (`Supply: remaining/cap` or `Unlimited ∞`).
- **First-Install Starter Deck & 30-Minute Booster Packs:** Fresh installs automatically generate a randomized, legal, balanced 40-card starter deck; 30 minutes of active play awards a 14-card booster pack openable in the Booster Opening screen.
- **Bundled Card Art & Reusable Packaging Script (`scripts/package_release.sh`):** Converts finished card faces to crisp `375x525` WebP into a cache outside Git and bundles them directly into release APK and Windows zip archives (zero art binaries in Git), seamlessly falling back to faction placeholders for cards not yet drawn.

## [0.5.0] - 2026-12-28
### Added
- **Bevy 0.15 + `gilrs` Graphical Client (`fcg-client --features gui --bin fantasy-card-game`):** Playable singleplayer matches vs. Easy/Normal/Hard AI across Portrait Phone, Landscape Phone, Android TV (5% overscan safe area), and Desktop layouts; unified Touch, Mouse/Keyboard, Xbox/Android Gamepad (`gilrs`), and TV Remote controls; runtime card art loader from local `assets/cards/` (excluded from Git) with faction-colored placeholders; and headless `--smoke-test` mode.
- **100%-Coverage Move Animations & Procedural SFX (`anim.rs`, `audio.rs`, `data/sfx.json`):** Expanded `GameEvent` to cover every gameplay and progression event; mapped every variant to both a visual animation and an sfxr-style procedurally synthesized sound (distinct per-faction cast & attack flavors, zero audio binaries in Git), enforced by an automated coverage unit test; added Master/SFX/Music volume sliders and Mute toggle.
- **Victory / Defeat / Draw Screen & Pure `MatchStats` (`fcg-core/src/stats.rs`, `screens.rs`):** Celebratory finale & fanfare SFX with full engine-log statistics (duration, turns, damage dealt/taken, per-turn life graph, cards played by type, soldiers lost/destroyed, spells cast, Crystal stored/spent, largest hit, MVP card, XP + level-up bar, booster-timer progress) and Rematch / Continue Campaign / Back to Menu navigation.
- **Credits Screen (`credits.rs`, `data/credits.json`):** Displays *"By Melodium House"*, *"MelodiumHouse.com"* (opens browser on Windows/Android, text-only on Android TV), *"MIT License — © 2026 Melodium House"*, and open-source attributions (Bevy, gilrs, serde, rand, sha2, thiserror, Cinzel/Alegreya OFL fonts).
- **Windows x64 Portable Build & Android TV Leanback Manifest:** Cross-compiled `fantasy-card-game.exe` (`x86_64-pc-windows-gnu`) packaged as a portable `.zip` with `README.txt`, `LICENSE`, and `SHA256SUMS.txt`, plus `android/AndroidManifest.xml` with `LEANBACK_LAUNCHER` and Melodium House metadata.

## [0.4.0] - 2026-12-28
### Added
- **Fair Hard MCTS Balance Benchmark (`fcg-ai`):** Added AI-constructed mono & dual-faction deckbuilder (`deckbuilder.rs`), parallel 8-core round-robin runner (`sim.rs`), and CLI subcommands (`balance`, `pair-balance`, `starter-balance`).
- **Strict LAN Same-Version Handshake (`fcg-net`):** Added `VersionIdentity` (`game_semver`, `protocol_version`, `card_data_sha256`, `rules_engine_hash`), `verify_peer_version`, `validate_pairing_hello`, `NetMessage::VersionMismatchRejected`, and `evaluate_discovered_peer` (greyed-out version labels in discovery) with unit tests covering match and every mismatch field.
- **MIT License & Publisher Metadata:** Added root `LICENSE` (`Copyright (c) 2026 Melodium House`), updated workspace `Cargo.toml` (`license = "MIT"`, `authors = ["Melodium House"]`), updated `README.md` for the public repository with Download/Releases and License sections.
- **Balance Report:** Added `docs/BALANCE.md` with full before/after tables, root causes, and all 56 tuned cards.

### Changed
- **Data-Driven Card Balance Pass (`data/cards.json`):** Tuned 56 cards (including 4 of Tim's cards `#0019`, `#0028`, `#0042`, `#0044` with numbers-only edits; names, concepts, mana curve, and 10.01-year supply economy preserved). 5-faction Hard MCTS constructed win rates converged from **25.0%–72.5%** to **48.3%–53.8%** (600 matches); 10 dual-faction pairs converged from **18.5%–83.3%** to **38.9%–63.0%**.
- **Randomized Starter Deck Fairness (`fcg-progression/src/starter.rs`):** Tightened power band from `[24.0, 36.0]` to `[28.5, 33.5]`, added Attack-weighted combat power scoring, double-pip color-screw filtering for 2-faction starters, and bidirectional power nudging. Starter win-rate spread narrowed from **7.4%–90.7%** to **37.5%–62.5%** (median 50.0%, 10,000/10,000 structural tests passing).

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
