//! Battle rules: cards, effects, hits, deaths, routing and round resolution.
//! Section numbers refer to docs/rules.md.

use crate::action::{move_cost, Target};
use crate::content::{content, Behavior, Capability, Effect, Keyword, ModuleDef, OnDeath, Routing};
use crate::event::Event;
use crate::state::{shuffle, Battle, Board, Branch, GameState, Module, Phase, Place, Team, Unit};

type Events = Vec<Event>;

impl GameState {
    pub(crate) fn lost(&self) -> bool {
        self.phase == Phase::Lost
    }

    fn new_unit_id(&mut self) -> u32 {
        let id = self.next_unit_id;
        self.next_unit_id += 1;
        id
    }

    pub(crate) fn new_enemy(&mut self, def_id: &str) -> Unit {
        let def = content().enemy(def_id);
        let id = self.new_unit_id();
        let mut unit = Unit::new(id, &def.id, &def.name, Team::Enemy, &def.stats);
        unit.route = Some(def.route);
        unit
    }

    // ---- battle and turn lifecycle (§1, §7, §8) ----

    pub(crate) fn start_battle(&mut self, ev: &mut Events) {
        let def = content().battle(&self.battle_plan[self.battle_index]);
        let mut draw_pile = self.deck.clone();
        shuffle(&mut draw_pile, &mut self.rng.deck);
        self.battle = Battle {
            id: def.id.clone(),
            name: def.name.clone(),
            turn: 0,
            energy: 0,
            draw_pile,
            hand: Vec::new(),
            discard: Vec::new(),
            board: Board::new(&self.config, content().sub_core(&self.sub_core)),
            waves: def.waves.clone(),
            next_wave: 0,
            wave_timer: def.waves[0].delay,
        };
        self.core.charge = self.config.start_charge;
        self.core.shield = 0;
        self.phase = Phase::Battle;
        ev.push(Event::BattleStarted {
            battle_index: self.battle_index,
            id: def.id.clone(),
            name: def.name.clone(),
        });
        self.start_turn(ev);
    }

    fn start_turn(&mut self, ev: &mut Events) {
        let board = &self.battle.board;
        let mut energy = self.config.energy_per_turn;
        let mut draws = self.config.hand_size;
        if board.sub_core.online {
            for cap in &board.sub_core.capabilities {
                match cap {
                    Capability::Energy { amount } => energy += amount,
                    Capability::Draw { count } => draws += count,
                    _ => {}
                }
            }
        }
        let b = &mut self.battle;
        b.turn += 1;
        b.energy = energy;
        for room in &mut b.board.rooms {
            for u in &mut room.crew {
                u.free_move = u.has(Keyword::Agile);
            }
        }
        ev.push(Event::TurnStarted { turn: b.turn, energy: b.energy });
        self.draw(draws, ev);
    }

    /// Draws from the end of the draw pile, reshuffling the discard when empty.
    fn draw(&mut self, count: u32, ev: &mut Events) {
        for _ in 0..count {
            let b = &mut self.battle;
            if b.draw_pile.is_empty() {
                if b.discard.is_empty() {
                    return;
                }
                b.draw_pile = std::mem::take(&mut b.discard);
                shuffle(&mut b.draw_pile, &mut self.rng.deck);
                ev.push(Event::Reshuffled);
            }
            let card = b.draw_pile.pop().expect("draw pile is non-empty");
            if b.hand.len() as u32 >= self.config.max_hand {
                b.discard.push(card.clone());
                ev.push(Event::CardBurned { card });
            } else {
                b.hand.push(card.clone());
                ev.push(Event::CardDrawn { card });
            }
        }
    }

    fn spend_energy(&mut self, amount: i32, ev: &mut Events) {
        if amount > 0 {
            self.battle.energy -= amount;
            ev.push(Event::EnergySpent { amount, energy: self.battle.energy });
        }
    }

