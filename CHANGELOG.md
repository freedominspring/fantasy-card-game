# Changelog

All notable changes to this project are documented here. This project follows [Semantic Versioning](https://semver.org/) and [Conventional Commits](https://www.conventionalcommits.org/).

## [v0.1.0] - 2026-12-28

### Added
- Cargo workspace scaffold (`fcg-core`, `fcg-progression`, `fcg-ai`, `fcg-net`, `fcg-client`, `fcg-cli`), `.gitignore`, and Git LFS tracking (`.gitattributes`).
- Complete 1,000-card JSON loader (`CardDatabase`) and structured, data-driven `CardAbilities` compiler achieving **100% clause coverage across all 1,000 cards** with zero ignored text.
- Authoritative `fcg-core` rules engine: Essence pool & tapping, 1 Land/turn, Soldiers, Spells (Deeds & Replies with LIFO stack & auto-pass), Relics & Gear Equip (max 2 Gear/Soldier), two-step combat with all 12 keywords, Twilight's survival replacement effect, Day/Night switching, Round 15+ fatigue, deterministic SplitMix64 RNG, and serializable action log.
- Strict rules-enforcement test suite rejecting illegal timing, mana, tapping, summoning sickness, Legend duplicates, Equip limits, and invalid blocks.
- Initial heuristic opponent and `fcg-cli` seeded AI vs. AI duel runner.
