# Developer Onboarding Guide

This guide takes a new contributor from a fresh machine to building, testing, adding cards, and cutting tagged releases.

## 1. Prerequisites & Setup From Zero

### Install Rust & Git LFS
```bash
# Install rustup (Linux / macOS)
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
rustup component add rustfmt clippy

# Install Git LFS (Debian/Ubuntu)
sudo apt-get update && sudo apt-get install -y git-lfs

# Clone the repository and enable LFS hooks
git clone https://github.com/freedominspring/fantasy-card-game.git
cd fantasy-card-game
git lfs install --local
```

On **Windows (PowerShell)**:
```powershell
winget install Rustlang.Rustup Git.Git GitHub.GitLFS
rustup target add x86_64-pc-windows-msvc
git lfs install
```

### Build, Lint, and Run All Tests
```bash
# Run the full CI verification script locally
./scripts/ci-check.sh

# Or step by step:
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

### Useful CLI Commands
```bash
# Play a seeded AI vs. AI duel (Normal MCTS vs. Normal MCTS)
cargo run --release -p fcg-cli -- duel 2026

# Run the 10-year per-set supply economy simulation (1 hr/day)
cargo run --release -p fcg-cli -- supply-sim

# Run the 5-faction round-robin balance report (20 games per pair = 200 matches)
cargo run --release -p fcg-cli -- balance 20

# Benchmark Hard Determinized MCTS vs. Easy Heuristic AI
cargo run --release -p fcg-cli -- mcts-bench 20 80

# Test randomized fresh-install starter deck win-rate spread
cargo run --release -p fcg-cli -- starter-balance 10
```

### Platform Builds (Windows & Android)
See [the packaging guide](../art/README.md) for prerequisites and instructions to build the Windows installer, portable game, Android APK and standalone card pack together. Run `./scripts/package_windows_setup.sh path/to/portable.zip path/to/windows-setup.zip` to make just the installer from a matching portable package.

---

## 2. How to Add or Change a Card End-to-End

1. **Edit `data/cards.json`:** Add or update the card entry with unique `id` and `name`, valid `faction`, `type`, `subtypes`, `rarity`, `cost`, `attack`/`health` (for Soldiers), `keywords`, `rules_text`, `supply_cap`, `ownership_cap` (`supply_cap + 20`), and `deck_limit` (3 for Folk/Choice/Renowned, 2 for Crown, `null` for Basic Lands).
2. **Extend the Ability Model (only if introducing a brand-new mechanic):**
   - Add structured variants in `crates/core/src/ability.rs`.
   - Add parsing rules in `crates/core/src/rules_parser.rs`.
   - Implement execution in `crates/core/src/engine.rs`.
3. **Run the 1,000-card coverage test:**
   ```bash
   cargo test -p fcg-core all_1000_cards_compile_with_zero_ignored_text
   ```
   This test **fails loudly** if any sentence or keyword on any card cannot compile into a structured `CardAbilities` entry.
4. **Verify 10-year supply math & randomized starter decks:**
   ```bash
   cargo test -p fcg-progression --release
   ```
5. **Run AI balance check:**
   ```bash
   cargo run --release -p fcg-cli -- balance 20
   ```
6. **Art pipeline (separate from code PRs):** Paint illustration per `docs/ART_STYLE.md`, audit for AI anatomy/text errors, frame at 750×1050 px, and commit **only final approved art once as compressed `.webp` via Git LFS**.

---

## 3. Automatic game releases

[Publish game builds](../.github/workflows/release.yml) runs when game code, dependencies, artwork inputs, Android files or data change on `main`. It also supports **Actions → Publish game builds → Run workflow** on `main` for a manual rebuild. Documentation and packaging-only edits do not trigger a duplicate game release.

1. Work on a topic branch and run `./scripts/ci-check.sh`. For a version bump, update the workspace version, lockfile, Android version name and changelog together.
2. For a new art pack, publish the input ZIP first, then update the version pin in `scripts/install_card_art.sh` and the 1,000 hashes in `art/SHA256SUMS` together. Reusing the last published pack lets the workflow build a new version before its own release exists.
3. Merge with `--no-ff`. Actions checks the game, builds both platforms, tests the installed game on Windows and signs the APK on a separate runner. Each pre-release uses `v<version>-build.<run number>` and Android version code `10 + run number`. Keep this workflow's run numbering continuous so Android upgrades remain possible.
4. The workflow uploads the APK, Windows setup ZIP, portable ZIP, card pack and checksums to a draft before publishing. Re-run a failed job to finish an interrupted upload. Existing public releases remain intact.

The repository Actions secret `FCG_ANDROID_DEBUG_KEYSTORE_B64` holds the base64-encoded v0.8.0 test keystore. Keep a private backup. The release job checks the signing certificate and stops if the secret is missing or different. Never commit the keystore or publish it as a build artifact. Store distribution requires a separate production signing process.

---

## 4. Pull Request / Review Checklist

- [ ] `cargo fmt --all -- --check` passes with zero diffs.
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes with zero warnings.
- [ ] `cargo test --workspace` passes, including `all_1000_cards_compile_with_zero_ignored_text` and `ten_thousand_random_starter_decks_are_legal_castable_and_in_power_band`.
- [ ] No derived build artifacts (`target/`, `*.apk`, `*.exe`, `*.db`), secrets, or draft art committed.
- [ ] Any new rules/mechanics include negative rules-enforcement tests proving illegal actions are rejected.
- [ ] Any new UI action is mapped across Touch, Xbox/Android Gamepad, and Mouse & Keyboard.