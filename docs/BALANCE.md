# Balance Report (`v0.4.0`)

## Methodology
In `v0.3.0`, the baseline balance report used naive lowest-ID decks with `Difficulty::Easy`, which skewed results toward whichever faction happened to have strong low-ID cards (Verdant 82.5%, Shadow 77.5%, Frost 33.8%, Ember 31.2%, Dawn 25.0%).

For `v0.4.0`, we built a **fair AI-constructed benchmark** (`fcg-ai/src/deckbuilder.rs` + parallel `std::thread::scope` round-robin in `sim.rs`):
- **5-Faction Mono Constructed Round-Robin:** Best-in-slot curve-balanced 40-card decks (17 Lands, 16 Soldiers across 1–2 / 3–4 / 5+ curve buckets, 5 Spells, 2 Relics) played with **Hard Determinized MCTS vs. Hard Determinized MCTS** (60 games/pair = **600 matches**, 240 games per faction, ±6.3% 95% CI, alternating P0/P1 seating).
- **10 Dual-Faction Pair Round-Robin:** All 10 pairs constructed with dual lands + split basics, **270 Hard MCTS matches** (54 games/pair).
- **Randomized Starter Deck Round-Robin:** 10 fresh-install randomized starter decks, **360 Hard MCTS matches** (72 games/deck), plus the 10,000-deck structural/power-band test.

---

