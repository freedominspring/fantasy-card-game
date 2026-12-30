//! Authoritative game rules engine.
//!
//! All game state transitions go through `GameState::apply_action`, which validates
//! every rule before mutating state. Clients, AI, and LAN peers only submit
//! `Action` values; the engine is the single source of truth.

use crate::ability::*;
use crate::card::*;
use crate::deck::{validate_deck, DeckError};
use crate::rng::GameRng;
use crate::state::*;
use crate::ux::{GameEvent, Zone};
use std::collections::HashSet;

// Keep the card identity when an ability breaks its source as part of the cost.
#[derive(Clone, Copy)]
enum EffectSource<'a> {
    Permanent(PermanentId),
    Removed(PermanentId, &'a CardDef),
    Spell(&'a StackItem),
}

#[derive(Clone, Copy)]
struct DamageSource<'a> {
    player: PlayerId,
    card: Option<&'a CardDef>,
    is_combat: bool,
    shadow: bool,
}

impl GameState {
    /// Create a new two-player duel from two validated 40-card decks and a deterministic seed.
    ///
    /// Both players shuffle and draw 6 cards. A random player goes first and skips
    /// their first draw, starting directly in `Phase::FirstBuild` of Turn 1.
    pub fn new(
        db: &CardDatabase,
        mut deck0: Vec<String>,
        mut deck1: Vec<String>,
        seed: u64,
    ) -> Result<Self, DeckError> {
        validate_deck(db, &deck0)?;
        validate_deck(db, &deck1)?;

        let mut rng = GameRng::new(seed);
        rng.shuffle(&mut deck0);
        rng.shuffle(&mut deck1);

        let first = if rng.next_u64() % 2 == 0 {
            PlayerId::P0
        } else {
            PlayerId::P1
        };

        let mut state = Self {
            players: [
                PlayerState::new(PlayerId::P0, deck0),
                PlayerState::new(PlayerId::P1, deck1),
            ],
            permanents: Vec::new(),
            next_permanent_id: 1,
            round: 1,
            turn_number: 1,
            active_player: first,
            priority_player: first,
            phase: Phase::FirstBuild,
            time_of_day: TimeOfDay::Day,
            night_forced_until_eot: false,
            stack: Vec::new(),
            combat: CombatState::default(),
            player_hits: Vec::new(),
            result: None,
            rng,
            log: Vec::new(),
            pending_mana_taps: Vec::new(),
            events: Vec::new(),
            event_history: Vec::new(),
        };

        // Draw opening 6-card hands.
        for _ in 0..6 {
            for player in &mut state.players {
                player
                    .hand
                    .push(player.deck.pop().expect("validated deck size"));
            }
        }

        Ok(state)
    }

    // -----------------------------------------------------------------------
    // Effective stat & keyword queries (evaluating all active static modifiers)
    // -----------------------------------------------------------------------

    /// Compute a Soldier's current effective `(attack, health)` including Gear,
    /// temporary buffs, and all active static modifiers on the battlefield.
    pub fn effective_stats(&self, db: &CardDatabase, perm_id: PermanentId) -> (i32, i32) {
        let Some(perm) = self.permanent(perm_id) else {
            return (0, 0);
        };
        let mut atk = perm.base_attack + perm.temp_attack;
        let mut hp = perm.base_health + perm.temp_health;

        // 1. Self static modifiers
        if let Some(def) = db.get(&perm.card_id) {
            for m in &def.abilities.static_mods {
                if let StaticModifier::SelfStatBoost {
                    condition,
                    atk: da,
                    hp: dh,
                    ..
                } = m
                {
                    if self.eval_condition(db, perm, condition) {
                        atk += da;
                        hp += dh;
                    }
                }
            }
        }

        // 2. Attached Gear static modifiers
        for gear in self
            .permanents
            .iter()
            .filter(|g| g.attached_to == Some(perm_id))
        {
            if let Some(gdef) = db.get(&gear.card_id) {
                for m in &gdef.abilities.static_mods {
                    if let StaticModifier::BearerStatBoost {
                        condition,
                        atk: da,
                        hp: dh,
                        ..
                    } = m
                    {
                        if self.eval_condition(db, perm, condition) {
                            atk += da;
                            hp += dh;
                        }
                    }
                }
            }
        }

        // 3. Aura / lord static modifiers from friendly permanents
        for other in self
            .permanents
            .iter()
            .filter(|o| o.controller == perm.controller)
        {
            if let Some(odef) = db.get(&other.card_id) {
                for m in &odef.abilities.static_mods {
                    match m {
                        StaticModifier::OtherFriendlyStatBoost {
                            filter,
                            atk: da,
                            hp: dh,
                        } => {
                            if self.matches_soldier_filter(
                                db,
                                perm,
                                other.id,
                                other.controller,
                                filter,
                            ) {
                                atk += da;
                                hp += dh;
                            }
                        }
                        StaticModifier::NightFriendlySubtypeBoost {
                            subtype,
                            atk: da,
                            hp: dh,
                        } if (self.time_of_day == TimeOfDay::Night
                            || self.night_forced_until_eot)
                            && self.active_player == perm.controller
                            && perm
                                .subtypes
                                .iter()
                                .any(|s| s.eq_ignore_ascii_case(subtype)) =>
                        {
                            atk += da;
                            hp += dh;
                        }
                        _ => {}
                    }
                }
            }
        }

        (atk.max(0), hp.max(1))
    }

    /// Check whether a Soldier currently has a given `Keyword` (base, temporary,
    /// static conditional, or granted by attached Gear).
    pub fn has_keyword(&self, db: &CardDatabase, perm_id: PermanentId, kw: Keyword) -> bool {
        let Some(perm) = self.permanent(perm_id) else {
            return false;
        };
        if perm.keywords.contains(&kw) || perm.temp_keywords.contains(&kw) {
            return true;
        }
        if let Some(def) = db.get(&perm.card_id) {
            for m in &def.abilities.static_mods {
                match m {
                    StaticModifier::SelfStatBoost {
                        condition,
                        keyword: Some(k),
                        ..
                    } if *k == kw => {
                        if self.eval_condition(db, perm, condition) {
                            return true;
                        }
                    }
                    StaticModifier::VanguardWhileBlocking
                        if kw == Keyword::Vanguard && self.is_blocking(perm.id) =>
                    {
                        return true;
                    }
                    _ => {}
                }
            }
        }
        for other in self
            .permanents
            .iter()
            .filter(|p| p.controller == perm.controller && p.id != perm.id)
        {
            let Some(def) = db.get(&other.card_id) else {
                continue;
            };
            for modifier in &def.abilities.static_mods {
                match modifier {
                    StaticModifier::BearerStatBoost {
                        condition,
                        keyword: Some(k),
                        ..
                    } if other.attached_to == Some(perm_id)
                        && *k == kw
                        && self.eval_condition(db, perm, condition) =>
                    {
                        return true
                    }
                    StaticModifier::OtherFriendlyKeyword { filter, keyword }
                        if *keyword == kw
                            && self.matches_soldier_filter(
                                db,
                                perm,
                                other.id,
                                other.controller,
                                filter,
                            ) =>
                    {
                        return true
                    }
                    _ => {}
                }
            }
        }
        false
    }

    pub fn is_attacking(&self, perm_id: PermanentId) -> bool {
        self.combat.attackers.contains(&perm_id)
    }

    pub fn is_blocking(&self, perm_id: PermanentId) -> bool {
        self.combat.blockers.iter().any(|(b, _)| *b == perm_id)
    }

    fn eval_condition(&self, _db: &CardDatabase, perm: &Permanent, cond: &Condition) -> bool {
        let ctrl = perm.controller;
        match cond {
            Condition::Always => true,
            Condition::IsNight => {
                self.time_of_day == TimeOfDay::Night || self.night_forced_until_eot
            }
            Condition::ControlsLandsAtLeast(n) => {
                self.permanents
                    .iter()
                    .filter(|p| p.controller == ctrl && p.card_type == CardType::Land)
                    .count() as u32
                    >= *n
            }
            Condition::ControlsSoldiersAtLeast(n) => {
                self.permanents
                    .iter()
                    .filter(|p| p.controller == ctrl && p.card_type == CardType::Soldier)
                    .count() as u32
                    >= *n
            }
            Condition::ControlsRelicsAtLeast(n) => {
                self.permanents
                    .iter()
                    .filter(|p| p.controller == ctrl && p.card_type == CardType::Relic)
                    .count() as u32
                    >= *n
            }
            Condition::ControlsLandNamed(name) => self
                .permanents
                .iter()
                .any(|p| p.controller == ctrl && p.card_type == CardType::Land && p.name == *name),
            Condition::ControlsSubtype(sub) => self.permanents.iter().any(|p| {
                p.controller == ctrl
                    && p.card_type == CardType::Soldier
                    && p.subtypes.iter().any(|s| s.eq_ignore_ascii_case(sub))
            }),
            Condition::ControlsOtherSubtype(sub) => self.permanents.iter().any(|p| {
                p.controller == ctrl
                    && p.id != perm.id
                    && p.card_type == CardType::Soldier
                    && p.subtypes.iter().any(|s| s.eq_ignore_ascii_case(sub))
            }),
            Condition::BearsAnyGear => self
                .permanents
                .iter()
                .any(|g| g.attached_to == Some(perm.id)),
            Condition::BearsNamedGear(name) => self
                .permanents
                .iter()
                .any(|g| g.attached_to == Some(perm.id) && g.name == *name),
            Condition::IsAttacking => self.is_attacking(perm.id),
            Condition::IsBlocking => self.is_blocking(perm.id),
            Condition::BearerIsSubtype(sub) => {
                perm.subtypes.iter().any(|s| s.eq_ignore_ascii_case(sub))
            }
            Condition::OpponentMoreLife => {
                self.player(ctrl.opponent()).life > self.player(ctrl).life
            }
            Condition::OpponentMoreLifeOrHand => {
                let opp = self.player(ctrl.opponent());
                let me = self.player(ctrl);
                opp.life > me.life || opp.hand.len() > me.hand.len()
            }
            Condition::ControlsCrystalsAtLeast(n) => self.player(ctrl).crystals >= *n,
            Condition::HasNoCrystals => self.player(ctrl).crystals == 0,
            Condition::CardInDiscard(name) => self
                .player(ctrl)
                .discard
                .iter()
                .any(|cid| _db.get(cid).is_some_and(|d| d.name == *name)),
        }
    }

    fn matches_soldier_filter(
        &self,
        db: &CardDatabase,
        candidate: &Permanent,
        source_id: PermanentId,
        source_ctrl: PlayerId,
        filter: &SoldierFilter,
    ) -> bool {
        if candidate.card_type != CardType::Soldier {
            return false;
        }
        match filter {
            SoldierFilter::AllFriendly => candidate.controller == source_ctrl,
            SoldierFilter::OtherFriendly => {
                candidate.controller == source_ctrl && candidate.id != source_id
            }
            SoldierFilter::OtherAttackingFriendly => {
                candidate.controller == source_ctrl
                    && candidate.id != source_id
                    && self.is_attacking(candidate.id)
            }
            SoldierFilter::AllEnemies => candidate.controller != source_ctrl,
            SoldierFilter::AllEnemiesWithoutSkyborne => {
                candidate.controller != source_ctrl
                    && !self.has_keyword(db, candidate.id, Keyword::Skyborne)
            }
            SoldierFilter::AllWithoutSkyborne => {
                !self.has_keyword(db, candidate.id, Keyword::Skyborne)
            }
            SoldierFilter::FriendlyFaction(f) => {
                candidate.controller == source_ctrl && candidate.factions.contains(f)
            }
            SoldierFilter::OtherFriendlyFaction(f) => {
                candidate.controller == source_ctrl
                    && candidate.id != source_id
                    && candidate.factions.contains(f)
            }
            SoldierFilter::FriendlySubtypes(subs) => {
                candidate.controller == source_ctrl
                    && candidate
                        .subtypes
                        .iter()
                        .any(|cs| subs.iter().any(|req| cs.eq_ignore_ascii_case(req)))
            }
            SoldierFilter::OtherFriendlySubtypes(subs) => {
                candidate.controller == source_ctrl
                    && candidate.id != source_id
                    && candidate
                        .subtypes
                        .iter()
                        .any(|cs| subs.iter().any(|req| cs.eq_ignore_ascii_case(req)))
            }
        }
    }

    // -----------------------------------------------------------------------
    // Essence payment & auto-tapping
    // -----------------------------------------------------------------------

    /// Compute the effective Equip cost for a Gear after `EquipCostReduction` Wards.
    pub fn effective_equip_cost(&self, db: &CardDatabase, player: PlayerId, base: u32) -> u32 {
        let mut cost = base;
        for p in self.permanents.iter().filter(|p| p.controller == player) {
            if let Some(def) = db.get(&p.card_id) {
                for m in &def.abilities.static_mods {
                    if let StaticModifier::EquipCostReduction { amount, min_cost } = m {
                        cost = cost.saturating_sub(*amount).max(*min_cost);
                    }
                }
            }
        }
        cost
    }

    /// Check whether `player` can pay `cost` (with `chosen_x`) using floating Essence
    /// plus Ready Essence-producing permanents (auto-tap), returning the tap plan if payable.
    pub(crate) fn plan_payment(
        &self,
        db: &CardDatabase,
        player: PlayerId,
        cost: &Cost,
        chosen_x: u32,
        is_spell: bool,
        generic_discount: u32,
    ) -> Option<Vec<(PermanentId, usize, EssenceType)>> {
        self.plan_payment_excluding(
            db,
            player,
            cost,
            chosen_x,
            is_spell.then_some(generic_discount),
            None,
        )
    }

