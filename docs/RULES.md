# Authoritative Rules Reference (`fcg-core`)

This document is the exact rules specification enforced by `crates/core/src/engine.rs`. Every rule below is covered by unit tests (including negative tests asserting illegal actions are rejected).

## 1. Deck & Match Setup
- **Deck size:** Minimum 40 cards.
- **Copy limits:** Max **3** copies per Folk / Choice / Renowned card; max **2** copies per Crown card; **unlimited** Basic Lands (*Forest*, *Lands of Ice*, *Shadow Lands*, *Sand Dunes*, *Green Plains*).
- **Starting state:** 20 Life each, 0 Crystal (max 3; 4 with *Prismatic Hourglass*), 7-card opening hand, 1 free mulligan (shuffle hand back, draw 7, then place 1 card on bottom of deck).
- **First turn:** Starting player skips their first Draw step.

## 2. Turn Structure & Priority
1. **Ready:** Untap all permanents you control; remove summoning sickness from Soldiers you controlled since start of turn; reset per-turn Land counter; advance Day/Night if applicable.
2. **Draw:** Draw 1 card (skipped on Turn 1 for the starting player). Drawing from an empty deck deals 2 Fatigue damage. From **Round 15 onward**, both players take escalating Fatigue damage (1 + round − 15) each turn so matches never stall indefinitely.
3. **First Build:** Play up to 1 Land/turn, cast Soldiers, Relics, Deeds, Replies, activate abilities, or Equip Gear (max 2 Gear per Soldier).
4. **Battle:**
   - **Declare Attackers:** Choose ready, non-sick (or `Rush`) Soldiers; attackers tap unless they have `Vigilance`.
   - **Response Window:** Both players may cast `Reply` Spells or instant abilities on the LIFO stack.
   - **Declare Blockers:** Defender assigns ready Soldiers to attackers, respecting evasion:
     - `Skyborne` can only be blocked by `Skyborne` or `Lookout`.
     - `Nightveil` cannot be blocked unless a card overrides it (e.g., *Dawnlight Lantern*).
     - `Nimble` cannot be blocked by Soldiers with Attack ≥ 4.
   - **Response Window:** Both players may respond before damage.
   - **Combat Damage (Two-Step):**
     - *Step 1 (Vanguard / Twinblow first strike):* Soldiers with `Vanguard` or `Twinblow` deal combat damage first. Lethal damage destroys Soldiers before Step 2.
     - *Step 2 (Normal damage):* Surviving Soldiers without `Vanguard` (plus `Twinblow` Soldiers striking a second time) deal combat damage.
     - `Overwhelm` carries excess attacker damage to the defending player.
     - `Siphon` heals the controller equal to damage dealt.
     - `Duelist` grants +2/+0 while blocked by or blocking a single Soldier.
5. **Second Build:** Same permissions as First Build.
6. **End:** Trigger `AtEndOfTurn` effects (e.g., `Mend N`, token decay), clear temporary buffs and non-lethal Soldier damage, discard down to max hand size (7).

## 3. Keywords & Special Mechanics
- **12 Core Keywords:** `Rush`, `Vanguard`, `Twinblow`, `Skyborne`, `Lookout`, `Siphon`, `Overwhelm`, `Nightveil`, `Nimble`, `Bulwark` (prevents the first damage each turn), `Mend N` (heal N at end of turn), `Duelist`.
- **Crystal (`Store N` & `Amplified:`):** `Store N` increases your Crystal counter by N (capped at 3, or 4 with *Prismatic Hourglass*). Spells with `Amplified:` may spend 1 Crystal on cast to unlock their bonus effect.
- **Legends:** You cannot play a Legend if you already control one with the same name.
- **Twilight's Survival Replacement:** While *Twilight, Last of the Old Watch* is in play, if your Life would drop to 0 or less, it stays at 1 instead and Twilight is sacrificed (once per Twilight).
- **Dark Night:** Remains a Shadow Spell (never converted to a Basic Land).

## 4. Ambiguities Resolved in `fcg-core`
1. **Stack resolution order:** Strict LIFO; `Deed` Spells require own Build phase and empty stack, while `Reply` Spells can respond to any Spell or combat step.
2. **Mana auto-tap & undo:** Players can preview exact tapped Lands (`preview_auto_tap`) and undo unpaid taps (`Action::UndoManaTap`) before committing a Spell.
3. **Evasion stacking:** A `Skyborne` + `Nimble` attacker requires a blocker that satisfies *both* constraints (e.g., `Skyborne`/`Lookout` with Attack ≤ 3).
4. **Gear limit:** Attempting to Equip a 3rd Gear onto a Soldier is rejected cleanly by the engine (max 2 Gear/Soldier).
5. **Starter deck supply:** The 23 non-basic cards in a fresh-install randomized starter deck are minted from the device's per-card `mint_cap` so total device supply never exceeds the 10-year cap.

## LAN Multiplayer Version Parity Rule
- Both players in a LAN duel or card trade **must run the exact same game version**.
- Before deck commitment or trade locking, both devices exchange a `VersionIdentity` containing:
  1. `game_semver` (e.g., `0.4.0`)
  2. `protocol_version`
  3. `card_data_sha256` (canonical SHA-256 of `data/cards.json`)
  4. `rules_engine_hash` (deterministic build fingerprint of `fcg-core` + protocol)
- If any field differs, the match or trade is refused with a clear message on both devices (`Version mismatch: you have vX, opponent has vY — both players need the same version`) and a link to the GitHub Releases page.
- Discovery lists continue to display peers on other versions, greyed out with their version label.