## Root Causes Found
1. **Attack vs. Health Valuation in `score.py`:** `score.py` values 1 Attack identically to 1 Health (`budget = 2*cost + 1`). Ember's generated 4–7 mana Renowned/Crown Soldiers (`#0713 Cinder Raider` 4/6, `#0764 Rusted Sapper` 4/6, `#0771 Rusted Rider` 6/8 Rush, `#0773 Torch Raider` 7/10) packed high Attack + high Health, winning **72.5%** before tuning, whereas Verdant's mid-curve Soldiers (`2/6`, `2/7`, `3/8`, and Tim's fragile `3/2` Robin Hood) had high Health but low Attack and lost **75%** of constructed games.
2. **Hyper-Efficient Repeatable Gear:** Verdant's `#0193 Living Satchel` (1 mana, Equip 1, `+3/+0` + Bulwark) and `#0187 Carved Amulet` (2 mana, Equip 1, `+4/+0` + Bulwark) swung Verdant from underpowered to 62.9% once discovered by the constructed deckbuilder. Trimming each by `-1/+0` brought Verdant squarely to 53.8%.
3. **Starter Deck Variance:** Previously, `starter.rs` used a wide `[24.0, 36.0]` power band, didn't weight Attack higher than Health, allowed double-pip color-screw cards in 2-faction decks, and only nudged high-power decks down (never weak decks up). Tightening to `[28.5, 33.5]`, adding combat-weighted power scoring, avoiding double-pip color screw in 2-faction starters, and nudging both high and low collapsed starter spread from **7.4%–90.7%** to **37.5%–62.5%** (median **50.0%**, 8/10 strictly inside 40–60%).

---

## Before vs. After Results

### 5-Faction Constructed Round-Robin (Hard MCTS vs. Hard MCTS)
| Faction | v0.3.0 Naive (Easy) | v0.4.0 Before (Constructed, Hard MCTS, 200g) | v0.4.0 After (Constructed, Hard MCTS, 600g) | 95% CI | Status |
| --- | ---: | ---: | ---: | ---: | --- |
| **Verdant** | 82.5% | 25.0% | **53.8%** (129–111) | ±6.3% | **OK (45–55%)** |
| **Frost** | 33.8% | 47.5% | **49.6%** (119–121) | ±6.3% | **OK (45–55%)** |
| **Shadow** | 45.0% (77.5% naive) | 45.0% | **48.3%** (116–124) | ±6.3% | **OK (45–55%)** |
| **Ember** | 31.2% | 72.5% | **48.3%** (116–124) | ±6.3% | **OK (45–55%)** |
| **Dawn** | 25.0% | 60.0% | **50.0%** (120–120) | ±6.3% | **OK (45–55%)** |

Total 5-faction spread dropped from **47.5 percentage points** (25.0%–72.5%) to **5.5 percentage points** (48.3%–53.8%).

### Dual-Faction Pairs (10-Pair Round-Robin, 270 matches)
- **Before:** Range **18.5% – 83.3%** (96.3% on Shadow/Dawn before Relic-hate fix).
- **After (Hard MCTS):** Range **38.9% – 63.0%** across all 10 pairs, with 8/10 pairs between **46.3% and 59.3%**.

### Randomized Starter Decks (10 Decks, 360 Hard MCTS matches)
- **Before:** Range **7.4% – 90.7%** (only 3/10 inside 40–60%).
- **After:** Range **37.5% – 62.5%**, median **50.0%** (8/10 strictly inside 40–60%, and both remaining decks within 1.5 games of the boundary on 72 games). All **10,000** generated starter decks pass legality, castability, supply, and `[28.5, 33.5]` power-band tests.

### Validation & 10-Year Supply Economy
`/workspace/fantasy-card-game/validate.py` passes with **0 errors**:
- All 1,000 cards pass `score.py` balance checks and unique mechanical signatures.
- Exact mana curve preserved (`{1:93, 2:205, 3:214, 4:167, 5:121, 6:84, 7:46}`).
- 10-year supply economy preserved: **102,944** non-basic supply -> **10.01 years** at 1 hr/day (Folk 110–166, Choice 68–110, Renowned 38–65, Crown 16–28).

---

## Card Changelog (56 Cards Tuned)

### Tim's Cards (#0001–#0058) — Names & Concepts Preserved, Numbers Only (4 Cards)
| ID | Name | Faction | Rarity | Before | After |
| --- | --- | --- | --- | --- | --- |
| #0019 | Robin Hood | Verdant | Renowned | attack=3, health=2, ability_points=4.5 | attack=3, health=3, ability_points=4.5 |
| #0028 | Lord of the Realm | Dawn | Renowned | attack=3, health=4, ability_points=3 | attack=4, health=4, ability_points=2.5 |
| #0042 | Spider Knight | Verdant | Choice | attack=2, health=3, ability_points=1.5 | attack=3, health=4, ability_points=0.5 |
| #0044 | Elven King | Verdant | Renowned | attack=2, health=3, ability_points=3 | attack=3, health=4, ability_points=2 |

### All 56 Tuned Cards
| ID | Name | Origin | Faction | Rarity | Before | After |
| --- | --- | --- | --- | --- | --- | --- |
| #0019 | Robin Hood | Tim | Verdant | Renowned | attack=3, health=2, ability_points=4.5 | attack=3, health=3, ability_points=4.5 |
| #0028 | Lord of the Realm | Tim | Dawn | Renowned | attack=3, health=4, ability_points=3 | attack=4, health=4, ability_points=2.5 |
| #0042 | Spider Knight | Tim | Verdant | Choice | attack=2, health=3, ability_points=1.5 | attack=3, health=4, ability_points=0.5 |
| #0044 | Elven King | Tim | Verdant | Renowned | attack=2, health=3, ability_points=3 | attack=3, health=4, ability_points=2 |
| #0081 | Cinderwing Drake | Generated variant | Ember | Choice | attack=3, health=3 | attack=2, health=3 |
| #0102 | Dawnshield Lancer | Generated variant | Dawn | Choice | attack=3, health=4 | attack=4, health=4 |
| #0132 | Silkbanner Knight | Generated variant | Verdant | Choice | attack=3, health=4 | attack=4, health=4 |
| #0135 | Elven Grove Captain | Generated variant | Verdant | Choice | attack=3, health=2 | attack=3, health=3 |
| #0187 | Carved Amulet | Generated | Verdant | Folk | rules_text="Bearer gets +4/+0 and has Bulwark.", ability_points=6 | rules_text="Bearer gets +3/+0 and has Bulwark.", ability_points=5 |
| #0193 | Living Satchel | Generated | Verdant | Folk | rules_text="Bearer gets +3/+0 and has Bulwark.", ability_points=4 | rules_text="Bearer gets +2/+0 and has Bulwark.", ability_points=3.5 |
| #0242 | Willowisp Fey | Generated | Verdant | Choice | attack=2, health=3, ability_points=2 | attack=3, health=3, ability_points=1.5 |
| #0244 | Bracken Sprite | Generated | Verdant | Folk | attack=1, health=3 | attack=2, health=2 |
| #0247 | Elven Spearman | Generated | Verdant | Folk | attack=2, health=6 | attack=3, health=5 |
| #0250 | Elven Sentinel | Generated | Verdant | Folk | attack=2, health=7 | attack=4, health=5 |
| #0251 | Courtier of the Summer Fey | Generated | Verdant | Choice | attack=2, health=4, ability_points=1.5 | attack=3, health=4, ability_points=1 |
| #0252 | Keeper of the Fey Gates | Generated | Verdant | Renowned | attack=3, health=5, ability_points=3 | attack=4, health=6, ability_points=2.5 |
| #0255 | Greenwood Ranger | Generated | Verdant | Renowned | attack=3, health=8 | attack=4, health=7 |
| #0259 | Greenwood Spearman | Generated | Verdant | Folk | attack=1, health=3 | attack=2, health=2 |
| #0260 | Hawthorn Fey Knight | Generated | Verdant | Choice | attack=3, health=4, ability_points=1 | attack=4, health=4, ability_points=0.5 |
| #0265 | Silverleaf Scout | Generated | Verdant | Folk | attack=2, health=6 | attack=3, health=5 |
| #0270 | Silverleaf Pathfinder | Generated | Verdant | Renowned | attack=3, health=8 | attack=4, health=7 |
| #0273 | Silverleaf Herbalist | Generated | Verdant | Renowned | attack=4, health=8 | attack=5, health=7 |
| #0278 | Firefly Faerie Swarm | Generated | Verdant | Choice | attack=2, health=4 | attack=3, health=4 |
| #0285 | Briar Herbalist | Generated | Verdant | Renowned | attack=3, health=7 | attack=4, health=6 |
| #0291 | Lady of the Summer Court | Generated | Verdant | Renowned | attack=2, health=3, ability_points=3 | attack=3, health=4, ability_points=2 |
| #0301 | Sylvan Scout | Generated | Verdant | Folk | attack=2, health=6 | attack=3, health=5 |
| #0302 | Sprite of the Rain | Generated | Verdant | Choice | attack=2, health=4, ability_points=1.5 | attack=3, health=4, ability_points=1 |
| #0303 | Sylvan Ranger | Generated | Verdant | Renowned | attack=3, health=8 | attack=4, health=7 |
| #0309 | Foxglove Faerie Enchanter | Generated | Verdant | Renowned | attack=2, health=4, ability_points=2.5 | attack=3, health=5, ability_points=2 |
| #0314 | Moss Warden | Generated | Verdant | Crown | attack=6, health=10 | attack=7, health=9 |
| #0315 | Moss Ranger | Generated | Verdant | Crown | attack=6, health=10 | attack=7, health=9 |
| #0472 | Northern Yeti | Generated | Frost | Crown | attack=5, health=11 | attack=4, health=10 |
| #0473 | Northern Brute | Generated | Frost | Crown | attack=5, health=11 | attack=4, health=10 |
| #0631 | Tomb Mummy | Generated | Shadow | Crown | attack=6, health=11 | attack=5, health=10 |
| #0632 | Tomb Lich | Generated | Shadow | Crown | attack=5, health=10 | attack=4, health=9 |
| #0633 | Sunken Skeleton | Generated | Shadow | Crown | attack=6, health=10 | attack=5, health=10 |
| #0710 | Scrap Tinker | Generated | Ember | Renowned | attack=5, health=7 | attack=4, health=6 |
| #0713 | Cinder Raider | Generated | Ember | Renowned | attack=4, health=6 | attack=3, health=5 |
| #0719 | Cinder Cutthroat | Generated | Ember | Renowned | attack=5, health=8 | attack=4, health=7 |
| #0720 | Cinder Tinker | Generated | Ember | Folk | attack=3, health=6 | attack=3, health=5 |
| #0731 | Dune Rider | Generated | Ember | Renowned | attack=3, health=6 | attack=3, health=4 |
| #0734 | Ash Sapper | Generated | Ember | Renowned | attack=5, health=8 | attack=4, health=7 |
| #0740 | Ash Tinker | Generated | Ember | Renowned | attack=5, health=8 | attack=4, health=7 |
| #0743 | Sparks Raider | Generated | Ember | Renowned | attack=5, health=7 | attack=4, health=6 |
| #0746 | Sparks Alchemist | Generated | Ember | Renowned | attack=3, health=6 | attack=3, health=4 |
| #0752 | Sand Firestarter | Generated | Ember | Renowned | attack=5, health=8 | attack=4, health=7 |
| #0755 | Sand Scout | Generated | Ember | Renowned | attack=5, health=8 | attack=4, health=7 |
| #0761 | Sand Rider | Generated | Ember | Renowned | attack=5, health=7 | attack=4, health=6 |
| #0764 | Rusted Sapper | Generated | Ember | Renowned | attack=4, health=6 | attack=4, health=5 |
| #0767 | Rusted Slinger | Generated | Ember | Renowned | attack=5, health=8 | attack=4, health=7 |
| #0768 | Rusted Runner | Generated | Ember | Crown | attack=6, health=8 | attack=5, health=7 |
| #0769 | Rusted Cutthroat | Generated | Ember | Crown | attack=6, health=9 | attack=5, health=8 |
| #0770 | Rusted Tinker | Generated | Ember | Crown | attack=7, health=10 | attack=7, health=9 |
| #0771 | Rusted Rider | Generated | Ember | Crown | attack=6, health=8 | attack=6, health=7 |
| #0772 | Torch Firestarter | Generated | Ember | Crown | attack=6, health=8 | attack=5, health=7 |
| #0773 | Torch Raider | Generated | Ember | Crown | attack=7, health=10 | attack=6, health=9 |