    /// A permanent tapped as an activation cost cannot also tap for Essence.
    fn plan_payment_excluding(
        &self,
        db: &CardDatabase,
        player: PlayerId,
        cost: &Cost,
        chosen_x: u32,
        spell_discount: Option<u32>,
        reserved: Option<PermanentId>,
    ) -> Option<Vec<(PermanentId, usize, EssenceType)>> {
        let mut pool = self.player(player).essence.clone();
        let is_spell = spell_discount.is_some();
        let mut generic_needed = cost
            .generic
            .saturating_sub(spell_discount.unwrap_or_default());
        if cost.has_x {
            generic_needed = generic_needed.checked_add(chosen_x.max(1))?;
        }

        // Gather all Ready permanents that have a free tap Essence ability (0 generic cost, no break).
        let mut sources: Vec<(PermanentId, &[EssenceOption])> = Vec::new();
        for p in self
            .permanents
            .iter()
            .filter(|p| p.controller == player && !p.tapped && Some(p.id) != reserved)
        {
            if p.card_type == CardType::Soldier
                && p.summoning_sick
                && !self.has_keyword(db, p.id, Keyword::Rush)
            {
                continue;
            }
            if let Some(def) = db.get(&p.card_id) {
                for ab in &def.abilities.activated {
                    if ab.cost.tap && ab.cost.generic_essence == 0 && !ab.cost.break_self {
                        if let Some(Effect::AddEssence(opts)) = ab.effects.first() {
                            sources.push((p.id, opts));
                            break;
                        }
                    }
                }
            }
        }

        // Spending a double producer on a colored pip can make the rest
        // unpayable. Never sacrifice more output than the available surplus.
        let output = |opts: &[EssenceOption]| {
            opts.iter()
                .filter(|o| is_spell || !o.spell_only)
                .map(|o| o.add.len())
                .max()
                .unwrap_or(0)
        };
        let available = pool.total(is_spell) as usize
            + sources.iter().map(|(_, opts)| output(opts)).sum::<usize>();
        let mut surplus = available
            .checked_sub(generic_needed as usize)?
            .checked_sub(cost.pips.len())?;

        let mut taps: Vec<(PermanentId, usize, EssenceType)> = Vec::new();
        let mut used_sources: HashSet<PermanentId> = HashSet::new();

        // 1. Pay single-color pips first, then hybrid pips.
        let mut sorted_pips: Vec<&CostPip> = cost.pips.iter().collect();
        sorted_pips.sort_by_key(|p| match p {
            CostPip::Single(_) => 0,
            CostPip::Hybrid(_, _) => 1,
        });

        // Resolve the least flexible requirements first. A dual land may be
        // the only producer of the second color, even if it entered first.
        let matching = |opt: &EssenceOption, pip: &CostPip| {
            if opt.spell_only && !is_spell {
                return None;
            }
            opt.add.iter().find_map(|ch| match *ch {
                EssenceChoice::Fixed(et) => pip.satisfied_by(et).then_some(et),
                EssenceChoice::AnyFaction => Some(match *pip {
                    CostPip::Single(et) | CostPip::Hybrid(et, _) => et,
                }),
            })
        };
        if let [CostPip::Single(a), CostPip::Single(b)] = sorted_pips.as_slice() {
            if a != b {
                sorted_pips.sort_by_key(|pip| {
                    sources
                        .iter()
                        .filter(|(_, opts)| opts.iter().any(|opt| matching(opt, pip).is_some()))
                        .count()
                });
            }
        }

        for (index, &pip) in sorted_pips.iter().enumerate() {
            let paid_from_pool = match *pip {
                CostPip::Single(et) => pool.spend_one(et),
                CostPip::Hybrid(a, b) => pool.spend_one(a) || pool.spend_one(b),
            };
            if paid_from_pool {
                continue;
            }

            // Compare all ready sources, not just the options of the first
            // land. Avoid damage and reserve flexible or double producers.
            let (pid, opt_idx, chosen_et, opt, _, lost) = sources
                .iter()
                .filter(|(pid, _)| !used_sources.contains(pid))
                .flat_map(|&(pid, opts)| {
                    let capacity = output(opts);
                    opts.iter().enumerate().filter_map(move |(i, opt)| {
                        let et = matching(opt, pip)?;
                        let lost = capacity - opt.add.len();
                        (lost <= surplus).then_some((pid, i, et, opt, opts, lost))
                    })
                })
                .min_by_key(|(_, _, _, opt, opts, lost)| {
                    let needed_later = sorted_pips[index + 1..]
                        .iter()
                        .any(|later| opts.iter().any(|o| matching(o, later).is_some()));
                    (opt.self_damage, needed_later, *lost, opts.len())
                })?;
            surplus -= lost;
            used_sources.insert(pid);
            taps.push((pid, opt_idx, chosen_et));
            // Add any extra Essence from this tap (minus the 1 we just spent on the pip)
            let mut spent = false;
            for ch in &opt.add {
                let et = match *ch {
                    EssenceChoice::Fixed(e) => e,
                    EssenceChoice::AnyFaction => chosen_et,
                };
                if !spent && et == chosen_et {
                    spent = true;
                } else {
                    pool.add(et, 1, opt.spell_only);
                }
            }
        }

        // 2. Pay generic Essence from floating pool (spell_only_neutral first if spell, then neutral, then colored).
        let spend_generic_from_pool = |pool: &mut EssencePool, needed: &mut u32, is_spell: bool| {
            if is_spell {
                let take = (*needed).min(pool.spell_only_neutral);
                pool.spell_only_neutral -= take;
                *needed -= take;
            }
            for et in [
                EssenceType::Neutral,
                EssenceType::Verdant,
                EssenceType::Frost,
                EssenceType::Shadow,
                EssenceType::Ember,
                EssenceType::Dawn,
            ] {
                while *needed > 0 && pool.spend_one(et) {
                    *needed -= 1;
                }
            }
        };

        spend_generic_from_pool(&mut pool, &mut generic_needed, is_spell);

        // 3. Auto-tap remaining sources for remaining generic cost (painless first).
        if generic_needed > 0 {
            for allow_pain in [false, true] {
                for &(pid, opts) in &sources {
                    if generic_needed == 0 {
                        break;
                    }
                    if used_sources.contains(&pid) {
                        continue;
                    }
                    // Pick the best usable option (prefer spell_only 2-essence on spells, else painless)
                    let mut best: Option<(usize, &EssenceOption)> = None;
                    for (opt_idx, opt) in opts.iter().enumerate() {
                        if opt.spell_only && !is_spell {
                            continue;
                        }
                        if !allow_pain && opt.self_damage > 0 {
                            continue;
                        }
                        if best.is_none_or(|(_, b)| opt.add.len() > b.add.len()) {
                            best = Some((opt_idx, opt));
                        }
                    }
                    if let Some((opt_idx, opt)) = best {
                        used_sources.insert(pid);
                        let chosen = match opt.add.first().copied() {
                            Some(EssenceChoice::Fixed(et)) => et,
                            _ => EssenceType::Neutral,
                        };
                        taps.push((pid, opt_idx, chosen));
                        for ch in &opt.add {
                            let et = match *ch {
                                EssenceChoice::Fixed(e) => e,
                                EssenceChoice::AnyFaction => chosen,
                            };
                            pool.add(et, 1, opt.spell_only);
                        }
                        spend_generic_from_pool(&mut pool, &mut generic_needed, is_spell);
                    }
                }
            }
        }

        if generic_needed == 0 {
            Some(taps)
        } else {
            None
        }
    }

    /// Execute a validated payment plan (tapping lands and spending from pool).
    #[allow(clippy::too_many_arguments)]
    fn execute_payment(
        &mut self,
        db: &CardDatabase,
        player: PlayerId,
        cost: &Cost,
        chosen_x: u32,
        is_spell: bool,
        generic_discount: u32,
        taps: Vec<(PermanentId, usize, EssenceType)>,
    ) {
        // Tap each planned source and add its Essence
        for (pid, opt_idx, chosen_et) in taps {
            let mut self_dmg = 0;
            let mut to_add: Vec<(EssenceType, bool)> = Vec::new();
            if let Some(p) = self.permanent_mut(pid) {
                p.tapped = true;
                if let Some(def) = db.get(&p.card_id) {
                    if let Some(ab) =
                        def.abilities.activated.iter().find(|a| {
                            a.cost.tap && a.cost.generic_essence == 0 && !a.cost.break_self
                        })
                    {
                        if let Some(Effect::AddEssence(opts)) = ab.effects.first() {
                            if let Some(opt) = opts.get(opt_idx) {
                                self_dmg = opt.self_damage;
                                for ch in &opt.add {
                                    let et = match *ch {
                                        EssenceChoice::Fixed(e) => e,
                                        EssenceChoice::AnyFaction => chosen_et,
                                    };
                                    to_add.push((et, opt.spell_only));
                                }
                            }
                        }
                    }
                }
            }
            self.emit_event(GameEvent::PermanentTapped {
                permanent_id: pid,
                tapped: true,
            });
            for (et, spell_only) in to_add {
                self.player_mut(player).essence.add(et, 1, spell_only);
            }
            if self_dmg > 0 {
                self.deal_damage_to_player(player, self_dmg, None);
            }
        }

        // Spend colored/hybrid pips
        let mut sorted_pips: Vec<&CostPip> = cost.pips.iter().collect();
        sorted_pips.sort_by_key(|p| match p {
            CostPip::Single(_) => 0,
            CostPip::Hybrid(_, _) => 1,
        });
        for pip in sorted_pips {
            match *pip {
                CostPip::Single(et) => {
                    self.player_mut(player).essence.spend_one(et);
                }
                CostPip::Hybrid(a, b) => {
                    if !self.player_mut(player).essence.spend_one(a) {
                        self.player_mut(player).essence.spend_one(b);
                    }
                }
            }
        }

        // Spend generic
        let mut generic_needed = cost.generic.saturating_sub(generic_discount);
        if cost.has_x {
            generic_needed += chosen_x.max(1);
        }
        let pool = &mut self.player_mut(player).essence;
        if is_spell {
            let take = generic_needed.min(pool.spell_only_neutral);
            pool.spell_only_neutral -= take;
            generic_needed -= take;
        }
        for et in [
            EssenceType::Neutral,
            EssenceType::Verdant,
            EssenceType::Frost,
            EssenceType::Shadow,
            EssenceType::Ember,
            EssenceType::Dawn,
        ] {
            while generic_needed > 0 && pool.spend_one(et) {
                generic_needed -= 1;
            }
        }
    }

    // -----------------------------------------------------------------------
    // Validation (Single Authority)
    // -----------------------------------------------------------------------

    /// Validate whether `action` is legal for `self.priority_player` right now.
    pub fn validate_action(&self, db: &CardDatabase, action: &Action) -> Result<(), RuleViolation> {
        if self.is_over() || self.phase == Phase::GameOver {
            return Err(RuleViolation::GameOver);
        }
        let actor = self.priority_player;
        let is_own_build = actor == self.active_player
            && matches!(self.phase, Phase::FirstBuild | Phase::SecondBuild);

        match action {
            Action::Concede => Ok(()),
            Action::UndoManaTap => {
                if self
                    .pending_mana_taps
                    .last()
                    .is_some_and(|u| u.player == actor)
                {
                    Ok(())
                } else {
                    Err(RuleViolation::NothingToUndo)
                }
            }
            Action::AttackWithAll => {
                if self.phase != Phase::BattleDeclareAttackers || actor != self.active_player {
                    return Err(RuleViolation::IllegalTiming(self.phase));
                }
                if !self.stack.is_empty() {
                    return Err(RuleViolation::StackNotEmpty);
                }
                Ok(())
            }
            Action::NoBlocks => {
                if self.phase != Phase::BattleDeclareBlockers
                    || !self.combat.blockers.is_empty()
                    || actor != self.active_player.opponent()
                {
                    return Err(RuleViolation::IllegalTiming(self.phase));
                }
                if !self.stack.is_empty() {
                    return Err(RuleViolation::StackNotEmpty);
                }
                Ok(())
            }

            Action::DiscardCard { hand_index } => {
                if self.phase != Phase::CloseDiscard {
                    return Err(RuleViolation::IllegalTiming(self.phase));
                }
                if *hand_index >= self.player(actor).hand.len() {
                    return Err(RuleViolation::InvalidHandIndex(*hand_index));
                }
                Ok(())
            }

            Action::PassPriority => {
                if self.phase == Phase::CloseDiscard {
                    return Err(RuleViolation::IllegalTiming(self.phase));
                }
                Ok(())
            }

            Action::PlayLand { hand_index } => {
                if !is_own_build {
                    return Err(RuleViolation::IllegalTiming(self.phase));
                }
                if !self.stack.is_empty() {
                    return Err(RuleViolation::StackNotEmpty);
                }
                if self.player(actor).lands_played_this_turn >= 1 {
                    return Err(RuleViolation::LandLimitReached);
                }
                let card_id = self
                    .player(actor)
                    .hand
                    .get(*hand_index)
                    .ok_or(RuleViolation::InvalidHandIndex(*hand_index))?;
                let def = db.get(card_id).ok_or(RuleViolation::WrongCardType)?;
                if def.card_type != CardType::Land {
                    return Err(RuleViolation::WrongCardType);
                }
                Ok(())
            }

            Action::TapForEssence {
                permanent_id,
                option_index,
                ..
            } => {
                if self.phase == Phase::CloseDiscard {
                    return Err(RuleViolation::IllegalTiming(self.phase));
                }
                let perm = self
                    .permanent(*permanent_id)
                    .filter(|p| p.controller == actor)
                    .ok_or(RuleViolation::InvalidPermanent(*permanent_id))?;
                if perm.tapped {
                    return Err(RuleViolation::AlreadyTapped(*permanent_id));
                }
                if perm.card_type == CardType::Soldier
                    && perm.summoning_sick
                    && !self.has_keyword(db, perm.id, Keyword::Rush)
                {
                    return Err(RuleViolation::SummoningSickness(perm.id));
                }
                let def = db
                    .get(&perm.card_id)
                    .ok_or(RuleViolation::InvalidPermanent(*permanent_id))?;
                let ab = def
                    .abilities
                    .activated
                    .iter()
                    .find(|a| a.cost.tap && a.cost.generic_essence == 0 && !a.cost.break_self)
                    .ok_or(RuleViolation::InvalidAbilityIndex(0))?;
                if let Some(Effect::AddEssence(opts)) = ab.effects.first() {
                    if *option_index >= opts.len() {
                        return Err(RuleViolation::InvalidAbilityIndex(*option_index));
                    }
                    Ok(())
                } else {
                    Err(RuleViolation::InvalidAbilityIndex(0))
                }
            }

            Action::PlaySoldier { hand_index, target } => {
                if !is_own_build {
                    return Err(RuleViolation::IllegalTiming(self.phase));
                }
                if !self.stack.is_empty() {
                    return Err(RuleViolation::StackNotEmpty);
                }
                let card_id = self
                    .player(actor)
                    .hand
                    .get(*hand_index)
                    .ok_or(RuleViolation::InvalidHandIndex(*hand_index))?;
                let def = db.get(card_id).ok_or(RuleViolation::WrongCardType)?;
                if def.card_type != CardType::Soldier {
                    return Err(RuleViolation::WrongCardType);
                }
                if def.legendary
                    && self
                        .permanents
                        .iter()
                        .any(|p| p.controller == actor && p.name == def.name)
                {
                    return Err(RuleViolation::DuplicateLegend(def.name.clone()));
                }
                if !self
                    .candidate_targets_for_enters(db, actor, &def.abilities)
                    .contains(target)
                {
                    return Err(RuleViolation::IllegalTarget(
                        "Invalid enters-play target".into(),
                    ));
                }
                if self
                    .plan_payment(db, actor, &def.cost, 0, false, 0)
                    .is_none()
                {
                    return Err(RuleViolation::InsufficientEssence);
                }
                Ok(())
            }

            Action::PlayRelic { hand_index, target } => {
                if !is_own_build {
                    return Err(RuleViolation::IllegalTiming(self.phase));
                }
                if !self.stack.is_empty() {
                    return Err(RuleViolation::StackNotEmpty);
                }
                let card_id = self
                    .player(actor)
                    .hand
                    .get(*hand_index)
                    .ok_or(RuleViolation::InvalidHandIndex(*hand_index))?;
                let def = db.get(card_id).ok_or(RuleViolation::WrongCardType)?;
                if def.card_type != CardType::Relic {
                    return Err(RuleViolation::WrongCardType);
                }
                if def.legendary
                    && self
                        .permanents
                        .iter()
                        .any(|p| p.controller == actor && p.name == def.name)
                {
                    return Err(RuleViolation::DuplicateLegend(def.name.clone()));
                }
                if !self
                    .candidate_targets_for_enters(db, actor, &def.abilities)
                    .contains(target)
                {
                    return Err(RuleViolation::IllegalTarget(
                        "Invalid enters-play target".into(),
                    ));
                }
                if self
                    .plan_payment(db, actor, &def.cost, 0, false, 0)
                    .is_none()
                {
                    return Err(RuleViolation::InsufficientEssence);
                }
                Ok(())
            }

            Action::EquipGear {
                gear_id,
                soldier_id,
            } => {
                if !is_own_build {
                    return Err(RuleViolation::IllegalTiming(self.phase));
                }
                if !self.stack.is_empty() {
                    return Err(RuleViolation::StackNotEmpty);
                }
                let gear = self
                    .permanent(*gear_id)
                    .filter(|p| p.controller == actor)
                    .ok_or(RuleViolation::InvalidPermanent(*gear_id))?;
                let gdef = db
                    .get(&gear.card_id)
                    .ok_or(RuleViolation::IllegalEquip(*gear_id))?;
                if !gdef.is_gear() {
                    return Err(RuleViolation::IllegalEquip(*gear_id));
                }
                let soldier = self
                    .permanent(*soldier_id)
                    .filter(|p| p.controller == actor && p.card_type == CardType::Soldier)
                    .ok_or(RuleViolation::InvalidPermanent(*soldier_id))?;
                if gear.attached_to == Some(soldier.id) {
                    return Err(RuleViolation::IllegalEquip(*gear_id));
                }
                let current_gear_count = self
                    .permanents
                    .iter()
                    .filter(|g| g.attached_to == Some(soldier.id))
                    .count();
                if current_gear_count >= 2 {
                    return Err(RuleViolation::IllegalEquip(*gear_id));
                }
                let equip_cost = self.effective_equip_cost(db, actor, gdef.equip_cost.unwrap_or(0));
                let cost = Cost {
                    generic: equip_cost,
                    pips: vec![],
                    has_x: false,
                };
                if self.plan_payment(db, actor, &cost, 0, false, 0).is_none() {
                    return Err(RuleViolation::InsufficientEssence);
                }
                Ok(())
            }

            Action::CastSpell {
                hand_index,
                chosen_x,
                mode,
                target,
            } => {
                if self.phase == Phase::CloseDiscard {
                    return Err(RuleViolation::IllegalTiming(self.phase));
                }
                let card_id = self
                    .player(actor)
                    .hand
                    .get(*hand_index)
                    .ok_or(RuleViolation::InvalidHandIndex(*hand_index))?;
                let def = db.get(card_id).ok_or(RuleViolation::WrongCardType)?;
                if def.card_type != CardType::Spell {
                    return Err(RuleViolation::WrongCardType);
                }
                // Timing: Deeds only during your own Build phase on an empty stack; Replies anytime!
                if !def.is_reply() {
                    if !is_own_build {
                        return Err(RuleViolation::IllegalTiming(self.phase));
                    }
                    if !self.stack.is_empty() {
                        return Err(RuleViolation::StackNotEmpty);
                    }
                }
                if def.cost.has_x && *chosen_x == 0 {
                    return Err(RuleViolation::InvalidXValue);
                }
                if *mode >= spell_modes(def) {
                    return Err(RuleViolation::IllegalTarget("Invalid spell mode".into()));
                }
                // Validate target against the spell's primary TargetSpec
                if let Some(req_spec) = primary_target_spec(&def.abilities.spell_effects, *mode) {
                    self.validate_target(db, actor, None, &req_spec, target)?;
                }
                let discount = self.player(actor).next_spell_discount;
                if self
                    .plan_payment(db, actor, &def.cost, *chosen_x, true, discount)
                    .is_none()
                {
                    return Err(RuleViolation::InsufficientEssence);
                }
                Ok(())
            }

            Action::ActivateAbility {
                permanent_id,
                ability_index,
                target,
            } => {
                if self.phase == Phase::CloseDiscard {
                    return Err(RuleViolation::IllegalTiming(self.phase));
                }
                let perm = self
                    .permanent(*permanent_id)
                    .filter(|p| p.controller == actor)
                    .ok_or(RuleViolation::InvalidPermanent(*permanent_id))?;
                let def = db
                    .get(&perm.card_id)
                    .ok_or(RuleViolation::InvalidPermanent(*permanent_id))?;
                let ab = def
                    .abilities
                    .activated
                    .get(*ability_index)
                    .ok_or(RuleViolation::InvalidAbilityIndex(*ability_index))?;
                if ab.cost.build_phase_only && (!is_own_build || !self.stack.is_empty()) {
                    return Err(RuleViolation::IllegalTiming(self.phase));
                }
                if ab.cost.require_no_crystals && self.player(actor).crystals > 0 {
                    return Err(RuleViolation::RequiresNoCrystals);
                }
                if ab.cost.tap {
                    if perm.tapped {
                        return Err(RuleViolation::AlreadyTapped(*permanent_id));
                    }
                    if perm.card_type == CardType::Soldier
                        && perm.summoning_sick
                        && !self.has_keyword(db, perm.id, Keyword::Rush)
                    {
                        return Err(RuleViolation::SummoningSickness(perm.id));
                    }
                }
                if let Some(req_spec) = primary_target_spec(&ab.effects, 0) {
                    self.validate_target(db, actor, Some(perm.id), &req_spec, target)?;
                }
                if ab.cost.generic_essence > 0 {
                    let cost = Cost {
                        generic: ab.cost.generic_essence,
                        pips: vec![],
                        has_x: false,
                    };
                    if self
                        .plan_payment_excluding(
                            db,
                            actor,
                            &cost,
                            0,
                            None,
                            ab.cost.tap.then_some(*permanent_id),
                        )
                        .is_none()
                    {
                        return Err(RuleViolation::InsufficientEssence);
                    }
                }
                Ok(())
            }

            Action::ActivateMend { permanent_id } => {
                if self.phase == Phase::CloseDiscard {
                    return Err(RuleViolation::IllegalTiming(self.phase));
                }
                let perm = self
                    .permanent(*permanent_id)
                    .filter(|p| p.controller == actor && p.card_type == CardType::Soldier)
                    .ok_or(RuleViolation::InvalidPermanent(*permanent_id))?;
                let def = db
                    .get(&perm.card_id)
                    .ok_or(RuleViolation::InvalidPermanent(*permanent_id))?;
                let mend_cost = def.abilities.mend.ok_or(RuleViolation::IllegalMend)?;
                if perm.mend_used_this_turn || perm.damage <= 0 {
                    return Err(RuleViolation::IllegalMend);
                }
                let cost = Cost {
                    generic: mend_cost,
                    pips: vec![],
                    has_x: false,
                };
                if self.plan_payment(db, actor, &cost, 0, false, 0).is_none() {
                    return Err(RuleViolation::InsufficientEssence);
                }
                Ok(())
            }

            Action::DeclareAttackers { attackers } => {
                if self.phase != Phase::BattleDeclareAttackers || actor != self.active_player {
                    return Err(RuleViolation::IllegalTiming(self.phase));
                }
                if !self.stack.is_empty() {
                    return Err(RuleViolation::StackNotEmpty);
                }
                let mut seen = HashSet::new();
                for &id in attackers {
                    if !seen.insert(id) {
                        return Err(RuleViolation::DuplicateCombatant);
                    }
                    let perm = self
                        .permanent(id)
                        .filter(|p| p.controller == actor && p.card_type == CardType::Soldier)
                        .ok_or(RuleViolation::InvalidPermanent(id))?;
                    if perm.tapped {
                        return Err(RuleViolation::AlreadyTapped(id));
                    }
                    if perm.summoning_sick && !self.has_keyword(db, id, Keyword::Rush) {
                        return Err(RuleViolation::SummoningSickness(id));
                    }
                    if perm.cant_attack_or_block_turns > 0 {
                        return Err(RuleViolation::CantAttackOrBlock(id));
                    }
                }
                Ok(())
            }

            Action::DeclareBlockers { assignments } => {
                if self.phase != Phase::BattleDeclareBlockers
                    || !self.combat.blockers.is_empty()
                    || actor != self.active_player.opponent()
                {
                    return Err(RuleViolation::IllegalTiming(self.phase));
                }
                if !self.stack.is_empty() {
                    return Err(RuleViolation::StackNotEmpty);
                }
                let mut seen_blockers = HashSet::new();
                for &(blocker_id, attacker_id) in assignments {
                    if !seen_blockers.insert(blocker_id) {
                        return Err(RuleViolation::DuplicateCombatant);
                    }
                    if !self.combat.attackers.contains(&attacker_id) {
                        return Err(RuleViolation::IllegalBlock(format!(
                            "Permanent {} is not attacking",
                            attacker_id
                        )));
                    }
                    let blocker = self
                        .permanent(blocker_id)
                        .filter(|p| p.controller == actor && p.card_type == CardType::Soldier)
                        .ok_or(RuleViolation::InvalidPermanent(blocker_id))?;
                    if blocker.tapped {
                        return Err(RuleViolation::AlreadyTapped(blocker_id));
                    }
                    if blocker.cant_attack_or_block_turns > 0 || blocker.cant_block_this_turn {
                        return Err(RuleViolation::CantAttackOrBlock(blocker_id));
                    }
                    self.validate_block_pair(db, blocker_id, attacker_id)?;
                }
                Ok(())
            }
        }
    }

