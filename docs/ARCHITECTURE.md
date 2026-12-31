# System Architecture

## Cargo Workspace Crates

| Crate | Purpose |
| --- | --- |
| `crates/core` (`fcg-core`) | Authoritative rules engine, 1,000-card database loader, 100%-coverage `rules_parser`, structured `CardAbilities`, deterministic seeded RNG, and MTG Arena-inspired `ux.rs` API. |
| `crates/progression` (`fcg-progression`) | 14-card 30-min booster opener with pity timers & <3 preference, 10-year supply simulator, monotonic anti-idle `ActivePlayTimer`, 5-chapter campaign + XP/levels, atomic 2PC `TradeSession` + SHA-256 `TradeLedger`, and randomized fresh-install `starter.rs` generator. |
| `crates/ai` (`fcg-ai`) | Determinized (Information Set) MCTS (`mcts.rs`), rich board/hand/Crystal/lethal evaluator (`eval.rs`), Easy/Normal/Hard presets, 6-chapter campaign opponent deck-builder (`campaign_decks.rs`), and self-play harness (`sim.rs`). |
| `crates/net` (`fcg-net`) | Offline LAN P2P cross-play protocol: `DiscoveryBeacon`, 6-digit pairing, SHA-256 deck/rules commitments, hidden-info-safe `PlayerView`, host-authoritative `NetMessage`, and 2PC trade packets. |
| `crates/client` (`fcg-client`) | Cross-platform Windows + Android client layer: unified `input.rs` (Touch + Xbox/Android Gamepad + Mouse & Keyboard), responsive `layout.rs` (Portrait, Landscape, Android TV, Desktop), and `#[cfg]`-gated `platform.rs`. |
| `crates/cli` (`fcg-cli`) | Developer & balance CLI: `duel`, `supply-sim`, `balance`, `mcts-bench`, `starter-balance`. |

## Data Flow & Authoritative Boundaries
```
[data/cards.json (1,000 cards)]
        │
        ▼ (compile once at startup; 0 ignored clauses)
[fcg-core: CardDb + Engine + GameEvent stream]
   ├──► [fcg-ai: Determinized MCTS / Campaign Bots]
   ├──► [fcg-progression: Collection, Boosters, Starter Decks, TradeLedger]
   ├──► [fcg-net: Host-Authoritative LAN P2P (Windows <-> Android)]
   └──► [fcg-client: InputRouter + ResponsiveLayout + Bevy UI (v0.4.0)]
```

## MTG Arena-Inspired Engine UX API (`crates/core/src/ux.rs`)
- **Auto-tap mana solver:** `preview_auto_tap` shows which Lands will tap before casting; `Action::UndoManaTap` reverses manual taps prior to commitment.
- **Highlight queries:** `playable_hand_indices`, `valid_targets_for_hand_card`, `legal_attackers`, and `legal_blockers_for_attacker`.
- **Smart auto-pass:** Automatically passes empty priority windows unless `PhaseStops` or `full_control` is enabled.
- **Bulk combat shortcuts:** `Action::AttackWithAll` and `Action::NoBlocks`.
- **Rope timer & animations:** `TurnTimerConfig`/`TurnTimerState` plus a structured `GameEvent` queue (`drain_events`) so the UI never has to infer animations from state diffs.

## Graphical Client & Platform Notes (Windows & Android)
- **Recommended engine:** **Bevy** (pure Rust, compiles cleanly to `x86_64-pc-windows-msvc` and `aarch64-linux-android` via `cargo-apk` / `xbuild`, integrates with `gilrs` for Windows XInput & Android `GameActivity` controllers).
- **Platform abstraction (`crates/client/src/platform.rs`):** Keeps OS-specific code minimal behind `#[cfg(target_os = "android")]` and `#[cfg(target_os = "windows")]` for save paths, LAN discovery backends, and default form factor.
- **Responsive layout profiles (`crates/client/src/layout.rs`):**
  - `PortraitPhone` (tall vertical board, bottom fanned hand)
  - `LandscapePhone` (side-by-side board, compact HUD)
  - `AndroidTv` (16:9 widescreen, **5% overscan safe-area margins**, 1.35× UI scale, gamepad-first focus ring)
  - `DesktopWindow` (resizable Windows landscape & fullscreen with hover tooltips)
  - Live `on_resize(width, height)` handles rotation and window resizing without losing match state.
