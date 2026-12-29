# Windows & Android Full Feature Parity Checklist

Both Windows (`x86_64-pc-windows-msvc`) and Android (`aarch64-linux-android`) compile from the **exact same Rust workspace** (`fcg-core`, `fcg-progression`, `fcg-ai`, `fcg-net`, `fcg-client`). Platform differences live strictly inside `crates/client/src/platform.rs` behind small `#[cfg(...)]` gates.

| Feature Area | Android (Phone / Tablet / TV) | Windows (Desktop) | Status |
| --- | --- | --- | --- |
| 1,000-card database & 100% data-driven rules engine | Shared `fcg-core` | Shared `fcg-core` | Verified (`v0.3.0`) |
| Determinized MCTS AI (Easy / Normal / Hard) | Shared `fcg-ai` | Shared `fcg-ai` | Verified (`v0.3.0`) |
| 14-card 30-min boosters, 10-year caps, XP, campaign | Shared `fcg-progression` | Shared `fcg-progression` | Verified (`v0.3.0`) |
| Randomized fresh-install starter decks | Shared `fcg-progression` | Shared `fcg-progression` | Verified (`v0.3.0`) |
| Save file format (collection, decks, trade ledger) | Identical JSON/SQLite schema in app files dir | Identical JSON/SQLite schema in `%APPDATA%\FantasyCardGame` | Verified (`v0.3.0`) |
| Cross-play LAN duels & atomic 2PC trading | NSD / UDP broadcast / Wi-Fi Direct (`fcg-net`) | mDNS / UDP broadcast / manual IP (`fcg-net`) | Protocol verified (`v0.3.0`) |
| Deterministic match-log SHA-256 parity across OS | `cross_play_deterministic_match_log_hash_is_identical` | Same test in Windows CI | Verified (`v0.3.0`) |
| Touch controls (drag, long-press, swipe, tap) | Native Android multi-touch | Optional touchscreen | Mapped & tested (`v0.3.0`) |
| Xbox / Bluetooth Gamepad (A/B/X/Y, bumpers, sticks) | Android `GameActivity` / `gilrs` | XInput via `gilrs` | Mapped & tested (`v0.3.0`) |
| Mouse & Keyboard (hover, right-click, 1–9, Space/A/N/F) | Optional USB/BT keyboard | Native Windows mouse & keyboard | Mapped & tested (`v0.3.0`) |
| Layouts (Portrait, Landscape, TV 5% safe-area, Resizable Desktop) | Auto-selected live on rotation / TV Leanback | Resizable landscape & fullscreen | Verified (`v0.3.0`) |
| Graphical Bevy renderer & packaged binaries | `.apk` / `.aab` via `cargo-apk` / `xbuild` | `.exe` via `x86_64-pc-windows-msvc` | Planned (`v0.4.0`) |