    pub(crate) fn play_card(&mut self, hand_index: usize, target: &Target, ev: &mut Events) {
        let card_id = self.battle.hand.remove(hand_index);
        let card = content().card(&card_id);
        ev.push(Event::CardPlayed { card: card_id.clone(), target: target.clone() });
        self.spend_energy(card.cost, ev);
        if let Some(stats) = &card.crew {
            let &Target::Slot { room, position } = target else {
                unreachable!("validated: crew cards target a slot")
            };
            let id = self.new_unit_id();
            let unit = Unit::new(id, &card.id, &card.name, Team::Crew, stats);
            self.battle.board.rooms[room as usize].crew.insert(position as usize, unit);
            ev.push(Event::Deployed { unit: id, def: card.id.clone(), room, position });
        } else if let Some(module) = &card.module {
            let &Target::Place { place: Place::Room(room) } = target else {
                unreachable!("validated: module cards target a room")
            };
            let socket = &mut self.battle.board.rooms[room as usize].socket;
            if let Some(old) = socket.take() {
                ev.push(Event::ModuleRemoved { room, card: old.card });
            }
            *socket = Some(Module { card: card.id.clone(), name: card.name.clone(), kind: module.clone(), rearm_timer: 0 });
            ev.push(Event::ModuleInstalled { room, card: card.id.clone() });
        } else if let Some(tactic) = &card.tactic {
            for effect in &tactic.effects {
                if self.lost() {
                    break;
                }
                self.apply_effect(effect, target, ev);
            }
        }
        // To discard after resolving, so a draw effect cannot reshuffle the card into itself.
        self.battle.discard.push(card_id);
        self.check_victory(ev);
    }

    pub(crate) fn use_ability(&mut self, ability_index: usize, target: &Target, ev: &mut Events) {
        let ability = &content().core_abilities[ability_index];
        self.core.charge -= ability.cost;
        ev.push(Event::AbilityUsed { ability: ability.id.clone(), target: target.clone() });
        ev.push(Event::ChargeChanged { delta: -ability.cost, charge: self.core.charge });
        for effect in &ability.effects {
            if self.lost() {
                break;
            }
            self.apply_effect(effect, target, ev);
        }
        self.check_victory(ev);
    }

    /// §7: move a crew member within its room or to an adjacent room.
    pub(crate) fn move_crew(&mut self, unit: u32, room: u8, position: u8, ev: &mut Events) {
        let cost = move_cost(self, unit);
        let (from, mut u) = self.battle.board.remove(unit).expect("validated: crew on board");
        let Place::Room(from) = from else { unreachable!("crew are only in rooms") };
        if cost == 0 {
            u.free_move = false;
        }
        self.battle.board.rooms[room as usize].crew.insert(position as usize, u);
        self.spend_energy(cost, ev);
        ev.push(Event::CrewMoved { unit, from, to: room, position, cost });
    }

    /// Victory: every wave has arrived and no enemy remains anywhere (§8).
    fn check_victory(&mut self, ev: &mut Events) {
        let b = &self.battle;
        if self.phase != Phase::Battle || b.next_wave < b.waves.len() || b.board.any_enemies() {
            return;
        }
        self.battles_cleared += 1;
        ev.push(Event::BattleWon { battle_index: self.battle_index });
        if self.battle_index + 1 >= self.battle_plan.len() {
            self.phase = Phase::Won;
            ev.push(Event::RunWon);
        } else {
            self.phase = Phase::Reward;
            let mut pool = content().run.reward_pool.clone();
            shuffle(&mut pool, &mut self.rng.rewards);
            pool.truncate(self.config.reward_choices as usize);
            self.reward_options = pool.clone();
            ev.push(Event::RewardOffered { cards: pool });
        }
    }

    pub(crate) fn take_reward(&mut self, index: Option<usize>, ev: &mut Events) {
        let card = index.map(|i| self.reward_options[i].clone());
        if let Some(card) = &card {
            self.deck.push(card.clone());
        }
        ev.push(Event::RewardTaken { card });
        self.reward_options.clear();
        self.battle_index += 1;
        self.start_battle(ev);
    }

    // ---- effects (§7) ----

    fn team_targets(&self, target: &Target, team: Team) -> Vec<u32> {
        let board = &self.battle.board;
        match *target {
            Target::Unit { id } => match board.find(id) {
                Some((_, t, _)) if t == team => vec![id],
                _ => Vec::new(),
            },
            Target::Place { place } => {
                let units = match team {
                    Team::Crew => board.crew(place),
                    Team::Enemy => board.enemies(place).as_slice(),
                };
                units.iter().map(|u| u.id).collect()
            }
            Target::None | Target::Slot { .. } => Vec::new(),
        }
    }