- **Android Manifest checklist (for `v0.4.0` APK packaging):**
  - Declare `android.software.leanback` (`required="false"`) + `LEANBACK_LAUNCHER` intent filter and TV banner for Android TV.
  - Declare `android.hardware.touchscreen` (`required="false"`) and `android.hardware.gamepad` (`required="false"`) so phones, tablets, TVs, and controller-only setups can all install.
  - Set `android:screenOrientation="fullSensor"` and handle `orientation|screenSize|keyboardHidden` config changes seamlessly.

## LAN Version Handshake (`fcg-net`)
- `VersionIdentity::current(cards_json)` builds the four-field fingerprint embedded in every `DiscoveryBeacon` and `NetMessage::PairingHello`.
- `verify_peer_version(local, remote)` checks all four fields and returns `Err(VersionMismatch)` listing every mismatched field plus a formatted user message pointing to `RELEASES_URL`.
- `validate_pairing_hello(host_version, msg)` gates incoming TCP pairing and emits `NetMessage::VersionMismatchRejected` before deck commitment or trade preparation.
- `evaluate_discovered_peer(local, beacon)` classifies discovered peers into compatible or greyed-out rows with `version_label` for the lobby UI.

## Graphical client, animations, audio and match stats
- **`fcg-core/src/stats.rs`:** Pure `MatchStats::compute` derives full post-match stats (including turn-by-turn `life_graph`, `cards_played_by_type`, `mvp_card`, XP/level-up, and booster-timer progress) directly from `GameState::log` and `GameState::event_history`.
- **`fcg-client/src/anim.rs` & `audio.rs`:** Exhaustive `event_to_animation` and `event_to_sfx` functions cover every `GameEvent` variant (verified by `every_game_event_variant_has_animation_and_sfx`). The client build script indexes `data/sfx/*.wav` by filename and embeds the files for offline playback on every platform. `SfxBank` looks up each clip and its gain in `data/sfx.json`. All masters use 24 kHz mono 16-bit PCM with a standard 44-byte WAV header. The masters were made from original OpenAI Sound effects, layered, edited and mixed for this game.
- **Playback** runs in `app/mixer.rs` after the animation systems. An animation can hold a sound until contact. Reduced motion sends the same cue directly to the mixer. The mixer caches audio assets, starts up to three sounds per frame and keeps up to six voices active. A foreground hit lowers the volume of less important sounds. Playback speed variations never consume match randomness.
- **`fcg-client/src/credits.rs` & `data/credits.json`:** Single editable credits & open-source attribution data file; opens `https://MelodiumHouse.com` in browser on Windows/Android and displays text-only on Android TV.
- **`fcg-client/src/bin/fantasy-card-game.rs`:** Bevy 0.15 + `gilrs` binary (`--features gui`) supporting `--portrait`, `--tv`, and headless `--smoke-test`.

### v0.6.0 Additions
- `crates/net/src/transport.rs`: Stdlib non-blocking UDP discovery (`41900`) & TCP P2P framing (`41901`).
- `crates/client/src/profile.rs`: Persistent local `PlayerProfile` (first-install randomized starter deck, collection, supply caps, 30-min booster timer, campaign XP/levels, deck builder, trade ledger).
- `crates/client/src/lan_session.rs`: Non-blocking Bevy LAN session & atomic trade controller.
- `scripts/package_release.sh`: Rebuilds Windows x64 zip and Android arm64 APK bundling finished card art as release assets only (never committed to Git).

### v0.7.0 Additions
- crates/client/src/polish.rs: pure, unit-tested helpers for target options, numpad, Bezier splines, particles, tutorial steps, and auto-pass.
- crates/client/src/app.rs: target picker, tutorial and zoom overlays, FX layer, phase strip, numpad UI.

### v0.7.1 Additions
- crates/net/src/lib.rs: PlayerView::from_state_with_actions attaches the viewer's legal actions only when that viewer has priority.
- crates/client/src/app/navigation.rs: universal focus navigation discovers every rendered UiAction and dispatches controller and keyboard activation through the same handler as touch and mouse input.