    /// Enforce all evasion keywords (`Skyborne`, `Lookout`, `Nightveil`, `Nimble`).
    pub fn validate_block_pair(
        &self,
        db: &CardDatabase,
        blocker_id: PermanentId,
        attacker_id: PermanentId,
    ) -> Result<(), RuleViolation> {
        if self.permanent(attacker_id).is_none() {
            return Err(RuleViolation::InvalidPermanent(attacker_id));
        }
        let blocker = self
            .permanent(blocker_id)
            .ok_or(RuleViolation::InvalidPermanent(blocker_id))?;

        // Skyborne: can be blocked only by Skyborne or Lookout
        if self.has_keyword(db, attacker_id, Keyword::Skyborne)
            && !self.has_keyword(db, blocker_id, Keyword::Skyborne)
            && !self.has_keyword(db, blocker_id, Keyword::Lookout)
        {
            return Err(RuleViolation::IllegalBlock(
                "Skyborne attacker can only be blocked by Skyborne or Lookout".into(),
            ));
        }

        // Nightveil: can be blocked only by Shadow soldiers or soldiers with Nightveil
        if self.has_keyword(db, attacker_id, Keyword::Nightveil)
            && !blocker.factions.contains(&Faction::Shadow)
            && !self.has_keyword(db, blocker_id, Keyword::Nightveil)
        {
            return Err(RuleViolation::IllegalBlock(
                "Nightveil attacker can only be blocked by Shadow or Nightveil soldiers".into(),
            ));
        }

        // Nimble: cannot be blocked by soldiers with Attack 3 or more
        if self.has_keyword(db, attacker_id, Keyword::Nimble) {
            let (blk_atk, _) = self.effective_stats(db, blocker_id);
            if blk_atk >= 3 {
                return Err(RuleViolation::IllegalBlock(
                    "Nimble attacker cannot be blocked by a soldier with Attack 3 or more".into(),
                ));
            }
        }

        Ok(())
    }

    fn validate_target(
        &self,
        db: &CardDatabase,
        actor: PlayerId,
        source_id: Option<PermanentId>,
        spec: &TargetSpec,
        choice: &TargetChoice,
    ) -> Result<(), RuleViolation> {
        match spec {
            TargetSpec::None | TargetSpec::Opponent | TargetSpec::TriggeringSoldier => Ok(()),
            TargetSpec::SoldierOrPlayer => match choice {
                TargetChoice::Player(_) => Ok(()),
                TargetChoice::Permanent(pid) => {
                    if self
                        .permanent(*pid)
                        .is_some_and(|p| p.card_type == CardType::Soldier)
                    {
                        Ok(())
                    } else {
                        Err(RuleViolation::IllegalTarget(
                            "Expected soldier or player".into(),
                        ))
                    }
                }
                _ => Err(RuleViolation::IllegalTarget(
                    "Expected soldier or player".into(),
                )),
            },
            TargetSpec::UpToEnemySoldiers(max) | TargetSpec::UpToFriendlySoldiers(max) => {
                let ids = selected_permanents(choice);
                if ids.len() > *max as usize || (ids.is_empty() && *choice != TargetChoice::None) {
                    return Err(RuleViolation::IllegalTarget(
                        "Invalid number of soldier targets".into(),
                    ));
                }
                let want_enemy = matches!(spec, TargetSpec::UpToEnemySoldiers(_));
                for (i, &id) in ids.iter().enumerate() {
                    if ids[..i].contains(&id)
                        || !self.permanent(id).is_some_and(|p| {
                            p.card_type == CardType::Soldier
                                && (p.controller != actor) == want_enemy
                        })
                    {
                        return Err(RuleViolation::IllegalTarget(
                            "Expected distinct legal soldier targets".into(),
                        ));
                    }
                }
                Ok(())
            }
            TargetSpec::DiscardFolkSoldier
            | TargetSpec::DiscardSoldier
            | TargetSpec::DiscardSubtype(_) => {
                // Allow None if discard has no matching card; otherwise validate index if provided
                if let TargetChoice::DiscardIndex(idx) = choice {
                    let Some(cid) = self.player(actor).discard.get(*idx) else {
                        return Err(RuleViolation::IllegalTarget("Invalid discard index".into()));
                    };
                    let Some(def) = db.get(cid) else {
                        return Err(RuleViolation::IllegalTarget("Unknown discard card".into()));
                    };
                    if def.card_type != CardType::Soldier {
                        return Err(RuleViolation::IllegalTarget(
                            "Discard target must be a Soldier".into(),
                        ));
                    }
                }
                Ok(())
            }
            _ => {
                let TargetChoice::Permanent(pid) = choice else {
                    return Err(RuleViolation::IllegalTarget(format!(
                        "Expected a permanent target for {:?}",
                        spec
                    )));
                };
                if self.matches_target_permanent(db, actor, source_id, spec, *pid) {
                    Ok(())
                } else {
                    Err(RuleViolation::IllegalTarget(format!(
                        "Permanent {} does not match {:?}",
                        pid, spec
                    )))
                }
            }
        }
    }

    fn matches_target_permanent(
        &self,
        db: &CardDatabase,
        actor: PlayerId,
        source_id: Option<PermanentId>,
        spec: &TargetSpec,
        pid: PermanentId,
    ) -> bool {
        let Some(p) = self.permanent(pid) else {
            return false;
        };
        let (atk, hp) = self.effective_stats(db, pid);
        let cost = db.get(&p.card_id).map_or(0, |d| d.cost.total(1));
        match spec {
            TargetSpec::AnySoldier => p.card_type == CardType::Soldier,
            TargetSpec::EnemySoldier => p.card_type == CardType::Soldier && p.controller != actor,
            TargetSpec::FriendlySoldier => {
                p.card_type == CardType::Soldier && p.controller == actor
            }
            TargetSpec::OtherFriendlySoldier => {
                p.card_type == CardType::Soldier && p.controller == actor && Some(p.id) != source_id
            }
            TargetSpec::EnemySoldierMaxAttack(max_a) => {
                p.card_type == CardType::Soldier && p.controller != actor && atk <= *max_a as i32
            }
            TargetSpec::SoldierMaxHealth(max_h) => {
                p.card_type == CardType::Soldier && hp <= *max_h as i32
            }
            TargetSpec::SoldierMaxCost(max_c) => p.card_type == CardType::Soldier && cost <= *max_c,
            TargetSpec::SoldierWithoutSkyborne => {
                p.card_type == CardType::Soldier && !self.has_keyword(db, pid, Keyword::Skyborne)
            }
            TargetSpec::SoldierWithoutSkyborneMaxHealth(max_h) => {
                p.card_type == CardType::Soldier
                    && !self.has_keyword(db, pid, Keyword::Skyborne)
                    && hp <= *max_h as i32
            }
            TargetSpec::ShadowSoldier => {
                p.card_type == CardType::Soldier && p.factions.contains(&Faction::Shadow)
            }
            TargetSpec::ShadowSoldierMaxAttack(max_a) => {
                p.card_type == CardType::Soldier
                    && p.factions.contains(&Faction::Shadow)
                    && atk <= *max_a as i32
            }
            TargetSpec::FriendlyShadowSoldier => {
                p.card_type == CardType::Soldier
                    && p.controller == actor
                    && p.factions.contains(&Faction::Shadow)
            }
            TargetSpec::SkyborneSoldier => {
                p.card_type == CardType::Soldier && self.has_keyword(db, pid, Keyword::Skyborne)
            }
            TargetSpec::TappedSoldier => p.card_type == CardType::Soldier && p.tapped,
            TargetSpec::AttackingSoldier => {
                p.card_type == CardType::Soldier && self.is_attacking(pid)
            }
            TargetSpec::AttackingOrBlockingSoldier => {
                p.card_type == CardType::Soldier
                    && (self.is_attacking(pid) || self.is_blocking(pid))
            }
            TargetSpec::FriendlyLand => p.card_type == CardType::Land && p.controller == actor,
            TargetSpec::FriendlySubtypeSoldier(sub) => {
                p.card_type == CardType::Soldier
                    && p.controller == actor
                    && p.subtypes.iter().any(|s| s.eq_ignore_ascii_case(sub))
            }
            TargetSpec::OtherFriendlySubtypeSoldier(sub) => {
                p.card_type == CardType::Soldier
                    && p.controller == actor
                    && Some(p.id) != source_id
                    && p.subtypes.iter().any(|s| s.eq_ignore_ascii_case(sub))
            }
            TargetSpec::FriendlyFactionSoldier(fac) => {
                p.card_type == CardType::Soldier
                    && p.controller == actor
                    && p.factions.contains(fac)
            }
            TargetSpec::Relic => p.card_type == CardType::Relic,
            TargetSpec::NonBasicLand => {
                p.card_type == CardType::Land
                    && db.get(&p.card_id).is_some_and(|d| !d.is_basic_land())
            }
            TargetSpec::ShadowSoldierOrRelic => {
                p.card_type == CardType::Relic
                    || (p.card_type == CardType::Soldier && p.factions.contains(&Faction::Shadow))
            }
            _ => false,
        }
    }

    // -----------------------------------------------------------------------
    // Action Execution
    // -----------------------------------------------------------------------