    fn near_core_enemies(&self) -> Vec<u32> {
        let board = &self.battle.board;
        board
            .order
            .iter()
            .filter(|&&p| board.depth(p) <= 1)
            .flat_map(|&p| board.enemies(p).iter().map(|u| u.id))
            .collect()
    }

    /// Where push-back would send an enemy, if it can move at all.
    fn push_destination(&self, id: u32) -> Option<Place> {
        let board = &self.battle.board;
        let (place, _, _) = board.find(id)?;
        let branch = board.unit(id)?.branch.unwrap_or(Branch::Core);
        let to = board.prev(branch, place)?;
        let full = matches!(to, Place::Room(_)) && board.enemies(to).len() >= self.config.enemy_slots as usize;
        (!full).then_some(to)
    }

    /// Whether an effect on a target would change anything (§7, no useless actions).
    pub(crate) fn effect_useful(&self, effect: &Effect, target: &Target) -> bool {
        let board = &self.battle.board;
        let crew = || self.team_targets(target, Team::Crew);
        let enemies = || self.team_targets(target, Team::Enemy);
        let unit = |id: u32| board.unit(id).expect("target exists");
        match *effect {
            Effect::Damage { amount } | Effect::Pierce { amount } => amount > 0 && !enemies().is_empty(),
            Effect::ChargeDamage => self.core.charge > 0 && !enemies().is_empty(),
            Effect::DamageNearCore { amount } => amount > 0 && !self.near_core_enemies().is_empty(),
            Effect::Shield { amount } => amount > 0 && crew().into_iter().any(|id| unit(id).shield < self.config.max_shield),
            Effect::Heal { amount } => amount > 0 && crew().into_iter().any(|id| unit(id).hp < unit(id).max_hp),
            Effect::BuffAttack { amount } => amount > 0 && !crew().is_empty(),
            Effect::PushBack => enemies().into_iter().any(|id| self.push_destination(id).is_some()),
            Effect::GainCharge { amount } => amount > 0 && self.core.charge < self.config.max_charge,
            Effect::GainEnergy { amount } => amount > 0,
            Effect::Draw { count } => {
                count > 0 && !(self.battle.draw_pile.is_empty() && self.battle.discard.is_empty())
            }
            Effect::RepairSubCore { amount } => {
                let sub = &board.sub_core;
                amount > 0 && (sub.hp < sub.max_hp || (!sub.online && sub.enemies.is_empty()))
            }
            Effect::CoreShield { amount } => amount > 0 && self.core.shield < self.config.max_shield,
        }
    }

    fn apply_effect(&mut self, effect: &Effect, target: &Target, ev: &mut Events) {
        match *effect {
            Effect::Damage { amount } => self.hit_all(self.team_targets(target, Team::Enemy), amount, false, ev),
            Effect::Pierce { amount } => self.hit_all(self.team_targets(target, Team::Enemy), amount, true, ev),
            Effect::ChargeDamage => {
                self.hit_all(self.team_targets(target, Team::Enemy), self.core.charge, false, ev)
            }
            Effect::DamageNearCore { amount } => self.hit_all(self.near_core_enemies(), amount, false, ev),
            Effect::Shield { amount } => {
                for id in self.team_targets(target, Team::Crew) {
                    self.shield_unit(id, amount, ev);
                }
            }
            Effect::Heal { amount } => {
                for id in self.team_targets(target, Team::Crew) {
                    let u = self.battle.board.unit_mut(id).expect("target exists");
                    let healed = amount.min(u.max_hp - u.hp).max(0);
                    u.hp += healed;
                    ev.push(Event::Healed { unit: id, amount: healed, hp: u.hp });
                }
            }
            Effect::BuffAttack { amount } => {
                for id in self.team_targets(target, Team::Crew) {
                    let u = self.battle.board.unit_mut(id).expect("target exists");
                    u.attack += amount;
                    ev.push(Event::AttackBuffed { unit: id, amount, attack: u.attack });
                }
            }
            Effect::PushBack => {
                for id in self.team_targets(target, Team::Enemy) {
                    if self.lost() {
                        return;
                    }
                    if let Some(to) = self.push_destination(id) {
                        let (from, unit) = self.battle.board.remove(id).expect("on board");
                        ev.push(Event::Moved { unit: id, from, to });
                        self.enter(to, unit, ev);
                    }
                }
            }
            Effect::GainCharge { amount } => self.gain_charge(amount, ev),
            Effect::GainEnergy { amount } => {
                self.battle.energy += amount;
                ev.push(Event::EnergyChanged { delta: amount, energy: self.battle.energy });
            }
            Effect::Draw { count } => self.draw(count, ev),
            Effect::RepairSubCore { amount } => {
                let sub = &mut self.battle.board.sub_core;
                let repaired = amount.min(sub.max_hp - sub.hp).max(0);
                sub.hp += repaired;
                ev.push(Event::SubCoreRepaired { amount: repaired, hp: sub.hp });
                if !sub.online && sub.enemies.is_empty() && sub.hp > 0 {
                    sub.online = true;
                    ev.push(Event::SubCoreOnline);
                }
            }
            Effect::CoreShield { amount } => self.gain_core_shield(amount, ev),
        }
    }

