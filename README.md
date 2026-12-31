# Fantasy Card Game

**By [Melodium House](https://MelodiumHouse.com)**

An **offline-first, cross-platform (Windows & Android / Android TV) fantasy trading card game** written in Rust — 1,000 data-driven cards, zero microtransactions, a 10-year per-set progression economy, smart Determinized MCTS AI, and local LAN P2P duels & atomic card trading.

## Animated table

Version 0.8.3 uses Bevy to animate the hand, battlefield, spells, combat, pack reveals and match results. Rotate a phone during a match or resize the desktop window. Portrait and landscape use separate table paintings and the same live match.

- Tap or click a hand card to play it. You can also drag it upward to play. Pull it sideways or downward to cancel.
- Hold a hand card still for about half a second and release to inspect it. Keyboard and gamepad users can press I or Y on a focused card.
- Use **Moves** for the complete set of legal actions. The active player, priority and battle phase appear on the center strip.
- **Auto on** skips a response when Pass is the only legal move. If the rival's turn pauses, check the centre strip for a block or reply. See [controls](docs/CONTROLS.md).
- In **Settings**, choose **Motion · Reduced** to skip dramatic effects and show rewards immediately. Your profile remembers this setting.

## Battle sounds

Listen for cracking ice when Frost attacks, rushing flames from Ember and a metal clash when a defender blocks. Each faction has separate casting and attack effects. Strikes land in time with the animation. Reduced motion plays the sounds immediately.

Use **Settings** to adjust **Master** and **Effects** volume or mute all effects. The client automatically lowers quieter details like card movement and passing priority during battle.

The menu, board, typefaces and 48 sound effects are embedded in the client. The [card pack](art/README.md) provides all 1,000 faces separately for local builds. The Windows and Android release packages include the pack.

## Download
Open [GitHub Releases](https://github.com/freedominspring/fantasy-card-game/releases) and choose the newest test build. Back up existing saves before updating.

- **Android ARM64** — install the file ending in `-android.apk`.
- **Windows x64 installer** — download `FantasyCardGame-Setup.exe` directly or extract it from `-windows-setup.zip`. Close the game, run Setup under your usual Windows account and choose **Main copy → Upgrade** to keep your current installation. For repair, optional source code, a second copy with its own saves, or removal, see the [Windows setup guide](docs/WINDOWS_SETUP.md).
- **Windows x64 portable** — extract the entire `-windows-x64.zip` and run `fantasy-card-game.exe`.

Each includes all 1,000 cards. The separate `-cards.zip` is for source builds. Verify downloads against `SHA256SUMS.txt`. Use matching builds for LAN play. These pre-releases use an Android test key and an unsigned Windows installer. Android can reject an update from an older signing key. Uninstalling may erase progress.

## Quick Start

```bash
git clone https://github.com/freedominspring/fantasy-card-game.git
cd fantasy-card-game
git lfs install --local

# Optional matching card pack (requires gh and Python 3)
./scripts/install_card_art.sh

# Format check, strict Clippy, and full workspace test suite
./scripts/ci-check.sh

# Run a seeded AI vs. AI duel
cargo run --release -p fcg-cli -- duel 2026

# Run the 10-year supply economy simulation
cargo run --release -p fcg-cli -- supply-sim

# Run the 5-faction AI-constructed Hard MCTS balance report (600 matches)
cargo run --release -p fcg-cli -- balance 60 30

# Run the 10 dual-faction pair balance report
cargo run --release -p fcg-cli -- pair-balance 6 20

# Benchmark Hard Determinized MCTS vs. Easy Heuristic AI
cargo run --release -p fcg-cli -- mcts-bench 20 80

# Test randomized fresh-install starter deck spread
cargo run --release -p fcg-cli -- starter-balance 10 8 20
```

## Playing the desktop client

Run `cargo run -p fcg-client --features gui --bin fantasy-card-game` from the repository root. Linux builds need the ALSA and udev development packages. Add `-- --smoke-test` to check game systems without opening a window. For all controller and UI tests run `cargo test -p fcg-client --features gui --lib`.

In **Collection & Deck**, select a card and choose **Inspect** to enlarge its face. Save a copy before changing your deck. Lock cards you want to keep during auto-fill. **Quests** tracks local match objectives and holds rewards until you claim them. For a LAN game, both devices need matching versions. Connect on a trusted local network, then have the host invite a duel or open a trade.

See [card installation and packaging](art/README.md) for the 1,000-face pack, asset verification, and test APK signing notes.

## Workspace Crates
- **`fcg-core`** — Authoritative rules engine, 1,000-card 100%-coverage ability compiler, and MTG Arena-inspired UX API (`ux.rs`).
- **`fcg-progression`** — 14-card 30-min boosters, 10-year supply caps, randomized fresh-install starter decks, campaign/XP, and atomic 2PC `TradeSession` + SHA-256 `TradeLedger`.
- **`fcg-ai`** — Information Set / Determinized MCTS AI (Easy/Normal/Hard), AI constructed & 6-chapter campaign deck-builders, and parallel self-play balance harness.
- **`fcg-net`** — Offline LAN P2P cross-play protocol (Windows ↔ Android) with strict same-version handshake (`VersionIdentity`) and deterministic match-log verification.
- **`fcg-client`** — Unified Touch + Xbox/Android Gamepad + Mouse & Keyboard input router, responsive Portrait/Landscape/Android TV/Desktop layouts, and `cfg`-gated platform layer.
- **`fcg-cli`** — Developer simulation & benchmarking CLI.

## Documentation
Start at **[docs/README.md](docs/README.md)** (and **[docs/ONBOARDING.md](docs/ONBOARDING.md)** for full setup & contributor instructions). See **[docs/BALANCE.md](docs/BALANCE.md)** for the `v0.4.0` Hard MCTS balance report, **[CONTRIBUTING.md](CONTRIBUTING.md)** for Git & LFS rules, and **[CHANGELOG.md](CHANGELOG.md)** for release history.

## License
Licensed under the **[MIT License](LICENSE)** — Copyright (c) 2026 **Melodium House** ([MelodiumHouse.com](https://MelodiumHouse.com)). Under the MIT License, you may use, copy, modify, and distribute this software freely provided that you keep the copyright notice and license permission notice (attribution) in all copies or substantial portions of the software.
