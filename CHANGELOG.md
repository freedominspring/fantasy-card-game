# Changelog

All notable changes to this project are documented here. This project follows [Semantic Versioning](https://semver.org/) and [Conventional Commits](https://www.conventionalcommits.org/).

## [v0.2.0] - 2026-12-28

### Added
- `fcg-progression` crate:
  - 14-card 30-minute booster pack engine with exact slot odds, 2-pack Renowned+ & 19-pack Crown pity timers, near-exhaustion preference for cards with < 3 owned copies, empty-tier rollover, and full-set exhaustion bonus XP/shards.
  - Per-device mint & ownership supply cap enforcement (102,944 non-basic copies per 1,000-card set, unlimited Basic Lands, independent per-set 10-year clocks) verified by a full card-by-card 10-year supply simulation test (~10.0 years at 1 hr/day).
  - Monotonic `ActivePlayTimer` with 90s idle prompt, 120s pause, and pre-round-3 concede forfeiture.
  - 5-chapter campaign (Prologue + Chapters 1–5) & XP/level curve (levels 1–30 requiring `200 + 50 * (L - 1)` XP; post-30 cosmetic shard milestones).
  - Atomic two-phase-commit `TradeSession` and append-only SHA-256 hash-chained `TradeLedger` with serial-number duplicate protection and mint-cap isolation.
- `fcg-net` crate:
  - Offline LAN peer-to-peer protocol types: `DiscoveryBeacon` (mDNS / UDP broadcast), 6-digit pairing, SHA-256 deck & rules commitments, hidden-information-safe `PlayerView`, host-authoritative `NetMessage` envelopes, 2-minute reconnect support, and 2PC trade messages with JSON roundtrip tests.

## [v0.1.0] - 2026-12-28

### Added
- Cargo workspace scaffold (`fcg-core`, `fcg-progression`, `fcg-ai`, `fcg-net`, `fcg-client`, `fcg-cli`), `.gitignore`, and Git LFS tracking (`.gitattributes`).
- Complete 1,000-card JSON loader (`CardDatabase`) and structured, data-driven `CardAbilities` compiler achieving **100% clause coverage across all 1,000 cards** with zero ignored text.
- Authoritative `fcg-core` rules engine: Essence pool & tapping, 1 Land/turn, Soldiers, Spells (Deeds & Replies with LIFO stack & auto-pass), Relics & Gear Equip (max 2 Gear/Soldier), two-step combat with all 12 keywords, Twilight's survival replacement effect, Day/Night switching, Round 15+ fatigue, deterministic SplitMix64 RNG, and serializable action log.
- Strict rules-enforcement test suite rejecting illegal timing, mana, tapping, summoning sickness, Legend duplicates, Equip limits, and invalid blocks.
- Initial heuristic opponent and `fcg-cli` seeded AI vs. AI duel runner.