    fn shield_unit(&mut self, id: u32, amount: i32, ev: &mut Events) {
        let cap = self.config.max_shield;
        let u = self.battle.board.unit_mut(id).expect("target exists");
        let gained = amount.min(cap - u.shield).max(0);
        if gained > 0 {
            u.shield += gained;
            ev.push(Event::ShieldGained { unit: id, amount: gained, shield: u.shield });
        }
    }

    fn gain_core_shield(&mut self, amount: i32, ev: &mut Events) {
        let gained = amount.min(self.config.max_shield - self.core.shield).max(0);
        if gained > 0 {
            self.core.shield += gained;
            ev.push(Event::CoreShieldGained { amount: gained, shield: self.core.shield });
        }
    }

    fn gain_charge(&mut self, amount: i32, ev: &mut Events) {
        let charge = (self.core.charge + amount).min(self.config.max_charge);
        let delta = charge - self.core.charge;
        self.core.charge = charge;
        if delta != 0 {
            ev.push(Event::ChargeChanged { delta, charge });
        }
    }

    /// An enemy arrives at a place (boarding, advancing, pushed back): it joins
    /// the back, then springs an armed trap there or takes the sub-core offline.
    fn enter(&mut self, place: Place, unit: Unit, ev: &mut Events) {
        let id = unit.id;
        self.battle.board.enemies_mut(place).push(unit);
        match place {
            Place::Room(room) => {
                let socket = &mut self.battle.board.rooms[room as usize].socket;
                if let Some(Module { kind: ModuleDef::Trap { damage, rearm }, rearm_timer, .. }) = socket {
                    if *rearm_timer == 0 {
                        *rearm_timer = *rearm;
                        let damage = *damage;
                        ev.push(Event::TrapSprung { room, unit: id });
                        self.hit_unit(id, damage, false, ev);
                    }
                }
            }
            Place::SubCore => {
                let sub = &mut self.battle.board.sub_core;
                if sub.online {
                    sub.online = false;
                    ev.push(Event::SubCoreOffline);
                }
            }
            Place::Core => {}
        }
    }

    // ---- hits and deaths (§3) ----

    fn hit_all(&mut self, ids: Vec<u32>, amount: i32, pierce: bool, ev: &mut Events) {
        for id in ids {
            if self.lost() {
                return;
            }
            self.hit_unit(id, amount, pierce, ev);
        }
    }

    /// One hit: armor reduces it, then shield soaks what is left point for
    /// point. Pierce ignores both. Hits of 0 or less do nothing.
    fn hit_unit(&mut self, id: u32, amount: i32, pierce: bool, ev: &mut Events) {
        if amount <= 0 {
            return;
        }
        let Some(u) = self.battle.board.unit_mut(id) else { return };
        let blocked = if pierce { 0 } else { u.armor.clamp(0, amount) };
        let mut damage = amount - blocked;
        if !pierce && u.shield > 0 && damage > 0 {
            let soaked = damage.min(u.shield);
            u.shield -= soaked;
            damage -= soaked;
            ev.push(Event::ShieldAbsorbed { unit: id, amount: soaked, shield: u.shield });
            if damage == 0 {
                return;
            }
        }
        u.hp -= damage;
        ev.push(Event::Damaged { unit: id, amount: damage, blocked, hp: u.hp });
        if u.hp <= 0 {
            self.kill(id, ev);
        }
    }

