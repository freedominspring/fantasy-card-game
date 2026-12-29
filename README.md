# Fantasy Card Game (Rust Engine & Workspace)

Private repository for Tim's offline-first fantasy trading card game: a pure, authoritative Rust rules engine for all 1,000 cards, 10-year per-set supply economy & progression, Determinized MCTS AI, LAN peer-to-peer multiplayer/trading protocol, and an Android-ready client architecture.

## Workspace Architecture

| Crate | Purpose |
| --- | --- |
| `crates/core` (`fcg-core`) | Pure, zero-I/O authoritative rules engine: 1,000-card JSON loader, data-driven `CardAbilities` compiler (100% text coverage), Essence & tapping, combat with all 12 keywords, LIFO stack/response windows, Day/Night, Round 15+ fatigue, deterministic RNG, and serializable action logs. |
| `crates/progression` (`fcg-progression`) | 14-card 30-minute booster packs with pity timers & tier rollover, per-device 10-year mint/ownership supply caps, 5-chapter campaign & XP/levels 1–30+, and an atomic hash-chained trade ledger with serial-number duplicate protection. |
| `crates/ai` (`fcg-ai`) | Determinized MCTS (Information Set MCTS) & heuristic AI opponents with Easy / Normal / Hard difficulties, phone-friendly move time budgets, campaign opponent deck-building, and a headless faction balance simulator. |
| `crates/net` (`fcg-net`) | Offline LAN peer-to-peer protocol (mDNS / UDP broadcast discovery, 6-digit pairing, SHA-256 deck commitment, host-authoritative match sync, and two-phase atomic trading). |
| `crates/client` (`fcg-client`) | Android-capable graphical client stub (recommended: **macroquad** for fastest lightweight Android APKs or **Bevy** for rich ECS/UI animations). |
| `crates/cli` (`fcg-cli`) | Command-line runner for seeded AI vs. AI matches, 10-year supply simulations, and AI balance reports. |

## Building & Testing

```bash
# Format check
cargo fmt --all -- --check

# Lint (warnings denied)
cargo clippy --workspace --all-targets -- -D warnings

# Run all unit, coverage, and rules-enforcement tests
cargo test --workspace

# Run a seeded AI vs. AI duel in the terminal
cargo run -p fcg-cli -- 2026
```

## Building an Android APK (Next Milestone: `crates/client`)

`fcg-core`, `fcg-progression`, `fcg-ai`, and `fcg-net` are pure Rust with zero desktop-only dependencies, so they compile directly to `aarch64-linux-android`.

- **Recommended lightweight path (macroquad + `cargo-apk`):**
  1. `rustup target add aarch64-linux-android`
  2. `cargo install cargo-apk`
  3. Install Android SDK & NDK and set `ANDROID_HOME` / `ANDROID_NDK_ROOT`.
  4. `cargo apk build -p fcg-client --release`
- **Alternative rich-UI path (Bevy + `xbuild` or `cargo-mobile2`):**
  - Supports full ECS animation timelines (0.15s tap rotation, Day/Night lighting shifts, wax-seal pack opening) while calling the exact same `fcg-core` engine.

## Git & Asset Etiquette

- **Art & audio via Git LFS:** Only commit **final, approved** card art once, as compressed `.webp` files tracked by Git LFS (`.gitattributes`). Never commit intermediate drafts, regenerated retries, or duplicate PNG/JPG/WebP copies of the same asset.
- **No derived/generated build artifacts in Git:** `target/`, `*.apk`, `*.keystore`, and local SQLite databases are gitignored and rebuilt from source.
- **Clean branch history:** Develop on short-lived feature branches, squash fixups before merging, merge to `main` with `--no-ff`, and tag each milestone with annotated SemVer tags (`v0.1.0`, `v0.2.0`, `v0.3.0`).

## How to Roll Back to Any Version

Every milestone is marked with an annotated Git tag so you can inspect or restore any past version safely:

```bash
# 1. List all release tags
git tag -l -n1

# 2. Temporarily inspect an older version (detached HEAD)
git checkout v0.1.0

# 3. Create a new branch starting from an older tag (recommended for restoring)
git switch -c restore/v0.1.0 v0.1.0

# 4. Safely undo a specific commit on main without rewriting shared history
git revert <commit-hash>

# 5. Restore a single file (such as data/cards.json) from a previous tag
git restore --source=v0.1.0 -- data/cards.json
```