    /// Validate and apply an `Action` for `self.priority_player`, appending it to `self.log`.
    pub fn apply_action(&mut self, db: &CardDatabase, action: Action) -> Result<(), RuleViolation> {
        self.validate_action(db, &action)?;
        self.player_hits.clear();

        let actor = self.priority_player;
        self.log.push(ActionLogEntry {
            seq: self.log.len() as u64,
            turn: self.turn_number,
            phase: self.phase,
            actor,
            action: action.clone(),
        });

        if !matches!(action, Action::TapForEssence { .. } | Action::UndoManaTap) {
            self.pending_mana_taps.clear();
        }

        let previous_phase = self.phase;
        let previous_time = self.time_of_day;
        let action = match action {
            Action::AttackWithAll => Action::DeclareAttackers {
                attackers: self.legal_attackers(db, actor),
            },
            Action::NoBlocks => Action::DeclareBlockers {
                assignments: vec![],
            },
            other => other,
        };
        match action {
            Action::UndoManaTap => {
                if let Some(undo) = self.pending_mana_taps.pop() {
                    if let Some(p) = self.permanent_mut(undo.permanent_id) {
                        p.tapped = false;
                    }
                    for (et, spell_only) in undo.added {
                        let pool = &mut self.player_mut(undo.player).essence;
                        if spell_only && et == EssenceType::Neutral {
                            pool.spell_only_neutral = pool.spell_only_neutral.saturating_sub(1);
                        } else {
                            pool.spend_one(et);
                        }
                    }
                    if undo.self_damage > 0 {
                        self.change_life(undo.player, undo.self_damage as i32);
                    }
                    self.emit_event(GameEvent::PermanentTapped {
                        permanent_id: undo.permanent_id,
                        tapped: false,
                    });
                }
            }
            Action::AttackWithAll | Action::NoBlocks => unreachable!("expanded above"),
            Action::Concede => {
                self.result = Some(GameResult::Winner(actor.opponent()));
                self.phase = Phase::GameOver;
            }

            Action::DiscardCard { hand_index } => {
                let cid = self.player_mut(actor).hand.remove(hand_index);
                self.discard_card(actor, cid);
                if self.player(actor).hand.len() <= 7 {
                    self.finish_close_and_start_next_turn(db);
                }
            }

            Action::PlayLand { hand_index } => {
                let card_id = self.player_mut(actor).hand.remove(hand_index);
                self.player_mut(actor).lands_played_this_turn += 1;
                let perm_id = self.spawn_permanent(db, actor, &card_id, false);
                self.fire_enters_play_triggers(db, perm_id, &TargetChoice::None);
            }

            Action::TapForEssence {
                permanent_id,
                option_index,
                any_choice,
            } => {
                let mut self_dmg = 0;
                let mut to_add = Vec::new();
                if let Some(p) = self.permanent_mut(permanent_id) {
                    p.tapped = true;
                    if let Some(def) = db.get(&p.card_id) {
                        if let Some(ab) = def.abilities.activated.iter().find(|a| {
                            a.cost.tap && a.cost.generic_essence == 0 && !a.cost.break_self
                        }) {
                            if let Some(Effect::AddEssence(opts)) = ab.effects.first() {
                                if let Some(opt) = opts.get(option_index) {
                                    self_dmg = opt.self_damage;
                                    for ch in &opt.add {
                                        let et = match *ch {
                                            EssenceChoice::Fixed(e) => e,
                                            EssenceChoice::AnyFaction => {
                                                any_choice.unwrap_or(EssenceType::Verdant)
                                            }
                                        };
                                        to_add.push((et, opt.spell_only));
                                    }
                                }
                            }
                        }
                    }
                }
                for &(et, spell_only) in &to_add {
                    self.player_mut(actor).essence.add(et, 1, spell_only);
                }
                if self_dmg > 0 {
                    self.deal_damage_to_player(actor, self_dmg, None);
                }
                self.pending_mana_taps.push(crate::ux::ManaTapUndo {
                    player: actor,
                    permanent_id,
                    added: to_add,
                    self_damage: self_dmg,
                });
                self.emit_event(GameEvent::PermanentTapped {
                    permanent_id,
                    tapped: true,
                });
            }

            Action::PlaySoldier { hand_index, target } => {
                let card_id = self.player_mut(actor).hand.remove(hand_index);
                let def = db.get(&card_id).unwrap();
                let taps = self
                    .plan_payment(db, actor, &def.cost, 0, false, 0)
                    .unwrap();
                self.execute_payment(db, actor, &def.cost, 0, false, 0, taps);
                let perm_id = self.spawn_permanent(db, actor, &card_id, false);
                self.fire_enters_play_triggers(db, perm_id, &target);
                self.fire_faction_enters_triggers(db, actor, &def.factions);
                self.fire_subtype_enters_triggers(db, actor, perm_id, &def.subtypes);
            }

            Action::PlayRelic { hand_index, target } => {
                let card_id = self.player_mut(actor).hand.remove(hand_index);
                let def = db.get(&card_id).unwrap();
                let taps = self
                    .plan_payment(db, actor, &def.cost, 0, false, 0)
                    .unwrap();
                self.execute_payment(db, actor, &def.cost, 0, false, 0, taps);
                let perm_id = self.spawn_permanent(db, actor, &card_id, false);
                self.fire_enters_play_triggers(db, perm_id, &target);
                self.fire_play_relic_triggers(db, actor);
            }

            Action::EquipGear {
                gear_id,
                soldier_id,
            } => {
                let base = self
                    .permanent(gear_id)
                    .and_then(|g| db.get(&g.card_id))
                    .and_then(|d| d.equip_cost)
                    .unwrap_or(0);
                let eff_cost = self.effective_equip_cost(db, actor, base);
                let cost = Cost {
                    generic: eff_cost,
                    pips: vec![],
                    has_x: false,
                };
                let taps = self.plan_payment(db, actor, &cost, 0, false, 0).unwrap();
                self.execute_payment(db, actor, &cost, 0, false, 0, taps);
                if let Some(g) = self.permanent_mut(gear_id) {
                    g.attached_to = Some(soldier_id);
                }
                self.emit_event(GameEvent::GearEquipped {
                    gear_id,
                    target_soldier: soldier_id,
                });
                self.fire_equip_gear_triggers(db, actor, soldier_id);
            }

            Action::CastSpell {
                hand_index,
                chosen_x,
                mode,
                target,
            } => {
                let card_id = self.player_mut(actor).hand.remove(hand_index);
                let def = db.get(&card_id).unwrap();
                let discount = self.player(actor).next_spell_discount;
                let taps = self
                    .plan_payment(db, actor, &def.cost, chosen_x, true, discount)
                    .unwrap();
                self.execute_payment(db, actor, &def.cost, chosen_x, true, discount, taps);
                self.player_mut(actor).next_spell_discount = 0;

                self.emit_event(GameEvent::StackPushed {
                    controller: actor,
                    card_id: card_id.clone(),
                });
                self.stack.push(StackItem {
                    controller: actor,
                    card_id,
                    chosen_x,
                    mode,
                    target,
                });

                // Per spec: response windows follow LIFO and auto-pass when opponent has no legal response.
                let opp = actor.opponent();
                if self.player_has_legal_reply(db, opp) {
                    self.priority_player = opp;
                } else {
                    self.resolve_top_of_stack(db);
                }
            }

            Action::ActivateAbility {
                permanent_id,
                ability_index,
                target,
            } => {
                let (def, cost, effects) = {
                    let p = self.permanent(permanent_id).unwrap();
                    let def = db.get(&p.card_id).unwrap();
                    let ab = &def.abilities.activated[ability_index];
                    (def, ab.cost.clone(), ab.effects.clone())
                };
                if cost.generic_essence > 0 {
                    let c = Cost {
                        generic: cost.generic_essence,
                        pips: vec![],
                        has_x: false,
                    };
                    let taps = self
                        .plan_payment_excluding(
                            db,
                            actor,
                            &c,
                            0,
                            None,
                            cost.tap.then_some(permanent_id),
                        )
                        .unwrap();
                    self.execute_payment(db, actor, &c, 0, false, 0, taps);
                }
                if cost.tap {
                    if let Some(p) = self.permanent_mut(permanent_id) {
                        p.tapped = true;
                    }
                }
                if cost.break_self {
                    self.destroy_permanent(db, permanent_id, false);
                }
                let source = if cost.break_self {
                    EffectSource::Removed(permanent_id, def)
                } else {
                    EffectSource::Permanent(permanent_id)
                };
                for eff in &effects {
                    self.execute_effect(db, actor, source, eff, &target);
                }
            }

            Action::ActivateMend { permanent_id } => {
                let mend_cost = self
                    .permanent(permanent_id)
                    .and_then(|p| db.get(&p.card_id))
                    .and_then(|d| d.abilities.mend)
                    .unwrap();
                let c = Cost {
                    generic: mend_cost,
                    pips: vec![],
                    has_x: false,
                };
                let taps = self.plan_payment(db, actor, &c, 0, false, 0).unwrap();
                self.execute_payment(db, actor, &c, 0, false, 0, taps);
                if let Some(p) = self.permanent_mut(permanent_id) {
                    p.damage = 0;
                    p.mend_used_this_turn = true;
                }
            }

            Action::DeclareAttackers { attackers } => {
                self.combat.attackers = attackers.clone();
                if !attackers.is_empty() {
                    self.emit_event(GameEvent::CombatDeclared {
                        attackers: attackers.clone(),
                        blockers: vec![],
                    });
                }
                for &aid in &attackers {
                    if !self.has_keyword(db, aid, Keyword::Bulwark) {
                        if let Some(p) = self.permanent_mut(aid) {
                            p.tapped = true;
                        }
                    }
                }
                // Fire attack triggers
                self.fire_attack_triggers(db, actor, &attackers);
                self.cleanup_state_based(db);

                if self.combat.attackers.is_empty() {
                    self.combat = CombatState::default();
                    self.phase = Phase::SecondBuild;
                    self.priority_player = self.active_player;
                } else {
                    self.phase = Phase::BattleDeclareBlockers;
                    // Attack-targeting Replies first become legal once attackers are declared.
                    if !self.player_has_legal_reply(db, actor) {
                        self.priority_player = actor.opponent();
                    }
                }
            }

            Action::DeclareBlockers { assignments } => {
                self.combat.blockers = assignments.clone();
                if !assignments.is_empty() {
                    self.emit_event(GameEvent::CombatDeclared {
                        attackers: self.combat.attackers.clone(),
                        blockers: assignments.clone(),
                    });
                }

                // Fire Duelist (+1/+1 until end of turn), SelfBlocks (freeze), and BearerBlocksOrBlocked!
                let mut blocked_attackers = HashSet::new();
                for &(bid, aid) in &assignments {
                    blocked_attackers.insert(aid);
                    if self.has_keyword(db, bid, Keyword::Duelist) {
                        if let Some(p) = self.permanent_mut(bid) {
                            p.temp_attack += 1;
                            p.temp_health += 1;
                        }
                    }
                    self.fire_block_triggers(db, bid, aid);
                }
                // Resolve in declaration order, never randomized HashSet iteration order.
                for aid in self.combat.attackers.clone() {
                    if !blocked_attackers.contains(&aid) {
                        continue;
                    }
                    if self.has_keyword(db, aid, Keyword::Duelist) {
                        if let Some(p) = self.permanent_mut(aid) {
                            p.temp_attack += 1;
                            p.temp_health += 1;
                        }
                    }
                    self.fire_bearer_combat_triggers(db, aid);
                }

                self.cleanup_state_based(db);
                // When blockers change the available targets, offer a final response before damage.
                if !assignments.is_empty() && self.player_has_legal_reply(db, self.active_player) {
                    self.priority_player = self.active_player;
                } else if assignments.is_empty() || !self.player_has_legal_reply(db, actor) {
                    self.finish_combat(db);
                }
            }

            Action::PassPriority => {
                self.emit_event(GameEvent::PriorityPassed { player: actor });
                if !self.stack.is_empty() {
                    self.resolve_top_of_stack(db);
                } else {
                    match self.phase {
                        Phase::FirstBuild => {
                            self.player_mut(self.active_player).essence.clear();
                            if self.has_any_legal_attacker(db, self.active_player) {
                                self.phase = Phase::BattleDeclareAttackers;
                                self.priority_player = self.active_player;
                            } else {
                                self.phase = Phase::SecondBuild;
                                self.priority_player = self.active_player;
                            }
                        }
                        Phase::BattleDeclareAttackers => {
                            self.combat = CombatState::default();
                            self.phase = Phase::SecondBuild;
                            self.priority_player = self.active_player;
                        }
                        Phase::BattleDeclareBlockers => {
                            if actor == self.active_player
                                && (self.combat.blockers.is_empty()
                                    || self.player_has_legal_reply(db, actor.opponent()))
                            {
                                self.priority_player = actor.opponent();
                            } else {
                                // Defending player passes with no assignment = no blocks.
                                self.finish_combat(db);
                            }
                        }
                        Phase::SecondBuild => {
                            self.enter_close_phase(db);
                        }
                        Phase::CloseDiscard | Phase::GameOver => {}
                    }
                }
            }
        }

        self.cleanup_state_based(db);
        self.check_win_conditions();
        if self.time_of_day != previous_time {
            self.emit_event(GameEvent::TimeOfDayChanged {
                time_of_day: self.time_of_day,
            });
        }
        if self.phase != previous_phase {
            self.emit_event(GameEvent::PhaseChanged {
                phase: self.phase,
                active_player: self.active_player,
            });
        }
        if let Some(result) = self.result {
            self.emit_event(GameEvent::MatchEnded {
                winner: match result {
                    GameResult::Winner(id) => Some(id),
                    GameResult::Draw => None,
                },
            });
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Combat Resolution (Two-Step: Vanguard/Twinblow first, then standard/Twinblow)
    // -----------------------------------------------------------------------

    fn finish_combat(&mut self, db: &CardDatabase) {
        self.resolve_combat_damage(db);
        self.combat = CombatState::default();
        if !self.is_over() {
            self.phase = Phase::SecondBuild;
            self.priority_player = self.active_player;
        }
    }

    fn resolve_combat_damage(&mut self, db: &CardDatabase) {
        let attacker_player = self.active_player;
        let defender_player = attacker_player.opponent();

        for step in [1u8, 2u8] {
            let attackers = self.combat.attackers.clone();
            for aid in attackers {
                let Some(att_perm) = self.permanent(aid) else {
                    continue;
                };
                let is_vanguard = self.has_keyword(db, aid, Keyword::Vanguard);
                let is_twinblow = self.has_keyword(db, aid, Keyword::Twinblow);
                let strikes_now = if step == 1 {
                    is_vanguard || is_twinblow
                } else {
                    !is_vanguard || is_twinblow
                };

                // Blockers assigned to this attacker
                let my_blockers: Vec<PermanentId> = self
                    .combat
                    .blockers
                    .iter()
                    .filter(|(_, a)| *a == aid)
                    .map(|(b, _)| *b)
                    .filter(|b| self.permanent(*b).is_some())
                    .collect();

                if strikes_now && !att_perm.combat_damage_prevented {
                    let (mut remaining_atk, _) = self.effective_stats(db, aid);
                    let has_siphon = self.has_keyword(db, aid, Keyword::Siphon);
                    let has_overwhelm = self.has_keyword(db, aid, Keyword::Overwhelm);
                    let damage = DamageSource {
                        player: attacker_player,
                        card: db.get(&att_perm.card_id),
                        is_combat: true,
                        shadow: att_perm.factions.contains(&Faction::Shadow),
                    };
                    let mut total_dealt = 0i32;

                    // A blocked attacker remains blocked even if all its blockers died in
                    // the first strike step. Only Overwhelm can carry damage past them.
                    let was_blocked = self
                        .combat
                        .blockers
                        .iter()
                        .any(|&(_, attacker)| attacker == aid);
                    for (index, &bid) in my_blockers.iter().enumerate() {
                        if remaining_atk <= 0 {
                            break;
                        }
                        let (_, bhp) = self.effective_stats(db, bid);
                        let cur_dmg = self.permanent(bid).map_or(0, |p| p.damage);
                        let lethal = (bhp - cur_dmg).max(0);
                        // Assign lethal in order. The last blocker takes any excess
                        // unless Overwhelm sends it to the defending player.
                        let assign = if has_overwhelm || index + 1 < my_blockers.len() {
                            remaining_atk.min(lethal)
                        } else {
                            remaining_atk
                        };
                        if assign > 0 {
                            total_dealt +=
                                self.deal_damage_to_soldier(db, bid, assign as u32, damage) as i32;
                            remaining_atk -= assign;
                        }
                    }
                    if (!was_blocked || has_overwhelm) && remaining_atk > 0 {
                        let dealt = self.deal_damage_to_player(
                            defender_player,
                            remaining_atk as u32,
                            Some(damage),
                        );
                        total_dealt += dealt as i32;
                        if dealt > 0 {
                            if let Some(p) = self.permanent(aid) {
                                self.player_hits.push(PlayerHit {
                                    source: aid,
                                    card_id: p.card_id.clone(),
                                    name: p.name.clone(),
                                    defender: defender_player,
                                    amount: dealt,
                                });
                            }
                            self.fire_combat_damage_to_player_triggers(db, aid);
                        }
                    }

                    if has_siphon && total_dealt > 0 {
                        self.change_life(attacker_player, total_dealt);
                    }
                }

                // Blockers strike back in this step
                for &bid in &my_blockers {
                    let Some(blocker) = self.permanent(bid) else {
                        continue;
                    };
                    if blocker.combat_damage_prevented || self.permanent(aid).is_none() {
                        continue;
                    }
                    let b_van = self.has_keyword(db, bid, Keyword::Vanguard);
                    let b_twin = self.has_keyword(db, bid, Keyword::Twinblow);
                    let b_strikes = if step == 1 {
                        b_van || b_twin
                    } else {
                        !b_van || b_twin
                    };
                    if b_strikes {
                        let (batk, _) = self.effective_stats(db, bid);
                        let b_siphon = self.has_keyword(db, bid, Keyword::Siphon);
                        let damage = DamageSource {
                            player: defender_player,
                            card: db.get(&blocker.card_id),
                            is_combat: true,
                            shadow: blocker.factions.contains(&Faction::Shadow),
                        };
                        if batk > 0 {
                            let dealt = self.deal_damage_to_soldier(db, aid, batk as u32, damage);
                            if b_siphon && dealt > 0 {
                                self.change_life(defender_player, dealt as i32);
                            }
                        }
                    }
                }
            }

            // Remove lethal soldiers after Step 1 so they cannot strike in Step 2!
            self.cleanup_state_based(db);
            self.check_win_conditions();
            if self.is_over() {
                return;
            }
        }
    }

    // -----------------------------------------------------------------------
    // Turn Lifecycle (Close -> Ready -> Draw -> FirstBuild)
    // -----------------------------------------------------------------------

    fn enter_close_phase(&mut self, db: &CardDatabase) {
        let active = self.active_player;

        // Round 15+ stall-breaker fatigue: 1 damage on round 15, 2 on round 16, etc.
        if self.round >= 15 {
            let fatigue = self.round - 14;
            self.change_life(active, -(fatigue as i32));
            self.check_win_conditions();
            if self.is_over() {
                return;
            }
        }

        if self.player(active).hand.len() > 7 {
            self.phase = Phase::CloseDiscard;
            self.priority_player = active;
        } else {
            self.finish_close_and_start_next_turn(db);
        }
    }

    fn finish_close_and_start_next_turn(&mut self, db: &CardDatabase) {
        // Clear damage, temporary effects, and floating Essence
        for p in &mut self.permanents {
            p.damage = 0;
            p.temp_attack = 0;
            p.temp_health = 0;
            p.temp_keywords.clear();
            p.combat_damage_prevented = false;
            p.cant_block_this_turn = false;
            p.mend_used_this_turn = false;
            p.opt_trigger_used = false;
            if p.cant_attack_or_block_turns > 0 {
                p.cant_attack_or_block_turns -= 1;
            }
        }
        for pl in &mut self.players {
            pl.essence.clear();
            pl.lands_played_this_turn = 0;
            pl.next_spell_discount = 0;
            pl.prevent_next_damage = 0;
            pl.prevent_all_friendly_combat_damage = false;
            pl.relic_played_this_turn = false;
            pl.prevent_all_player_damage_this_turn = false;
            pl.stored_crystal_bonus_used = false;
        }
        self.night_forced_until_eot = false;

        // Advance turn & active player
        self.active_player = self.active_player.opponent();
        self.priority_player = self.active_player;
        self.turn_number += 1;
        if self.turn_number % 2 == 1 {
            self.round += 1;
        }

        let active = self.active_player;

        self.emit_event(GameEvent::TurnStarted {
            turn_number: self.turn_number,
            round: self.round,
            active_player: active,
        });

        // 1. Ready phase: ready active player's permanents (unless frozen)
        for p in self
            .permanents
            .iter_mut()
            .filter(|p| p.controller == active)
        {
            p.summoning_sick = false;
            if p.skip_next_ready {
                p.skip_next_ready = false;
            } else {
                p.tapped = false;
            }
        }

        // Day/Night check: Night if active player controls at least one Shadow Lands, else Day
        let controls_shadow_land = self.permanents.iter().any(|p| {
            p.controller == active && p.card_type == CardType::Land && p.name == "Shadow Lands"
        });
        self.time_of_day = if controls_shadow_land {
            TimeOfDay::Night
        } else {
            TimeOfDay::Day
        };

        // Start-of-turn triggers
        self.fire_start_of_turn_triggers(db, active);
        self.cleanup_state_based(db);
        self.check_win_conditions();
        if self.is_over() {
            return;
        }

        // 2. Draw phase: draw 1 card (lose if deck is empty)
        if !self.draw_card_unchecked(active) {
            self.result = Some(GameResult::Winner(active.opponent()));
            self.phase = Phase::GameOver;
            return;
        }

        // 3. First Build
        self.phase = Phase::FirstBuild;
        self.priority_player = active;
    }

    // -----------------------------------------------------------------------
    // Stack Resolution & Effect Execution
    // -----------------------------------------------------------------------

    fn player_has_legal_reply(&self, db: &CardDatabase, player: PlayerId) -> bool {
        let discount = self.player(player).next_spell_discount;
        for cid in &self.player(player).hand {
            if let Some(def) = db.get(cid) {
                if def.is_reply()
                    && self
                        .plan_payment(db, player, &def.cost, 1, true, discount)
                        .is_some()
                    && (0..spell_modes(def)).any(|mode| {
                        !self
                            .candidate_targets_for_spell(db, player, def, mode)
                            .is_empty()
                    })
                {
                    return true;
                }
            }
        }
        false
    }

    fn resolve_top_of_stack(&mut self, db: &CardDatabase) {
        let Some(item) = self.stack.pop() else {
            return;
        };
        if let Some(def) = db.get(&item.card_id) {
            let effects = def.abilities.spell_effects.clone();
            let has_amp = effects
                .iter()
                .any(|e| matches!(e, Effect::Amplified(_) | Effect::AmplifiedDamageOverride(_)));
            let amplified = if has_amp && self.player(item.controller).crystals > 0 {
                self.player_mut(item.controller).crystals -= 1;
                self.emit_event(GameEvent::CrystalSpent {
                    player: item.controller,
                    amount: 1,
                    new_total: self.player(item.controller).crystals,
                });
                self.emit_event(GameEvent::SpellAmplified {
                    player: item.controller,
                    card_id: item.card_id.clone(),
                });
                self.fire_play_amplified_triggers(db, item.controller);
                true
            } else {
                false
            };
            let amp_dmg_override = if amplified {
                effects.iter().find_map(|e| {
                    if let Effect::AmplifiedDamageOverride(n) = e {
                        Some(*n)
                    } else {
                        None
                    }
                })
            } else {
                None
            };
            for eff in &effects {
                match eff {
                    Effect::Amplified(inner) => {
                        if amplified {
                            self.execute_effect(
                                db,
                                item.controller,
                                EffectSource::Spell(&item),
                                inner,
                                &item.target,
                            );
                        }
                    }
                    Effect::AmplifiedDamageOverride(_) => {}
                    Effect::DealDamage {
                        target,
                        if_shadow_instead,
                        also_damage_controller,
                        ..
                    } if amp_dmg_override.is_some() => {
                        let overridden = Effect::DealDamage {
                            amount: ValueExpr::Fixed(amp_dmg_override.unwrap()),
                            target: target.clone(),
                            if_shadow_instead: *if_shadow_instead,
                            also_damage_controller: *also_damage_controller,
                        };
                        self.execute_effect(
                            db,
                            item.controller,
                            EffectSource::Spell(&item),
                            &overridden,
                            &item.target,
                        );
                    }
                    _ => {
                        self.execute_effect(
                            db,
                            item.controller,
                            EffectSource::Spell(&item),
                            eff,
                            &item.target,
                        );
                    }
                }
            }
            self.emit_event(GameEvent::StackResolved {
                controller: item.controller,
                card_id: item.card_id.clone(),
            });
        }
        self.player_mut(item.controller).discard.push(item.card_id);
        self.cleanup_state_based(db);
        self.check_win_conditions();
        if !self.is_over() {
            // Return priority to the appropriate player for the current phase
            self.priority_player = if self.phase == Phase::BattleDeclareBlockers {
                self.active_player.opponent()
            } else {
                self.active_player
            };
        }
    }

    fn execute_effect(
        &mut self,
        db: &CardDatabase,
        controller: PlayerId,
        source: EffectSource<'_>,
        effect: &Effect,
        target: &TargetChoice,
    ) {
        let (source_id, card, chosen_x, mode) = match source {
            EffectSource::Permanent(id) => (
                Some(id),
                self.permanent(id).and_then(|p| db.get(&p.card_id)),
                0,
                0,
            ),
            EffectSource::Removed(id, def) => (Some(id), Some(def), 0, 0),
            EffectSource::Spell(item) => (None, db.get(&item.card_id), item.chosen_x, item.mode),
        };
        let damage = DamageSource {
            player: controller,
            card,
            is_combat: false,
            shadow: card.is_some_and(|d| d.factions.contains(&Faction::Shadow)),
        };
        let opp = controller.opponent();
        match effect {
            Effect::GainLife(n) => {
                self.change_life(controller, *n as i32);
            }
            Effect::LoseLife(n) => {
                self.change_life(controller, -(*n as i32));
            }
            Effect::OpponentLoseLife(n) | Effect::EachOpponentLoseLife(n) => {
                self.change_life(opp, -(*n as i32));
            }
            Effect::SetNightUntilEndOfTurn => {
                self.time_of_day = TimeOfDay::Night;
                self.night_forced_until_eot = true;
            }
            Effect::DrawCards(n) => {
                for _ in 0..*n {
                    if !self.draw_card_unchecked(controller) {
                        self.result = Some(GameResult::Winner(opp));
                        self.phase = Phase::GameOver;
                        return;
                    }
                }
            }
            Effect::DiscardCards {
                target_opponent,
                count,
            } => {
                let who = if *target_opponent { opp } else { controller };
                for _ in 0..*count {
                    if !self.player(who).hand.is_empty() {
                        // Discard the highest-cost card if opponent, or lowest-value card if self
                        let idx = self.player(who).hand.len() - 1;
                        let cid = self.player_mut(who).hand.remove(idx);
                        self.discard_card(who, cid);
                    }
                }
            }
            Effect::Scry {
                count,
                to_hand,
                keep_on_top,
            } => {
                let deck = &mut self.player_mut(controller).deck;
                let take = (*count as usize).min(deck.len());
                let mut seen: Vec<String> = (0..take).filter_map(|_| deck.pop()).collect();
                if *to_hand > 0 && !seen.is_empty() {
                    // Pick the first non-land if we already have >= 4 lands, else first card
                    let land_count = self
                        .permanents
                        .iter()
                        .filter(|p| p.controller == controller && p.card_type == CardType::Land)
                        .count();
                    let pick_idx = seen
                        .iter()
                        .position(|cid| {
                            let is_land =
                                db.get(cid).is_some_and(|d| d.card_type == CardType::Land);
                            if land_count < 4 {
                                is_land
                            } else {
                                !is_land
                            }
                        })
                        .unwrap_or(0);
                    let chosen = seen.remove(pick_idx);
                    self.player_mut(controller).hand.push(chosen);
                }
                if *keep_on_top {
                    for c in seen.into_iter().rev() {
                        self.player_mut(controller).deck.push(c);
                    }
                } else {
                    for c in seen {
                        self.player_mut(controller).deck.insert(0, c);
                    }
                }
            }
            Effect::SearchBasicLand {
                count,
                to_play_tapped,
            } => {
                let mut found = Vec::new();
                for _ in 0..*count {
                    if let Some(pos) = self
                        .player(controller)
                        .deck
                        .iter()
                        .position(|cid| db.get(cid).is_some_and(|d| d.is_basic_land()))
                    {
                        found.push(self.player_mut(controller).deck.remove(pos));
                    }
                }
                let mut rng = self.rng.clone();
                rng.shuffle(&mut self.player_mut(controller).deck);
                self.rng = rng;
                self.emit_event(GameEvent::DeckShuffled { player: controller });
                for cid in found {
                    if *to_play_tapped {
                        self.spawn_permanent(db, controller, &cid, true);
                    } else {
                        self.player_mut(controller).hand.push(cid);
                    }
                }
            }
            Effect::CreateTokens {
                count,
                attack,
                health,
                faction,
                subtypes,
                keywords,
                tapped,
            } => {
                for _ in 0..*count {
                    let id = self.next_permanent_id;
                    self.next_permanent_id += 1;
                    let token_name = format!("{:?} Token", faction);
                    self.emit_event(GameEvent::TokenCreated {
                        player: controller,
                        token_name: token_name.clone(),
                        permanent_id: id,
                    });
                    self.permanents.push(Permanent {
                        id,
                        card_id: String::new(),
                        name: token_name,
                        owner: controller,
                        controller,
                        card_type: CardType::Soldier,
                        factions: vec![*faction],
                        subtypes: subtypes.clone(),
                        is_token: true,
                        legendary: false,
                        base_attack: *attack,
                        base_health: *health,
                        keywords: keywords.clone(),
                        damage: 0,
                        tapped: *tapped,
                        summoning_sick: true,
                        skip_next_ready: false,
                        cant_attack_or_block_turns: 0,
                        cant_block_this_turn: false,
                        temp_attack: 0,
                        temp_health: 0,
                        temp_keywords: vec![],
                        combat_damage_prevented: false,
                        attached_to: None,
                        set_aside_card: None,
                        mend_used_this_turn: false,
                        opt_trigger_used: false,
                        survival_used: false,
                    });
                }
            }
            Effect::DealDamage {
                amount,
                target: spec,
                if_shadow_instead,
                also_damage_controller,
            } => {
                let base_dmg = amount.eval(chosen_x);
                if *spec == TargetSpec::Opponent {
                    self.deal_damage_to_player(opp, base_dmg, Some(damage));
                    return;
                }
                match target {
                    TargetChoice::Player(pid) => {
                        self.deal_damage_to_player(*pid, base_dmg, Some(damage));
                    }
                    TargetChoice::Permanent(pid) => {
                        let is_shadow_target = self
                            .permanent(*pid)
                            .is_some_and(|p| p.factions.contains(&Faction::Shadow));
                        let target_ctrl = self.permanent(*pid).map(|p| p.controller);
                        let dmg = if is_shadow_target {
                            if_shadow_instead.unwrap_or(base_dmg)
                        } else {
                            base_dmg
                        };
                        self.deal_damage_to_soldier(db, *pid, dmg, damage);
                        if *also_damage_controller > 0 {
                            if let Some(tc) = target_ctrl {
                                self.deal_damage_to_player(
                                    tc,
                                    *also_damage_controller,
                                    Some(damage),
                                );
                            }
                        }
                    }
                    _ => {}
                }
            }
            Effect::DealDamageToTargetAndShadow {
                primary,
                secondary_shadow,
            } => {
                if let TargetChoice::Permanent(pid) = target {
                    self.deal_damage_to_soldier(db, *pid, *primary, damage);
                    // Also hit another Shadow soldier if one exists
                    let other_shadow = self
                        .permanents
                        .iter()
                        .find(|p| {
                            p.id != *pid
                                && p.card_type == CardType::Soldier
                                && p.factions.contains(&Faction::Shadow)
                        })
                        .map(|p| p.id);
                    if let Some(sid) = other_shadow {
                        self.deal_damage_to_soldier(db, sid, *secondary_shadow, damage);
                    }
                }
            }
            Effect::DealDamageToAll {
                amount,
                filter,
                include_players,
            } => {
                let dmg = amount.eval(chosen_x);
                let src = source_id.unwrap_or(0);
                let targets: Vec<PermanentId> = self
                    .permanents
                    .iter()
                    .filter(|p| self.matches_soldier_filter(db, p, src, controller, filter))
                    .map(|p| p.id)
                    .collect();
                for pid in targets {
                    self.deal_damage_to_soldier(db, pid, dmg, damage);
                }
                if *include_players {
                    self.deal_damage_to_player(PlayerId::P0, dmg, Some(damage));
                    self.deal_damage_to_player(PlayerId::P1, dmg, Some(damage));
                }
            }
            Effect::BuffTarget {
                atk,
                hp,
                keyword,
                alt_if_subtype,
                ..
            } => {
                for pid in selected_permanents(target) {
                    if let Some(p) = self.permanent_mut(pid) {
                        let (da, dh) = if let Some((sub, aa, ah)) = alt_if_subtype {
                            if p.subtypes.iter().any(|s| s.eq_ignore_ascii_case(sub)) {
                                (*aa, *ah)
                            } else {
                                (*atk, *hp)
                            }
                        } else {
                            (*atk, *hp)
                        };
                        p.temp_attack += da;
                        p.temp_health += dh;
                        if let Some(kw) = keyword {
                            p.temp_keywords.push(*kw);
                        }
                    }
                }
            }
            Effect::BuffAll {
                filter,
                atk,
                hp,
                keyword,
            } => {
                let src = source_id.unwrap_or(0);
                let ids: Vec<PermanentId> = self
                    .permanents
                    .iter()
                    .filter(|p| self.matches_soldier_filter(db, p, src, controller, filter))
                    .map(|p| p.id)
                    .collect();
                for pid in ids {
                    if let Some(p) = self.permanent_mut(pid) {
                        p.temp_attack += *atk;
                        p.temp_health += *hp;
                        if let Some(kw) = keyword {
                            p.temp_keywords.push(*kw);
                        }
                    }
                }
            }
            Effect::DebuffAllEnemies { atk, hp } => {
                for p in self
                    .permanents
                    .iter_mut()
                    .filter(|p| p.controller != controller && p.card_type == CardType::Soldier)
                {
                    p.temp_attack += *atk;
                    p.temp_health += *hp;
                }
            }
            Effect::Destroy { .. } => {
                if let TargetChoice::Permanent(pid) = target {
                    self.destroy_permanent(db, *pid, true);
                }
            }
            Effect::ChooseOne { options } => {
                if let Some(chosen) = options.get(mode).or_else(|| options.first()) {
                    for sub in chosen {
                        self.execute_effect(db, controller, source, sub, target);
                    }
                }
            }
            Effect::ReturnToHand { .. } => {
                for pid in selected_permanents(target) {
                    if let Some(pos) = self.permanents.iter().position(|p| p.id == pid) {
                        let perm = self.permanents.remove(pos);
                        self.detach_gear_from(perm.id);
                        if !perm.is_token {
                            self.emit_event(GameEvent::CardMoved {
                                player: perm.owner,
                                card_id: perm.card_id.clone(),
                                from: Zone::Battlefield,
                                to: Zone::Hand,
                                permanent_id: Some(perm.id),
                            });
                            self.player_mut(perm.owner).hand.push(perm.card_id);
                        }
                    }
                }
            }
            Effect::SetAsideUntilLeaves { return_tapped, .. } => {
                if let (Some(ward_id), TargetChoice::Permanent(tid)) = (source_id, target) {
                    if let Some(pos) = self.permanents.iter().position(|p| p.id == *tid) {
                        let removed = self.permanents.remove(pos);
                        self.detach_gear_from(removed.id);
                        if !removed.is_token {
                            if let Some(ward) = self.permanent_mut(ward_id) {
                                ward.set_aside_card =
                                    Some((removed.card_id.clone(), removed.owner, *return_tapped));
                                self.emit_event(GameEvent::CardMoved {
                                    player: removed.owner,
                                    card_id: removed.card_id,
                                    from: Zone::Battlefield,
                                    to: Zone::SetAside,
                                    permanent_id: Some(removed.id),
                                });
                            }
                        }
                    }
                }
            }
            Effect::TapTarget { freeze, .. } => {
                for pid in selected_permanents(target) {
                    if let Some(p) = self.permanent_mut(pid) {
                        p.tapped = true;
                        if *freeze {
                            p.skip_next_ready = true;
                        }
                    }
                }
            }
            Effect::FreezeTarget(_) => {
                for pid in selected_permanents(target) {
                    if let Some(p) = self.permanent_mut(pid) {
                        p.skip_next_ready = true;
                    }
                }
            }
            Effect::PreventAttackOrBlock { .. } => {
                if let TargetChoice::Permanent(pid) = target {
                    if let Some(p) = self.permanent_mut(*pid) {
                        p.cant_attack_or_block_turns = 2;
                    }
                }
            }
            Effect::PreventCombatDamageFromTarget { .. } => {
                if let TargetChoice::Permanent(pid) = target {
                    if let Some(p) = self.permanent_mut(*pid) {
                        p.combat_damage_prevented = true;
                    }
                }
            }
            Effect::PreventNextDamage(n) => {
                self.player_mut(controller).prevent_next_damage += *n;
            }
            Effect::PreventAllFriendlyCombatDamage => {
                self.player_mut(controller)
                    .prevent_all_friendly_combat_damage = true;
            }
            Effect::ReadyTarget { .. } => {
                if let TargetChoice::Permanent(pid) = target {
                    if let Some(p) = self.permanent_mut(*pid) {
                        p.tapped = false;
                    }
                }
            }
            Effect::ReadyAllFriendlySoldiers => {
                for p in self
                    .permanents
                    .iter_mut()
                    .filter(|p| p.controller == controller && p.card_type == CardType::Soldier)
                {
                    p.tapped = false;
                }
            }
            Effect::ReturnFromDiscard {
                target: spec,
                max_count,
            } => {
                for _ in 0..*max_count {
                    let pos = self.player(controller).discard.iter().position(|cid| {
                        db.get(cid).is_some_and(|d| {
                            d.card_type == CardType::Soldier
                                && match spec {
                                    TargetSpec::DiscardFolkSoldier => d.rarity == Rarity::Folk,
                                    TargetSpec::DiscardSubtype(sub) => d.has_subtype(sub),
                                    _ => true,
                                }
                        })
                    });
                    if let Some(i) = pos {
                        let cid = self.player_mut(controller).discard.remove(i);
                        self.player_mut(controller).hand.push(cid);
                    }
                }
            }
            Effect::AddEssence(opts) => {
                if let Some(opt) = opts.first() {
                    for ch in &opt.add {
                        let et = match *ch {
                            EssenceChoice::Fixed(e) => e,
                            EssenceChoice::AnyFaction => EssenceType::Verdant,
                        };
                        self.player_mut(controller)
                            .essence
                            .add(et, 1, opt.spell_only);
                    }
                    if opt.self_damage > 0 {
                        self.deal_damage_to_player(controller, opt.self_damage, None);
                    }
                }
            }
            Effect::NextSpellDiscount(n) => {
                self.player_mut(controller).next_spell_discount += *n;
            }
            Effect::MoveGearFree { to_self } => {
                let gear_id = self
                    .permanents
                    .iter()
                    .find(|p| {
                        p.controller == controller
                            && db.get(&p.card_id).is_some_and(|d| d.is_gear())
                    })
                    .map(|p| p.id);
                let dest = if *to_self {
                    source_id
                } else {
                    self.permanents
                        .iter()
                        .find(|p| {
                            p.controller == controller
                                && p.card_type == CardType::Soldier
                                && self
                                    .permanents
                                    .iter()
                                    .filter(|g| g.attached_to == Some(p.id))
                                    .count()
                                    < 2
                        })
                        .map(|p| p.id)
                };
                if let (Some(gid), Some(sid)) = (gear_id, dest) {
                    if let Some(g) = self.permanent_mut(gid) {
                        g.attached_to = Some(sid);
                    }
                }
            }
            Effect::ReturnSelfToHandIfPaid(n) => {
                let c = Cost {
                    generic: *n,
                    pips: vec![],
                    has_x: false,
                };
                if let Some(taps) = self.plan_payment(db, controller, &c, 0, false, 0) {
                    if let Some(cid) = self.player_mut(controller).discard.pop() {
                        self.execute_payment(db, controller, &c, 0, false, 0, taps);
                        self.player_mut(controller).hand.push(cid);
                    }
                }
            }
            Effect::PayToReturnFromDiscard { cost: n, subtype } => {
                let pos = self
                    .player(controller)
                    .discard
                    .iter()
                    .position(|cid| db.get(cid).is_some_and(|d| d.has_subtype(subtype)));
                if let Some(idx) = pos {
                    let c = Cost {
                        generic: *n,
                        pips: vec![],
                        has_x: false,
                    };
                    if let Some(taps) = self.plan_payment(db, controller, &c, 0, false, 0) {
                        self.execute_payment(db, controller, &c, 0, false, 0, taps);
                        let cid = self.player_mut(controller).discard.remove(idx);
                        self.player_mut(controller).hand.push(cid);
                    }
                }
            }
            Effect::GainCrystals(n) => {
                self.store_crystals(db, controller, *n);
            }
            Effect::Amplified(inner) => {
                self.execute_effect(db, controller, source, inner, target);
            }
            Effect::AmplifiedDamageOverride(_) => {}
            Effect::Conditional {
                condition,
                then_effects,
                else_effects,
            } => {
                let dummy = Permanent {
                    id: source_id.unwrap_or(0),
                    card_id: String::new(),
                    name: String::new(),
                    owner: controller,
                    controller,
                    card_type: CardType::Spell,
                    factions: vec![],
                    subtypes: vec![],
                    is_token: false,
                    legendary: false,
                    base_attack: 0,
                    base_health: 0,
                    keywords: vec![],
                    damage: 0,
                    tapped: false,
                    summoning_sick: false,
                    skip_next_ready: false,
                    cant_attack_or_block_turns: 0,
                    cant_block_this_turn: false,
                    temp_attack: 0,
                    temp_health: 0,
                    temp_keywords: vec![],
                    combat_damage_prevented: false,
                    attached_to: None,
                    set_aside_card: None,
                    mend_used_this_turn: false,
                    opt_trigger_used: false,
                    survival_used: false,
                };
                let branch = if self.eval_condition(db, &dummy, condition) {
                    then_effects
                } else {
                    else_effects
                };
                for sub in branch {
                    self.execute_effect(db, controller, source, sub, target);
                }
            }
            Effect::ReturnNamedFromDiscard {
                card_name,
                bonus_life,
                fallback,
            } => {
                let pos = self
                    .player(controller)
                    .discard
                    .iter()
                    .position(|cid| db.get(cid).is_some_and(|d| d.name == *card_name));
                if let Some(idx) = pos {
                    let cid = self.player_mut(controller).discard.remove(idx);
                    self.player_mut(controller).hand.push(cid);
                    if *bonus_life > 0 {
                        self.change_life(controller, *bonus_life as i32);
                    }
                } else {
                    for sub in fallback {
                        self.execute_effect(db, controller, source, sub, target);
                    }
                }
            }
            Effect::SearchNamedOrSubtype { card_name, subtype } => {
                let pos = self.player(controller).deck.iter().position(|cid| {
                    db.get(cid)
                        .is_some_and(|d| d.name == *card_name || d.has_subtype(subtype))
                });
                if let Some(idx) = pos {
                    let cid = self.player_mut(controller).deck.remove(idx);
                    self.player_mut(controller).hand.push(cid);
                }
                let mut rng = self.rng.clone();
                rng.shuffle(&mut self.player_mut(controller).deck);
                self.rng = rng;
                self.emit_event(GameEvent::DeckShuffled { player: controller });
            }
            Effect::PreventAllDamageToPlayerThisTurn => {
                self.player_mut(controller)
                    .prevent_all_player_damage_this_turn = true;
            }
            Effect::PreventAttackUntilEndOfTurn { .. } => {
                if let TargetChoice::Permanent(pid) = target {
                    if let Some(p) = self.permanent_mut(*pid) {
                        p.cant_attack_or_block_turns = p.cant_attack_or_block_turns.max(1);
                    }
                }
            }
            Effect::PreventBlockThisTurn { .. } => {
                if let TargetChoice::Permanent(pid) = target {
                    if let Some(p) = self.permanent_mut(*pid) {
                        p.cant_block_this_turn = true;
                    }
                }
            }
            Effect::StoreConditionalOnShadow {
                if_shadow,
                otherwise,
            } => {
                let is_shadow = match target {
                    TargetChoice::Permanent(pid) => self
                        .permanent(*pid)
                        .is_some_and(|p| p.factions.contains(&Faction::Shadow)),
                    _ => false,
                };
                self.store_crystals(
                    db,
                    controller,
                    if is_shadow { *if_shadow } else { *otherwise },
                );
            }
            Effect::IfTargetSubtypeGainLife { subtype, life } => {
                if let TargetChoice::Permanent(pid) = target {
                    if self
                        .permanent(*pid)
                        .is_some_and(|p| p.subtypes.iter().any(|s| s.eq_ignore_ascii_case(subtype)))
                    {
                        self.change_life(controller, *life as i32);
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Damage, Destruction, Triggers, and State-Based Cleanup
    // -----------------------------------------------------------------------

    fn change_life(&mut self, player: PlayerId, delta: i32) {
        if delta != 0 {
            self.player_mut(player).life += delta;
            self.emit_event(GameEvent::LifeChanged {
                player,
                delta,
                new_life: self.player(player).life,
            });
        }
    }

    fn record_damage(
        &mut self,
        source: Option<DamageSource<'_>>,
        amount: u32,
        target_player: Option<PlayerId>,
        target_permanent: Option<PermanentId>,
    ) {
        if amount == 0 {
            return;
        }
        let is_combat = source.is_some_and(|s| s.is_combat);
        self.emit_event(GameEvent::DamageDealt {
            target_permanent,
            target_player,
            amount,
            is_combat,
        });
        // Attribution is supplemental metadata. Do not animate or play the same hit twice.
        if let Some(source) = source {
            self.event_history.push(GameEvent::DamageAttributed {
                source_player: source.player,
                source_card_id: source.card.map_or_else(String::new, |d| d.id.clone()),
                target_player,
                target_permanent,
                amount,
                is_combat,
            });
        }
    }

    fn deal_damage_to_player(
        &mut self,
        player: PlayerId,
        amount: u32,
        source: Option<DamageSource<'_>>,
    ) -> u32 {
        if self.player(player).prevent_all_player_damage_this_turn {
            return 0;
        }
        let prevent = self.player(player).prevent_next_damage.min(amount);
        self.player_mut(player).prevent_next_damage -= prevent;
        let final_dmg = amount - prevent;
        self.record_damage(source, final_dmg, Some(player), None);
        self.change_life(player, -(final_dmg as i32));
        final_dmg
    }

    pub fn store_crystals(&mut self, db: &CardDatabase, player: PlayerId, amount: u32) {
        let mut cap = 3u32;
        let mut bonus = 0u32;
        for p in self.permanents.iter().filter(|p| p.controller == player) {
            if let Some(def) = db.get(&p.card_id) {
                for m in &def.abilities.static_mods {
                    if let StaticModifier::MaxCrystalCap(c) = m {
                        cap = cap.max(*c);
                    }
                }
                if !self.player(player).stored_crystal_bonus_used {
                    for tr in &def.abilities.triggers {
                        if matches!(tr.event, TriggerEvent::StoreCrystal { .. }) {
                            if let Some(Effect::GainCrystals(b)) = tr.effects.first() {
                                bonus += *b;
                            }
                        }
                    }
                }
            }
        }
        if bonus > 0 {
            self.player_mut(player).stored_crystal_bonus_used = true;
        }
        let cur = self.player(player).crystals;
        let new_total = cur.saturating_add(amount).saturating_add(bonus).min(cap);
        self.player_mut(player).crystals = new_total;
        if new_total > cur {
            self.emit_event(GameEvent::CrystalStored {
                player,
                amount: new_total - cur,
                new_total,
            });
        }
    }

    fn fire_play_amplified_triggers(&mut self, db: &CardDatabase, player: PlayerId) {
        let mut triggers: Vec<(PermanentId, Vec<Effect>)> = Vec::new();
        for p in self.permanents.iter().filter(|p| p.controller == player) {
            if let Some(d) = db.get(&p.card_id) {
                for tr in &d.abilities.triggers {
                    if tr.event == TriggerEvent::PlayAmplifiedSpell {
                        triggers.push((p.id, tr.effects.clone()));
                    }
                }
            }
        }
        for (pid, effs) in triggers {
            for eff in &effs {
                self.execute_effect(
                    db,
                    player,
                    EffectSource::Permanent(pid),
                    eff,
                    &TargetChoice::Permanent(pid),
                );
            }
        }
    }

    fn deal_damage_to_soldier(
        &mut self,
        db: &CardDatabase,
        perm_id: PermanentId,
        mut amount: u32,
        source: DamageSource<'_>,
    ) -> u32 {
        let Some(ctrl) = self.permanent(perm_id).map(|p| p.controller) else {
            return 0;
        };
        if source.is_combat && self.player(ctrl).prevent_all_friendly_combat_damage {
            return 0;
        }
        // Apply non-combat and Shadow damage reductions
        if !source.is_combat {
            if let Some(def) = self.permanent(perm_id).and_then(|p| db.get(&p.card_id)) {
                for m in &def.abilities.static_mods {
                    if let StaticModifier::SelfNonCombatDamageReduction(r) = m {
                        amount = amount.saturating_sub(*r);
                    }
                }
            }
        }
        if source.shadow {
            for g in self
                .permanents
                .iter()
                .filter(|g| g.attached_to == Some(perm_id))
            {
                if let Some(gdef) = db.get(&g.card_id) {
                    for m in &gdef.abilities.static_mods {
                        if let StaticModifier::BearerShadowDamageReduction(r) = m {
                            amount = amount.saturating_sub(*r);
                        }
                    }
                }
            }
        }
        let prevent = self.player(ctrl).prevent_next_damage.min(amount);
        self.player_mut(ctrl).prevent_next_damage -= prevent;
        let final_dmg = amount - prevent;
        if let Some(p) = self.permanent_mut(perm_id) {
            p.damage += final_dmg as i32;
        }
        self.record_damage(Some(source), final_dmg, None, Some(perm_id));
        final_dmg
    }

    fn cleanup_state_based(&mut self, db: &CardDatabase) {
        loop {
            let lethal: Vec<PermanentId> = self
                .permanents
                .iter()
                .filter(|p| p.card_type == CardType::Soldier)
                .filter(|p| {
                    let (_, hp) = self.effective_stats(db, p.id);
                    p.damage >= hp || hp <= 0
                })
                .map(|p| p.id)
                .collect();
            if lethal.is_empty() {
                break;
            }
            for pid in lethal {
                self.destroy_permanent(db, pid, true);
            }
        }
    }

    fn destroy_permanent(
        &mut self,
        db: &CardDatabase,
        perm_id: PermanentId,
        allow_replacement: bool,
    ) {
        // Check Twilight's SurviveFirstDestruction replacement effect
        if allow_replacement {
            let has_survival = self.permanent(perm_id).is_some_and(|p| {
                !p.survival_used
                    && db.get(&p.card_id).is_some_and(|d| {
                        d.abilities
                            .replacements
                            .contains(&ReplacementEffect::SurviveFirstDestruction)
                    })
            });
            if has_survival {
                if let Some(p) = self.permanent_mut(perm_id) {
                    p.survival_used = true;
                    p.tapped = true;
                    p.damage = 0;
                }
                return;
            }
        }

        let Some(pos) = self.permanents.iter().position(|p| p.id == perm_id) else {
            return;
        };
        let perm = self.permanents.remove(pos);
        self.emit_event(GameEvent::PermanentDestroyed {
            owner: perm.owner,
            card_id: perm.card_id.clone(),
            permanent_id: perm_id,
            was_soldier: perm.card_type == CardType::Soldier,
        });
        self.detach_gear_from(perm.id);

        // Return any card set aside by a Ward (e.g. Dungeon Prison)
        if let Some((cid, owner, tapped)) = perm.set_aside_card {
            self.spawn_permanent(db, owner, &cid, tapped);
        }

        if !perm.is_token {
            self.player_mut(perm.owner)
                .discard
                .push(perm.card_id.clone());
        }

        // Fire Destroyed triggers on this permanent
        if let Some(def) = db.get(&perm.card_id) {
            for tr in &def.abilities.triggers {
                if tr.event == TriggerEvent::Destroyed {
                    for eff in &tr.effects {
                        self.execute_effect(
                            db,
                            perm.controller,
                            EffectSource::Removed(perm.id, def),
                            eff,
                            &TargetChoice::None,
                        );
                    }
                }
            }
        }

        // Fire OtherFriendlyDestroyed triggers on surviving friendly permanents
        if perm.card_type == CardType::Soldier {
            let watchers: Vec<(PermanentId, PlayerId, Vec<Effect>, bool)> = self
                .permanents
                .iter()
                .filter(|p| p.controller == perm.controller)
                .filter_map(|p| {
                    let def = db.get(&p.card_id)?;
                    for tr in &def.abilities.triggers {
                        if let TriggerEvent::OtherFriendlyDestroyed { once_per_turn } = tr.event {
                            if !once_per_turn || !p.opt_trigger_used {
                                return Some((
                                    p.id,
                                    p.controller,
                                    tr.effects.clone(),
                                    once_per_turn,
                                ));
                            }
                        }
                    }
                    None
                })
                .collect();
            for (wid, wctrl, effs, opt) in watchers {
                if opt {
                    if let Some(wp) = self.permanent_mut(wid) {
                        wp.opt_trigger_used = true;
                    }
                }
                for eff in &effs {
                    self.execute_effect(
                        db,
                        wctrl,
                        EffectSource::Permanent(wid),
                        eff,
                        &TargetChoice::None,
                    );
                }
            }
        }
    }

    fn detach_gear_from(&mut self, soldier_id: PermanentId) {
        for p in &mut self.permanents {
            if p.attached_to == Some(soldier_id) {
                p.attached_to = None;
            }
        }
    }

    fn spawn_permanent(
        &mut self,
        db: &CardDatabase,
        owner: PlayerId,
        card_id: &str,
        force_tapped: bool,
    ) -> PermanentId {
        let def = db.get(card_id).expect("Valid card_id");
        let mut tapped = force_tapped
            || match def.abilities.enters_tapped {
                EntersTappedRule::Ready => false,
                EntersTappedRule::AlwaysTapped => true,
                EntersTappedRule::TappedUnlessBasicLands(n) => {
                    let basics = self
                        .permanents
                        .iter()
                        .filter(|p| {
                            p.controller == owner
                                && db.get(&p.card_id).is_some_and(|d| d.is_basic_land())
                        })
                        .count() as u32;
                    basics < n
                }
                EntersTappedRule::TappedUnlessAnotherLand => !self
                    .permanents
                    .iter()
                    .any(|p| p.controller == owner && p.card_type == CardType::Land),
            };

        // Check enemy static modifiers that tap entering soldiers (e.g., Lands of Ice wards)
        if def.card_type == CardType::Soldier {
            let cost_n = def.cost.total(1);
            let opp = owner.opponent();
            for ep in self.permanents.iter().filter(|p| p.controller == opp) {
                if let Some(edef) = db.get(&ep.card_id) {
                    for m in &edef.abilities.static_mods {
                        if let StaticModifier::EnemyEntersTappedIfCostAtMost {
                            max_cost,
                            require_land,
                        } = m
                        {
                            let opp_has_land = self.permanents.iter().any(|l| {
                                l.controller == opp
                                    && l.card_type == CardType::Land
                                    && l.name == *require_land
                            });
                            if opp_has_land && cost_n <= *max_cost {
                                tapped = true;
                            }
                        }
                    }
                }
            }
        }

        let id = self.next_permanent_id;
        self.next_permanent_id += 1;
        self.permanents.push(Permanent {
            id,
            card_id: def.id.clone(),
            name: def.name.clone(),
            owner,
            controller: owner,
            card_type: def.card_type,
            factions: def.factions.clone(),
            subtypes: def.subtypes.clone(),
            is_token: false,
            legendary: def.legendary,
            base_attack: def.attack.unwrap_or(0),
            base_health: def.health.unwrap_or(0),
            keywords: def.keywords.clone(),
            damage: 0,
            tapped,
            summoning_sick: def.card_type == CardType::Soldier,
            skip_next_ready: false,
            cant_attack_or_block_turns: 0,
            cant_block_this_turn: false,
            temp_attack: 0,
            temp_health: 0,
            temp_keywords: vec![],
            combat_damage_prevented: false,
            attached_to: None,
            set_aside_card: None,
            mend_used_this_turn: false,
            opt_trigger_used: false,
            survival_used: false,
        });
        if def.card_type == CardType::Land {
            self.emit_event(GameEvent::LandPlayed {
                player: owner,
                card_id: def.id.clone(),
                permanent_id: id,
            });
        } else {
            self.emit_event(GameEvent::PermanentEnteredPlay {
                player: owner,
                card_id: def.id.clone(),
                permanent_id: id,
            });
        }
        id
    }

    fn fire_enters_play_triggers(
        &mut self,
        db: &CardDatabase,
        perm_id: PermanentId,
        target: &TargetChoice,
    ) {
        let Some((ctrl, cid)) = self
            .permanent(perm_id)
            .map(|p| (p.controller, p.card_id.clone()))
        else {
            return;
        };
        let Some(def) = db.get(&cid) else {
            return;
        };
        for tr in &def.abilities.triggers {
            if tr.event == TriggerEvent::EntersPlay {
                self.emit_event(GameEvent::TriggerFired {
                    source_id: perm_id,
                    description: def.name.clone(),
                });
                for eff in &tr.effects {
                    self.execute_effect(db, ctrl, EffectSource::Permanent(perm_id), eff, target);
                }
            }
        }
    }

    fn fire_subtype_enters_triggers(
        &mut self,
        db: &CardDatabase,
        controller: PlayerId,
        entering_id: PermanentId,
        subtypes: &[String],
    ) {
        let mut triggers: Vec<(PermanentId, Vec<Effect>)> = Vec::new();
        for p in self
            .permanents
            .iter()
            .filter(|p| p.controller == controller)
        {
            if let Some(d) = db.get(&p.card_id) {
                for tr in &d.abilities.triggers {
                    if let TriggerEvent::FriendlySubtypeEnters {
                        subtype,
                        exclude_self,
                    } = &tr.event
                    {
                        if (*exclude_self && p.id == entering_id)
                            || !subtypes.iter().any(|s| s.eq_ignore_ascii_case(subtype))
                        {
                            continue;
                        }
                        triggers.push((p.id, tr.effects.clone()));
                    }
                }
            }
        }
        for (pid, effs) in triggers {
            for eff in &effs {
                self.execute_effect(
                    db,
                    controller,
                    EffectSource::Permanent(pid),
                    eff,
                    &TargetChoice::None,
                );
            }
        }
    }

    fn fire_faction_enters_triggers(
        &mut self,
        db: &CardDatabase,
        controller: PlayerId,
        factions: &[Faction],
    ) {
        let triggers: Vec<(PermanentId, Vec<Effect>)> = self
            .permanents
            .iter()
            .filter(|p| p.controller == controller)
            .flat_map(|p| {
                db.get(&p.card_id).into_iter().flat_map(move |d| {
                    d.abilities.triggers.iter().filter_map(move |tr| {
                        if let TriggerEvent::FriendlyFactionSoldierEnters(f) = tr.event {
                            if factions.contains(&f) {
                                return Some((p.id, tr.effects.clone()));
                            }
                        }
                        None
                    })
                })
            })
            .collect();
        for (pid, effs) in triggers {
            for eff in &effs {
                self.execute_effect(
                    db,
                    controller,
                    EffectSource::Permanent(pid),
                    eff,
                    &TargetChoice::None,
                );
            }
        }
    }

    fn fire_play_relic_triggers(&mut self, db: &CardDatabase, controller: PlayerId) {
        if self.player(controller).relic_played_this_turn {
            return;
        }
        self.player_mut(controller).relic_played_this_turn = true;
        let triggers: Vec<(PermanentId, Vec<Effect>)> = self
            .permanents
            .iter()
            .filter(|p| p.controller == controller)
            .flat_map(|p| {
                db.get(&p.card_id).into_iter().flat_map(move |d| {
                    d.abilities.triggers.iter().filter_map(move |tr| {
                        if matches!(tr.event, TriggerEvent::PlayRelic { .. }) {
                            Some((p.id, tr.effects.clone()))
                        } else {
                            None
                        }
                    })
                })
            })
            .collect();
        for (pid, effs) in triggers {
            for eff in &effs {
                self.execute_effect(
                    db,
                    controller,
                    EffectSource::Permanent(pid),
                    eff,
                    &TargetChoice::None,
                );
            }
        }
    }

    fn fire_equip_gear_triggers(
        &mut self,
        db: &CardDatabase,
        controller: PlayerId,
        bearer_id: PermanentId,
    ) {
        let triggers: Vec<(PermanentId, Vec<Effect>)> = self
            .permanents
            .iter()
            .filter(|p| p.controller == controller)
            .flat_map(|p| {
                db.get(&p.card_id).into_iter().flat_map(move |d| {
                    d.abilities.triggers.iter().filter_map(move |tr| {
                        if tr.event == TriggerEvent::EquipGear {
                            Some((p.id, tr.effects.clone()))
                        } else {
                            None
                        }
                    })
                })
            })
            .collect();
        for (pid, effs) in triggers {
            for eff in &effs {
                self.execute_effect(
                    db,
                    controller,
                    EffectSource::Permanent(pid),
                    eff,
                    &TargetChoice::Permanent(bearer_id),
                );
            }
        }
    }

    fn fire_start_of_turn_triggers(&mut self, db: &CardDatabase, active: PlayerId) {
        let mut triggers: Vec<(PermanentId, Vec<Effect>)> = Vec::new();
        for p in self.permanents.iter().filter(|p| p.controller == active) {
            if let Some(d) = db.get(&p.card_id) {
                for tr in &d.abilities.triggers {
                    if tr.event == TriggerEvent::StartOfTurn
                        && self.eval_condition(db, p, &tr.condition)
                    {
                        triggers.push((p.id, tr.effects.clone()));
                    }
                }
            }
        }
        for (pid, effs) in triggers {
            // Auto-pick a friendly target if needed
            let auto_target = self
                .permanents
                .iter()
                .find(|p| p.controller == active && p.card_type == CardType::Soldier && p.id != pid)
                .map_or(TargetChoice::None, |p| TargetChoice::Permanent(p.id));
            for eff in &effs {
                self.execute_effect(db, active, EffectSource::Permanent(pid), eff, &auto_target);
            }
        }
    }

    fn fire_attack_triggers(
        &mut self,
        db: &CardDatabase,
        active: PlayerId,
        attackers: &[PermanentId],
    ) {
        let alone = attackers.len() == 1;
        for &aid in attackers {
            let Some(cid) = self.permanent(aid).map(|p| p.card_id.clone()) else {
                continue;
            };
            if let Some(def) = db.get(&cid) {
                for tr in &def.abilities.triggers {
                    let fire = match tr.event {
                        TriggerEvent::SelfAttacks => true,
                        TriggerEvent::SelfAttacksWithAnother => attackers.len() >= 2,
                        _ => false,
                    };
                    if fire {
                        let auto_enemy = self
                            .permanents
                            .iter()
                            .find(|p| p.controller != active && p.card_type == CardType::Soldier)
                            .map_or(TargetChoice::None, |p| TargetChoice::Permanent(p.id));
                        for eff in &tr.effects {
                            let tgt = match eff {
                                Effect::BuffTarget {
                                    target: TargetSpec::TriggeringSoldier,
                                    ..
                                } => TargetChoice::Permanent(aid),
                                _ => auto_enemy.clone(),
                            };
                            self.execute_effect(
                                db,
                                active,
                                EffectSource::Permanent(aid),
                                eff,
                                &tgt,
                            );
                        }
                    }
                }
            }

            // FriendlyAttacks / FriendlyAttacksAlone watchers (e.g., Wards/Relics/Soldiers)
            let mut watchers: Vec<(PermanentId, Vec<Effect>)> = Vec::new();
            for p in self.permanents.iter().filter(|p| p.controller == active) {
                if let Some(d) = db.get(&p.card_id) {
                    for tr in &d.abilities.triggers {
                        let matches = match tr.event {
                            TriggerEvent::FriendlyAttacksAlone => alone,
                            TriggerEvent::FriendlyAttacks => true,
                            _ => false,
                        };
                        if matches && self.eval_condition(db, p, &tr.condition) {
                            watchers.push((p.id, tr.effects.clone()));
                        }
                    }
                }
            }
            for (wid, effs) in watchers {
                for eff in &effs {
                    self.execute_effect(
                        db,
                        active,
                        EffectSource::Permanent(wid),
                        eff,
                        &TargetChoice::Permanent(aid),
                    );
                }
            }
        }
    }

    fn fire_block_triggers(
        &mut self,
        db: &CardDatabase,
        blocker_id: PermanentId,
        attacker_id: PermanentId,
    ) {
        let Some((ctrl, cid)) = self
            .permanent(blocker_id)
            .map(|p| (p.controller, p.card_id.clone()))
        else {
            return;
        };
        if let Some(def) = db.get(&cid) {
            for tr in &def.abilities.triggers {
                if tr.event == TriggerEvent::SelfBlocks {
                    for eff in &tr.effects {
                        self.execute_effect(
                            db,
                            ctrl,
                            EffectSource::Permanent(blocker_id),
                            eff,
                            &TargetChoice::Permanent(attacker_id),
                        );
                    }
                }
            }
        }
        self.fire_bearer_combat_triggers(db, blocker_id);
    }

    fn fire_bearer_combat_triggers(&mut self, db: &CardDatabase, bearer_id: PermanentId) {
        let Some(ctrl) = self.permanent(bearer_id).map(|p| p.controller) else {
            return;
        };
        let fighting: Vec<PermanentId> = if self.is_attacking(bearer_id) {
            self.combat
                .blockers
                .iter()
                .filter(|(_, a)| *a == bearer_id)
                .map(|(b, _)| *b)
                .collect()
        } else {
            self.combat
                .blockers
                .iter()
                .filter(|(b, _)| *b == bearer_id)
                .map(|(_, a)| *a)
                .collect()
        };
        if fighting.is_empty() {
            return;
        }
        let gear_triggers: Vec<(PermanentId, bool, Vec<Effect>)> = self
            .permanents
            .iter()
            .filter(|g| g.attached_to == Some(bearer_id))
            .flat_map(|g| {
                db.get(&g.card_id).into_iter().flat_map(move |d| {
                    d.abilities.triggers.iter().filter_map(move |tr| {
                        if let TriggerEvent::BearerBlocksOrBlocked { hit_all_fighting } = tr.event {
                            Some((g.id, hit_all_fighting, tr.effects.clone()))
                        } else {
                            None
                        }
                    })
                })
            })
            .collect();
        for (gid, hit_all, effs) in gear_triggers {
            let targets: Vec<PermanentId> = if hit_all {
                fighting.clone()
            } else {
                vec![fighting[0]]
            };
            for tid in targets {
                for eff in &effs {
                    self.execute_effect(
                        db,
                        ctrl,
                        EffectSource::Permanent(gid),
                        eff,
                        &TargetChoice::Permanent(tid),
                    );
                }
            }
        }
    }

    fn fire_combat_damage_to_player_triggers(&mut self, db: &CardDatabase, perm_id: PermanentId) {
        // Snapshot both the attacker and its Gear before resolving their triggers.
        let mut triggers = Vec::new();
        for source in self
            .permanents
            .iter()
            .filter(|p| p.id == perm_id || p.attached_to == Some(perm_id))
        {
            let Some(def) = db.get(&source.card_id) else {
                continue;
            };
            let event = if source.id == perm_id {
                TriggerEvent::DealsCombatDamageToPlayer
            } else {
                TriggerEvent::BearerDealsCombatDamageToPlayer
            };
            for trigger in &def.abilities.triggers {
                if trigger.event == event && self.eval_condition(db, source, &trigger.condition) {
                    triggers.push((source.id, source.controller, &def.name, &trigger.effects));
                }
            }
        }
        for (id, controller, name, effects) in triggers {
            self.emit_event(GameEvent::TriggerFired {
                source_id: id,
                description: name.clone(),
            });
            for effect in effects {
                self.execute_effect(
                    db,
                    controller,
                    EffectSource::Permanent(id),
                    effect,
                    &TargetChoice::None,
                );
            }
        }
    }

    fn discard_card(&mut self, player: PlayerId, card_id: String) {
        self.emit_event(GameEvent::CardDiscarded {
            player,
            card_id: card_id.clone(),
        });
        self.player_mut(player).discard.push(card_id);
    }

    fn draw_card_unchecked(&mut self, player: PlayerId) -> bool {
        if let Some(cid) = self.player_mut(player).deck.pop() {
            self.emit_event(GameEvent::CardDrawn {
                player,
                card_id: cid.clone(),
            });
            self.player_mut(player).hand.push(cid);
            true
        } else {
            false
        }
    }

    fn check_win_conditions(&mut self) {
        if self.result.is_some() {
            return;
        }
        let p0_dead = self.players[0].life <= 0;
        let p1_dead = self.players[1].life <= 0;
        if p0_dead && p1_dead {
            self.result = Some(GameResult::Draw);
            self.phase = Phase::GameOver;
        } else if p0_dead {
            self.result = Some(GameResult::Winner(PlayerId::P1));
            self.phase = Phase::GameOver;
        } else if p1_dead {
            self.result = Some(GameResult::Winner(PlayerId::P0));
            self.phase = Phase::GameOver;
        }
    }

    fn has_any_legal_attacker(&self, db: &CardDatabase, player: PlayerId) -> bool {
        self.permanents.iter().any(|p| {
            p.controller == player
                && p.card_type == CardType::Soldier
                && !p.tapped
                && p.cant_attack_or_block_turns == 0
                && (!p.summoning_sick || self.has_keyword(db, p.id, Keyword::Rush))
        })
    }

    // -----------------------------------------------------------------------
    // Legal Action Generator (used by AI, MCTS, and CLI)
    // -----------------------------------------------------------------------

    /// Enumerate all legal actions available to `self.priority_player`.
    ///
    /// To keep MCTS branching tractable without losing strategic depth, Essence
    /// is paid automatically when casting/activating (explicit `TapForEssence` is
    /// still accepted by `apply_action`), and combat declarations generate smart
    /// candidate subsets (no-attack, all-out, individual, and profitable pairs).
    pub fn legal_actions(&self, db: &CardDatabase) -> Vec<Action> {
        if self.is_over() || self.phase == Phase::GameOver {
            return vec![];
        }
        let actor = self.priority_player;
        let mut actions = Vec::new();

        if self.phase == Phase::CloseDiscard {
            for i in 0..self.player(actor).hand.len() {
                actions.push(Action::DiscardCard { hand_index: i });
            }
            return actions;
        }

        // Always allow PassPriority
        actions.push(Action::PassPriority);

        if self.phase == Phase::BattleDeclareAttackers && self.stack.is_empty() {
            let eligible: Vec<PermanentId> = self
                .permanents
                .iter()
                .filter(|p| {
                    p.controller == actor
                        && p.card_type == CardType::Soldier
                        && !p.tapped
                        && p.cant_attack_or_block_turns == 0
                        && (!p.summoning_sick || self.has_keyword(db, p.id, Keyword::Rush))
                })
                .map(|p| p.id)
                .collect();

            if !eligible.is_empty() {
                // Full alpha strike
                actions.push(Action::DeclareAttackers {
                    attackers: eligible.clone(),
                });
                // Individual attackers & subsets (if <= 4 attackers, enumerate all non-empty subsets)
                if eligible.len() <= 4 {
                    for mask in 1usize..((1usize << eligible.len()) - 1) {
                        let sub: Vec<PermanentId> = eligible
                            .iter()
                            .enumerate()
                            .filter(|(i, _)| (mask & (1 << i)) != 0)
                            .map(|(_, &id)| id)
                            .collect();
                        actions.push(Action::DeclareAttackers { attackers: sub });
                    }
                } else {
                    // For larger boards, include each individual + evasive-only + top-half
                    for &id in &eligible {
                        actions.push(Action::DeclareAttackers {
                            attackers: vec![id],
                        });
                    }
                    let evasive: Vec<PermanentId> = eligible
                        .iter()
                        .copied()
                        .filter(|&id| {
                            self.has_keyword(db, id, Keyword::Skyborne)
                                || self.has_keyword(db, id, Keyword::Nightveil)
                                || self.has_keyword(db, id, Keyword::Nimble)
                                || self.has_keyword(db, id, Keyword::Bulwark)
                        })
                        .collect();
                    if !evasive.is_empty() && evasive.len() < eligible.len() {
                        actions.push(Action::DeclareAttackers { attackers: evasive });
                    }
                }
            }
            return actions;
        }

        if self.phase == Phase::BattleDeclareBlockers
            && self.stack.is_empty()
            && actor != self.active_player
            && self.combat.blockers.is_empty()
        {
            let blockers: Vec<PermanentId> = self
                .permanents
                .iter()
                .filter(|p| {
                    p.controller == actor
                        && p.card_type == CardType::Soldier
                        && !p.tapped
                        && p.cant_attack_or_block_turns == 0
                        && !p.cant_block_this_turn
                })
                .map(|p| p.id)
                .collect();
            let attackers = &self.combat.attackers;
            if !blockers.is_empty() && !attackers.is_empty() {
                // 1. Greedy single-blocker assignments & greedy multi-blocker assignment
                let mut greedy_all = Vec::new();
                let mut used_a = HashSet::new();
                for &bid in &blockers {
                    let mut assigned = false;
                    for &aid in attackers {
                        if self.validate_block_pair(db, bid, aid).is_ok() {
                            actions.push(Action::DeclareBlockers {
                                assignments: vec![(bid, aid)],
                            });
                            // Keep enumerating single blocks after choosing one for the group.
                            if !assigned && used_a.insert(aid) {
                                greedy_all.push((bid, aid));
                                assigned = true;
                            }
                        }
                    }
                }
                if greedy_all.len() >= 2 {
                    actions.push(Action::DeclareBlockers {
                        assignments: greedy_all,
                    });
                }
                // 2. Also include blocking the biggest attacker with the biggest legal blocker
                if let Some(&biggest_a) = attackers
                    .iter()
                    .max_by_key(|&&a| self.effective_stats(db, a).0)
                {
                    let pair: Vec<(PermanentId, PermanentId)> = blockers
                        .iter()
                        .copied()
                        .filter(|&b| self.validate_block_pair(db, b, biggest_a).is_ok())
                        .take(2)
                        .map(|b| (b, biggest_a))
                        .collect();
                    if pair.len() == 2 {
                        actions.push(Action::DeclareBlockers { assignments: pair });
                    }
                }
            }
            // Replies and instant abilities are also available before blocking.
        }

        // Build phases & response windows: check hand cards
        let mut seen_card_ids = HashSet::new();
        for (idx, cid) in self.player(actor).hand.iter().enumerate() {
            if !seen_card_ids.insert(cid.as_str()) {
                continue; // Deduplicate identical cards in hand
            }
            let Some(def) = db.get(cid) else { continue };
            if !def.is_reply()
                && (!self.stack.is_empty() || self.phase == Phase::BattleDeclareBlockers)
            {
                continue;
            }
            match def.card_type {
                CardType::Land => {
                    let act = Action::PlayLand { hand_index: idx };
                    if self.validate_action(db, &act).is_ok() {
                        actions.push(act);
                    }
                }
                CardType::Soldier => {
                    let targets = self.candidate_targets_for_enters(db, actor, &def.abilities);
                    for t in targets {
                        let act = Action::PlaySoldier {
                            hand_index: idx,
                            target: t,
                        };
                        if self.validate_action(db, &act).is_ok() {
                            actions.push(act);
                        }
                    }
                }
                CardType::Relic => {
                    let targets = self.candidate_targets_for_enters(db, actor, &def.abilities);
                    for t in targets {
                        let act = Action::PlayRelic {
                            hand_index: idx,
                            target: t,
                        };
                        if self.validate_action(db, &act).is_ok() {
                            actions.push(act);
                        }
                    }
                }
                CardType::Spell => {
                    let x_vals: Vec<u32> = if def.cost.has_x {
                        vec![1, 2, 3]
                    } else {
                        vec![0]
                    };
                    for m in 0..spell_modes(def) {
                        let spec = primary_target_spec(&def.abilities.spell_effects, m);
                        let targets = self.candidate_targets(db, actor, None, spec.as_ref());
                        for &x in &x_vals {
                            for t in &targets {
                                let act = Action::CastSpell {
                                    hand_index: idx,
                                    chosen_x: x,
                                    mode: m,
                                    target: t.clone(),
                                };
                                if self.validate_action(db, &act).is_ok() {
                                    actions.push(act);
                                }
                            }
                        }
                    }
                }
            }
        }

        // Equip Gear
        let my_gear: Vec<PermanentId> = self
            .permanents
            .iter()
            .filter(|p| p.controller == actor && db.get(&p.card_id).is_some_and(|d| d.is_gear()))
            .map(|p| p.id)
            .collect();
        let my_soldiers: Vec<PermanentId> = self
            .permanents
            .iter()
            .filter(|p| p.controller == actor && p.card_type == CardType::Soldier)
            .map(|p| p.id)
            .collect();
        for &gid in &my_gear {
            for &sid in &my_soldiers {
                let act = Action::EquipGear {
                    gear_id: gid,
                    soldier_id: sid,
                };
                if self.validate_action(db, &act).is_ok() {
                    actions.push(act);
                }
            }
        }

        // Non-Essence Activated abilities & Mend
        let my_perms: Vec<PermanentId> = self
            .permanents
            .iter()
            .filter(|p| p.controller == actor)
            .map(|p| p.id)
            .collect();
        for pid in my_perms {
            let mend = Action::ActivateMend { permanent_id: pid };
            if self.validate_action(db, &mend).is_ok() {
                actions.push(mend);
            }
            if let Some(def) = self.permanent(pid).and_then(|p| db.get(&p.card_id)) {
                for (aidx, ab) in def.abilities.activated.iter().enumerate() {
                    if matches!(ab.effects.first(), Some(Effect::AddEssence(_))) {
                        continue; // Handled automatically by payment planner
                    }
                    let spec = primary_target_spec(&ab.effects, 0);
                    for t in self.candidate_targets(db, actor, Some(pid), spec.as_ref()) {
                        let act = Action::ActivateAbility {
                            permanent_id: pid,
                            ability_index: aidx,
                            target: t,
                        };
                        if self.validate_action(db, &act).is_ok() {
                            actions.push(act);
                        }
                    }
                }
            }
        }

        actions
    }

    pub(crate) fn candidate_targets_for_enters(
        &self,
        db: &CardDatabase,
        actor: PlayerId,
        abilities: &CardAbilities,
    ) -> Vec<TargetChoice> {
        for tr in &abilities.triggers {
            if tr.event == TriggerEvent::EntersPlay {
                if let Some(spec) = primary_target_spec(&tr.effects, 0) {
                    let cands = self.candidate_targets(db, actor, None, Some(&spec));
                    if !cands.is_empty() {
                        return cands;
                    }
                }
            }
        }
        vec![TargetChoice::None]
    }

    pub(crate) fn candidate_targets_for_spell(
        &self,
        db: &CardDatabase,
        actor: PlayerId,
        def: &CardDef,
        mode: usize,
    ) -> Vec<TargetChoice> {
        if mode >= spell_modes(def) {
            return vec![];
        }
        let spec = primary_target_spec(&def.abilities.spell_effects, mode);
        self.candidate_targets(db, actor, None, spec.as_ref())
    }

    fn candidate_targets(
        &self,
        db: &CardDatabase,
        actor: PlayerId,
        source_id: Option<PermanentId>,
        spec: Option<&TargetSpec>,
    ) -> Vec<TargetChoice> {
        let Some(spec) = spec else {
            return vec![TargetChoice::None];
        };
        match spec {
            TargetSpec::None
            | TargetSpec::Opponent
            | TargetSpec::TriggeringSoldier
            | TargetSpec::DiscardFolkSoldier
            | TargetSpec::DiscardSoldier
            | TargetSpec::DiscardSubtype(_) => vec![TargetChoice::None],
            TargetSpec::SoldierOrPlayer => {
                let mut out = vec![TargetChoice::Player(actor.opponent())];
                for p in &self.permanents {
                    if p.card_type == CardType::Soldier {
                        out.push(TargetChoice::Permanent(p.id));
                    }
                }
                out
            }
            TargetSpec::UpToEnemySoldiers(max) | TargetSpec::UpToFriendlySoldiers(max) => {
                let want_enemy = matches!(spec, TargetSpec::UpToEnemySoldiers(_));
                let ids: Vec<_> = self
                    .permanents
                    .iter()
                    .filter(|p| {
                        p.card_type == CardType::Soldier && (p.controller != actor) == want_enemy
                    })
                    .map(|p| p.id)
                    .collect();
                // "Up to" includes zero. Generate each unordered set exactly once.
                let mut out = vec![TargetChoice::None];
                for (i, &a) in ids.iter().enumerate() {
                    if *max >= 1 {
                        out.push(TargetChoice::Permanent(a));
                    }
                    if *max >= 2 {
                        for (j, &b) in ids.iter().enumerate().skip(i + 1) {
                            out.push(TargetChoice::TwoPermanents(a, b));
                            if *max >= 3 {
                                for &c in &ids[j + 1..] {
                                    out.push(TargetChoice::ThreePermanents(a, b, c));
                                }
                            }
                        }
                    }
                }
                out
            }
            _ => self
                .permanents
                .iter()
                .filter(|p| self.matches_target_permanent(db, actor, source_id, spec, p.id))
                .map(|p| TargetChoice::Permanent(p.id))
                .collect(),
        }
    }
}

fn selected_permanents(target: &TargetChoice) -> Vec<PermanentId> {
    match *target {
        TargetChoice::Permanent(a) => vec![a],
        TargetChoice::TwoPermanents(a, b) => vec![a, b],
        TargetChoice::ThreePermanents(a, b, c) => vec![a, b, c],
        _ => vec![],
    }
}

pub(crate) fn spell_modes(def: &CardDef) -> usize {
    match def.abilities.spell_effects.first() {
        Some(Effect::ChooseOne { options }) => options.len(),
        _ => 1,
    }
}

/// Extract the primary `TargetSpec` required by a list of effects (if any).
fn primary_target_spec(effects: &[Effect], mode: usize) -> Option<TargetSpec> {
    for eff in effects {
        match eff {
            Effect::ChooseOne { options } => {
                if let Some(sub) = options.get(mode).or_else(|| options.first()) {
                    if let Some(t) = primary_target_spec(sub, 0) {
                        return Some(t);
                    }
                }
            }
            Effect::DealDamage { target, .. }
            | Effect::BuffTarget { target, .. }
            | Effect::Destroy { target }
            | Effect::ReturnToHand { target }
            | Effect::SetAsideUntilLeaves { target, .. }
            | Effect::TapTarget { target, .. }
            | Effect::FreezeTarget(target)
            | Effect::PreventAttackUntilEndOfTurn { target }
            | Effect::PreventBlockThisTurn { target }
            | Effect::PreventAttackOrBlock { target }
            | Effect::PreventCombatDamageFromTarget { target }
            | Effect::ReadyTarget { target } => {
                if *target != TargetSpec::None && *target != TargetSpec::TriggeringSoldier {
                    return Some(target.clone());
                }
            }
            Effect::DealDamageToTargetAndShadow { .. } => return Some(TargetSpec::AnySoldier),
            _ => {}
        }
    }
    None
}