    fn kill(&mut self, id: u32, ev: &mut Events) {
        let Some((place, unit)) = self.battle.board.remove(id) else { return };
        ev.push(Event::Died { unit: id, def: unit.def.clone(), place });
        match unit.on_death {
            Some(OnDeath::Explode { amount }) => {
                ev.push(Event::Exploded { unit: id, amount });
                match place {
                    Place::Core => self.hit_core(Some(id), amount, ev),
                    Place::SubCore => self.hit_sub_core(Some(id), amount, ev),
                    Place::Room(_) => {
                        let crew = self.battle.board.crew(place).iter().map(|u| u.id).collect();
                        self.hit_all(crew, amount, false, ev);
                    }
                }
            }
            None => {}
        }
    }

    fn hit_core(&mut self, source: Option<u32>, amount: i32, ev: &mut Events) {
        if amount <= 0 || self.lost() {
            return;
        }
        let mut amount = amount;
        if self.core.shield > 0 {
            let soaked = amount.min(self.core.shield);
            self.core.shield -= soaked;
            amount -= soaked;
            ev.push(Event::CoreShieldAbsorbed { source, amount: soaked, shield: self.core.shield });
            if amount == 0 {
                return;
            }
        }
        self.core.hp -= amount;
        ev.push(Event::CoreHit { source, amount, hp: self.core.hp });
        if self.core.hp <= 0 {
            self.phase = Phase::Lost;
            ev.push(Event::RunLost);
        }
    }

    fn hit_sub_core(&mut self, source: Option<u32>, amount: i32, ev: &mut Events) {
        let sub = &mut self.battle.board.sub_core;
        if amount <= 0 || sub.hp <= 0 {
            return;
        }
        sub.hp = (sub.hp - amount).max(0);
        ev.push(Event::SubCoreHit { source, amount, hp: sub.hp });
        if sub.hp == 0 {
            ev.push(Event::SubCoreBreached);
        }
    }

    // ---- unit actions (§3) ----

    /// Attack plus squad bonus: `squad` per other same-team unit in the place.
    fn attack_value(&self, id: u32) -> i32 {
        let board = &self.battle.board;
        let Some((place, team, _)) = board.find(id) else { return 0 };
        let u = board.unit(id).expect("found");
        let others = match team {
            Team::Crew => board.crew(place).len(),
            Team::Enemy => board.enemies(place).len(),
        } as i32
            - 1;
        u.attack + u.squad * others
    }

    fn unit_act(&mut self, id: u32, ev: &mut Events) {
        let u = self.battle.board.unit(id).expect("found");
        let behaviors = u.behaviors.clone();
        let cycle = u.cycle.clone();
        ev.push(Event::Acted { unit: id });
        self.perform(id, &behaviors, ev);
        let Some(cycle) = cycle else { return };
        if self.lost() {
            return;
        }
        let Some(u) = self.battle.board.unit_mut(id) else { return };
        u.cycle_timer = u.cycle_timer.saturating_sub(1);
        if u.cycle_timer == 0 {
            u.cycle_timer = cycle.every;
            ev.push(Event::CycleFired { unit: id, label: cycle.label.clone() });
            self.perform(id, &cycle.behaviors, ev);
        }
    }

    fn perform(&mut self, id: u32, behaviors: &[Behavior], ev: &mut Events) {
        for behavior in behaviors {
            if self.lost() || self.battle.board.find(id).is_none() {
                return;
            }
            match behavior {
                Behavior::Attack => self.strike(id, false, ev),
                Behavior::Sweep => self.strike(id, true, ev),
                Behavior::Charge { amount } => self.gain_charge(*amount, ev),
                Behavior::Summon { enemy, count } => {
                    for _ in 0..*count {
                        let unit = self.new_enemy(enemy);
                        ev.push(Event::Summoned { unit: unit.id, def: unit.def.clone(), by: id });
                        self.battle.board.airlock.push(unit);
                    }
                }
            }
        }
    }

