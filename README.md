# Fantasy Card Game

An **offline-first, cross-platform (Windows & Android) fantasy trading card game** written in Rust — 1,000 data-driven cards, zero microtransactions, a 10-year per-set progression economy, smart Determinized MCTS AI, and local LAN P2P duels & atomic card trading.

## Quick Start

```bash
git clone https://github.com/freedominspring/fantasy-card-game.git
cd fantasy-card-game
git lfs install --local

# Format check, strict Clippy, and full workspace test suite
./scripts/ci-check.sh

# Run a seeded AI vs. AI duel
cargo run --release -p fcg-cli -- duel 2026

# Run the 10-year supply economy simulation
cargo run --release -p fcg-cli -- supply-sim

# Run the 5-faction balance report (200 matches)
cargo run --release -p fcg-cli -- balance 20

# Benchmark Hard Determinized MCTS vs. Easy Heuristic AI
cargo run --release -p fcg-cli -- mcts-bench 20 80

# Test randomized fresh-install starter deck spread
cargo run --release -p fcg-cli -- starter-balance 10
```

## Workspace Crates
- **`fcg-core`** — Authoritative rules engine, 1,000-card 100%-coverage ability compiler, and MTG Arena-inspired UX API (`ux.rs`).
- **`fcg-progression`** — 14-card 30-min boosters, 10-year supply caps, randomized fresh-install starter decks, campaign/XP, and atomic 2PC `TradeSession` + SHA-256 `TradeLedger`.
- **`fcg-ai`** — Information Set / Determinized MCTS AI (Easy/Normal/Hard), 6-chapter campaign bots, and self-play balance harness.
- **`fcg-net`** — Offline LAN P2P cross-play protocol (Windows ↔ Android) with deterministic match-log verification.
- **`fcg-client`** — Unified Touch + Xbox/Android Gamepad + Mouse & Keyboard input router, responsive Portrait/Landscape/Android TV/Desktop layouts, and `cfg`-gated platform layer.
- **`fcg-cli`** — Developer simulation & benchmarking CLI.

## Documentation
Start at **[docs/README.md](docs/README.md)** (and **[docs/ONBOARDING.md](docs/ONBOARDING.md)** for full setup & contributor instructions). See **[CONTRIBUTING.md](CONTRIBUTING.md)** for Git & LFS rules and **[CHANGELOG.md](CHANGELOG.md)** for release history.