    /// One strike, shaped by keywords (§3).
    fn strike(&mut self, id: u32, force_sweep: bool, ev: &mut Events) {
        let attack = self.attack_value(id);
        if attack <= 0 {
            return;
        }
        let board = &self.battle.board;
        let (place, team, _) = board.find(id).expect("acting unit is on the board");
        let u = board.unit(id).expect("found");
        let (sweep, pierce, snipe, hunt) =
            (force_sweep || u.has(Keyword::Sweep), u.has(Keyword::Pierce), u.has(Keyword::Snipe), u.has(Keyword::Hunt));
        let pool: &[Unit] = match team {
            Team::Enemy => {
                if u.has(Keyword::Artillery) || place == Place::Core {
                    return self.hit_core(Some(id), attack, ev);
                }
                if place == Place::SubCore {
                    return self.hit_sub_core(Some(id), attack, ev);
                }
                board.crew(place)
            }
            Team::Crew => {
                let at = if u.has(Keyword::Artillery) {
                    match board.order.iter().find(|&&p| !board.enemies(p).is_empty()) {
                        Some(&p) => p,
                        None => return,
                    }
                } else {
                    place
                };
                board.enemies(at)
            }
        };
        let targets: Vec<u32> = if pool.is_empty() {
            Vec::new()
        } else if sweep {
            pool.iter().map(|t| t.id).collect()
        } else if snipe {
            vec![pool[pool.len() - 1].id]
        } else if hunt {
            let weakest = pool.iter().min_by_key(|t| t.hp).expect("non-empty");
            vec![weakest.id]
        } else {
            vec![pool[0].id]
        };
        for target in targets {
            if self.lost() {
                return;
            }
            ev.push(Event::Attacked { attacker: id, target });
            self.hit_unit(target, attack, pierce, ev);
        }
    }

    // ---- round resolution (§8) ----

    /// Ends the turn: the round, then (if the battle goes on) the next turn.
    pub(crate) fn end_turn(&mut self, ev: &mut Events) {
        self.resolve_round(ev);
        if self.phase == Phase::Battle {
            self.start_turn(ev);
        }
    }

    /// Steps 1-8 of the round plus the victory check; stops before the next
    /// turn's energy and draw.
    pub(crate) fn resolve_round(&mut self, ev: &mut Events) {
        // 1. Discard.
        let b = &mut self.battle;
        ev.push(Event::RoundStarted { round: b.turn });
        if !b.hand.is_empty() {
            ev.push(Event::Discarded { cards: b.hand.clone() });
            b.discard.append(&mut b.hand);
        }

        // 2-4. First strike, enemies, crew; each from a snapshot of board order.
        for (team, first_strike) in [(Team::Crew, true), (Team::Enemy, false), (Team::Crew, false)] {
            let board = &self.battle.board;
            let snapshot: Vec<u32> = board
                .team_order(team)
                .into_iter()
                .filter(|&id| team == Team::Enemy || board.unit(id).expect("on board").has(Keyword::FirstStrike) == first_strike)
                .collect();
            for id in snapshot {
                if self.battle.board.find(id).is_none() {
                    continue;
                }
                self.unit_act(id, ev);
                if self.lost() {
                    return;
                }
            }
        }

        self.run_modules(ev);
        if self.lost() {
            return;
        }
        self.advance(ev);
        if self.lost() {
            return;
        }
        self.arrive_waves(ev);
        self.board_airlock(ev);
        if self.lost() {
            return;
        }
        self.upkeep(ev);
        self.check_victory(ev);
    }

    /// 5. Modules: turrets fire, emitters shield, traps tick toward rearmed.
    fn run_modules(&mut self, ev: &mut Events) {
        let bonus: i32 = {
            let board = &self.battle.board;
            if board.sub_core.online {
                board
                    .sub_core
                    .capabilities
                    .iter()
                    .map(|c| match c {
                        Capability::TurretDamage { amount } => *amount,
                        _ => 0,
                    })
                    .sum()
            } else {
                0
            }
        };
        for room in self.battle.board.room_order() {
            if self.lost() {
                return;
            }
            let r = &mut self.battle.board.rooms[room as usize];
            let Some(module) = &mut r.socket else { continue };
            let card = module.card.clone();
            match module.kind {
                ModuleDef::Turret { damage } => {
                    if let Some(target) = r.enemies.first().map(|u| u.id) {
                        ev.push(Event::ModuleFired { room, card, target });
                        self.hit_unit(target, damage + bonus, false, ev);
                    }
                }
                ModuleDef::ShieldEmitter { amount } => {
                    if let Some(target) = r.crew.first().map(|u| u.id) {
                        ev.push(Event::ModuleFired { room, card, target });
                        self.shield_unit(target, amount, ev);
                    }
                }
                ModuleDef::Trap { .. } => {
                    if module.rearm_timer > 0 {
                        module.rearm_timer -= 1;
                        if module.rearm_timer == 0 {
                            ev.push(Event::TrapRearmed { room });
                        }
                    }
                }
            }
        }
    }

    /// Step 6, advancement: innermost place first, front to back, one place
    /// each. Enemies without `hold` move from a place with no crew; `agile`
    /// ones move regardless.
    fn advance(&mut self, ev: &mut Events) {
        let cap = self.config.enemy_slots as usize;
        let order = self.battle.board.order.clone();
        for from in order {
            if from == Place::Core {
                continue;
            }
            // Agile enemies slip past crew; others only leave a room with no crew.
            let manned = !self.battle.board.crew(from).is_empty();
            let movers: Vec<u32> = self
                .battle
                .board
                .enemies(from)
                .iter()
                .filter(|u| !u.has(Keyword::Hold) && (!manned || u.has(Keyword::Agile)))
                .map(|u| u.id)
                .collect();
            for id in movers {
                if self.lost() {
                    return;
                }
                let board = &self.battle.board;
                let Some(unit) = board.unit(id) else { continue };
                let Some(to) = board.next(unit.branch.unwrap_or(Branch::Core), from) else { continue };
                if matches!(to, Place::Room(_)) && board.enemies(to).len() >= cap {
                    continue;
                }
                let (_, unit) = self.battle.board.remove(id).expect("on board");
                ev.push(Event::Moved { unit: id, from, to });
                self.enter(to, unit, ev);
            }
        }
    }

    /// 7a. Waves: timer, or early call when no enemy is anywhere.
    fn arrive_waves(&mut self, ev: &mut Events) {
        let b = &mut self.battle;
        if b.next_wave >= b.waves.len() {
            return;
        }
        b.wave_timer = b.wave_timer.saturating_sub(1);
        if b.wave_timer > 0 && b.board.any_enemies() {
            return;
        }
        let index = b.next_wave;
        let wave = b.waves[index].clone();
        b.next_wave += 1;
        b.wave_timer = b.waves.get(b.next_wave).map_or(0, |w| w.delay);
        ev.push(Event::WaveArrived { wave: index });
        for def in &wave.enemies {
            let unit = self.new_enemy(def);
            ev.push(Event::Queued { unit: unit.id, def: unit.def.clone() });
            self.battle.board.airlock.push(unit);
        }
    }

    /// The branch an enemy declares as it boards (§5).
    fn choose_branch(&self, unit: &Unit) -> Branch {
        let board = &self.battle.board;
        match unit.route.unwrap_or_default() {
            Routing::Core => Branch::Core,
            Routing::SubCore => Branch::SubCore,
            Routing::Weaker if board.defense(Branch::SubCore) < board.defense(Branch::Core) => Branch::SubCore,
            Routing::Weaker => Branch::Core,
        }
    }

    /// 7b. Boarding: the airlock queue into the entry room while it has room.
    fn board_airlock(&mut self, ev: &mut Events) {
        let cap = self.config.enemy_slots as usize;
        let room = self.battle.board.entry();
        while !self.lost()
            && !self.battle.board.airlock.is_empty()
            && self.battle.board.rooms[room as usize].enemies.len() < cap
        {
            let mut unit = self.battle.board.airlock.remove(0);
            let branch = self.choose_branch(&unit);
            unit.branch = Some(branch);
            ev.push(Event::Boarded { unit: unit.id, room, branch });
            self.enter(Place::Room(room), unit, ev);
        }
    }

    /// 8. Upkeep: sub-core repair check, its core shield, core charge.
    fn upkeep(&mut self, ev: &mut Events) {
        let sub = &mut self.battle.board.sub_core;
        if !sub.online && sub.enemies.is_empty() && sub.hp > 0 {
            sub.online = true;
            ev.push(Event::SubCoreOnline);
        }
        if sub.online {
            let shield: i32 = sub
                .capabilities
                .iter()
                .map(|c| match c {
                    Capability::CoreShield { amount } => *amount,
                    _ => 0,
                })
                .sum();
            self.gain_core_shield(shield, ev);
        }
        self.gain_charge(self.config.charge_per_round, ev);
    }
}
