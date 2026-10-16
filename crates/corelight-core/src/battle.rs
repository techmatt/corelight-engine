//! Battle rules: cards, effects, hits, deaths and round resolution.
//! Section numbers refer to docs/rules.md.

use crate::action::Target;
use crate::content::{content, Behavior, Effect, OnDeath};
use crate::event::Event;
use crate::state::{shuffle, Battle, Board, GameState, Loc, Phase, Side, Team, Unit, Zone};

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

    fn new_enemy(&mut self, def_id: &str) -> Unit {
        let def = content().enemy(def_id);
        let id = self.new_unit_id();
        Unit::new(id, &def.id, &def.name, Team::Enemy, &def.stats)
    }

    // ---- battle and turn lifecycle (§1, §5, §7) ----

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
            board: Board::new(&self.config),
            waves: def.waves.clone(),
            next_wave: 0,
            wave_timer: def.waves[0].delay,
        };
        self.core.charge = self.config.start_charge;
        self.phase = Phase::Battle;
        ev.push(Event::BattleStarted {
            battle_index: self.battle_index,
            id: def.id.clone(),
            name: def.name.clone(),
        });
        self.start_turn(ev);
    }

    fn start_turn(&mut self, ev: &mut Events) {
        let b = &mut self.battle;
        b.turn += 1;
        b.energy = self.config.energy_per_turn;
        ev.push(Event::TurnStarted { turn: b.turn, energy: b.energy });
        self.draw(self.config.hand_size, ev);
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

    pub(crate) fn play_card(&mut self, hand_index: usize, target: &Target, ev: &mut Events) {
        let card_id = self.battle.hand.remove(hand_index);
        let card = content().card(&card_id);
        self.battle.energy -= card.cost;
        ev.push(Event::CardPlayed { card: card_id.clone(), target: target.clone() });
        if let Some(stats) = &card.crew {
            let &Target::Slot { side, compartment, position } = target else {
                unreachable!("validated: crew cards target a slot")
            };
            let id = self.new_unit_id();
            let unit = Unit::new(id, &card.id, &card.name, Team::Crew, stats);
            let loc = Loc { side, zone: Zone::Compartment(compartment) };
            let crew = self.battle.board.crew_mut(loc).expect("slots are compartments");
            crew.insert(position as usize, unit);
            ev.push(Event::Deployed { unit: id, def: card.id.clone(), loc, position });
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

    /// Victory: every wave has arrived and no enemy remains anywhere (§6).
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

    // ---- effects (§5) ----

    fn enemy_targets(&self, target: &Target) -> Vec<u32> {
        self.team_targets(target, Team::Enemy)
    }

    fn crew_targets(&self, target: &Target) -> Vec<u32> {
        self.team_targets(target, Team::Crew)
    }

    fn team_targets(&self, target: &Target, team: Team) -> Vec<u32> {
        let board = &self.battle.board;
        match *target {
            Target::Unit { id } => match board.find(id) {
                Some((_, t, _)) if t == team => vec![id],
                _ => Vec::new(),
            },
            Target::Zone { side, zone } => {
                let loc = Loc { side, zone };
                let units = match team {
                    Team::Crew => board.crew(loc),
                    Team::Enemy => board.enemies(loc).as_slice(),
                };
                units.iter().map(|u| u.id).collect()
            }
            Target::None | Target::Slot { .. } => Vec::new(),
        }
    }

    fn apply_effect(&mut self, effect: &Effect, target: &Target, ev: &mut Events) {
        match *effect {
            Effect::Damage { amount } => self.hit_all(self.enemy_targets(target), amount, false, ev),
            Effect::Pierce { amount } => self.hit_all(self.enemy_targets(target), amount, true, ev),
            Effect::ChargeDamage => {
                self.hit_all(self.enemy_targets(target), self.core.charge, false, ev)
            }
            Effect::DamageNearCore { amount } => {
                let board = &self.battle.board;
                let mut ids = Vec::new();
                for side in Side::BOTH {
                    for zone in [Zone::Compartment(0), Zone::Core] {
                        ids.extend(board.enemies(Loc { side, zone }).iter().map(|u| u.id));
                    }
                }
                self.hit_all(ids, amount, false, ev);
            }
            Effect::Shield { amount } => {
                for id in self.crew_targets(target) {
                    let u = self.battle.board.unit_mut(id).expect("target exists");
                    u.shield += amount;
                    ev.push(Event::ShieldGained { unit: id, amount, shield: u.shield });
                }
            }
            Effect::Heal { amount } => {
                for id in self.crew_targets(target) {
                    let u = self.battle.board.unit_mut(id).expect("target exists");
                    let healed = amount.min(u.max_hp - u.hp).max(0);
                    u.hp += healed;
                    ev.push(Event::Healed { unit: id, amount: healed, hp: u.hp });
                }
            }
            Effect::BuffAttack { amount } => {
                for id in self.crew_targets(target) {
                    let u = self.battle.board.unit_mut(id).expect("target exists");
                    u.attack += amount;
                    ev.push(Event::AttackBuffed { unit: id, amount, attack: u.attack });
                }
            }
            Effect::Delay { amount } => {
                for id in self.enemy_targets(target) {
                    let u = self.battle.board.unit_mut(id).expect("target exists");
                    u.countdown += amount;
                    ev.push(Event::Delayed { unit: id, amount, countdown: u.countdown });
                }
            }
            Effect::PushOut => {
                if let Target::Zone { side, zone } = *target {
                    self.push_out(Loc { side, zone }, ev);
                }
            }
            Effect::GainCharge { amount } => self.gain_charge(amount, ev),
            Effect::GainEnergy { amount } => {
                self.battle.energy += amount;
                ev.push(Event::EnergyChanged { delta: amount, energy: self.battle.energy });
            }
            Effect::Draw { count } => self.draw(count, ev),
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

    /// Vent (§4): every enemy at `loc` moves one step outward, front to back.
    /// An enemy that cannot move (destination full, or already in the
    /// outermost compartment) is delayed by 1 instead.
    fn push_out(&mut self, loc: Loc, ev: &mut Events) {
        let outermost = self.battle.board.outermost();
        let cap = self.config.enemy_slots as usize;
        let dest = match loc.zone {
            Zone::Core => Some(Zone::Compartment(0)),
            Zone::Compartment(c) if c < outermost => Some(Zone::Compartment(c + 1)),
            Zone::Compartment(_) => None,
        };
        let ids: Vec<u32> = self.battle.board.enemies(loc).iter().map(|u| u.id).collect();
        for id in ids {
            let board = &mut self.battle.board;
            let i = board.enemies(loc).iter().position(|u| u.id == id).expect("still here");
            let to = dest.map(|zone| Loc { side: loc.side, zone });
            match to {
                Some(to) if board.enemies(to).len() < cap => {
                    let unit = board.enemies_mut(loc).remove(i);
                    board.enemies_mut(to).push(unit);
                    ev.push(Event::Moved { unit: id, from: loc, to });
                }
                _ => {
                    let u = &mut board.enemies_mut(loc)[i];
                    u.countdown += 1;
                    ev.push(Event::Delayed { unit: id, amount: 1, countdown: u.countdown });
                }
            }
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

    /// One hit: a shield point absorbs it whole, otherwise armor reduces it.
    /// Pierce ignores both. Hits of 0 or less do nothing.
    fn hit_unit(&mut self, id: u32, amount: i32, pierce: bool, ev: &mut Events) {
        if amount <= 0 {
            return;
        }
        let Some(u) = self.battle.board.unit_mut(id) else { return };
        if !pierce && u.shield > 0 {
            u.shield -= 1;
            ev.push(Event::ShieldAbsorbed { unit: id, shield: u.shield });
            return;
        }
        let blocked = if pierce { 0 } else { u.armor.clamp(0, amount) };
        let damage = amount - blocked;
        u.hp -= damage;
        ev.push(Event::Damaged { unit: id, amount: damage, blocked, hp: u.hp });
        if u.hp <= 0 {
            self.kill(id, ev);
        }
    }

    fn kill(&mut self, id: u32, ev: &mut Events) {
        let Some((loc, unit)) = self.battle.board.remove(id) else { return };
        ev.push(Event::Died { unit: id, def: unit.def.clone(), loc });
        match unit.on_death {
            Some(OnDeath::Explode { amount }) => {
                ev.push(Event::Exploded { unit: id, amount });
                if loc.zone == Zone::Core {
                    self.hit_core(Some(id), amount, ev);
                } else {
                    let crew = self.battle.board.crew(loc).iter().map(|u| u.id).collect();
                    self.hit_all(crew, amount, false, ev);
                }
            }
            None => {}
        }
    }

    fn hit_core(&mut self, source: Option<u32>, amount: i32, ev: &mut Events) {
        if amount <= 0 || self.lost() {
            return;
        }
        self.core.hp -= amount;
        ev.push(Event::CoreHit { source, amount, hp: self.core.hp });
        if self.core.hp <= 0 {
            self.phase = Phase::Lost;
            ev.push(Event::RunLost);
        }
    }

    // ---- unit actions (§3) ----

    /// Attack plus squad bonus: `squad` per other same-team unit in the compartment.
    fn attack_value(&self, id: u32) -> i32 {
        let board = &self.battle.board;
        let Some((loc, team, _)) = board.find(id) else { return 0 };
        let u = board.unit(id).expect("found");
        let others = match team {
            Team::Crew => board.crew(loc).len(),
            Team::Enemy => board.enemies(loc).len(),
        } as i32
            - 1;
        u.attack + u.squad * others
    }

    fn unit_act(&mut self, id: u32, ev: &mut Events) {
        let Some((loc, team, _)) = self.battle.board.find(id) else { return };
        let behaviors = self.battle.board.unit(id).expect("found").behaviors.clone();
        ev.push(Event::Acted { unit: id });
        for behavior in &behaviors {
            if self.lost() || self.battle.board.find(id).is_none() {
                return;
            }
            match behavior {
                Behavior::Melee => self.strike(id, loc, team, false, ev),
                Behavior::Cleave => self.strike(id, loc, team, true, ev),
                Behavior::Shell => {
                    let attack = self.attack_value(id);
                    self.hit_core(Some(id), attack, ev);
                }
                Behavior::Rally { amount } => {
                    let board = &mut self.battle.board;
                    for zl in board.zone_locs().into_iter().filter(|l| l.side == loc.side) {
                        for u in board.enemies_mut(zl).iter_mut().filter(|u| u.id != id) {
                            u.attack += amount;
                            ev.push(Event::AttackBuffed { unit: u.id, amount: *amount, attack: u.attack });
                        }
                    }
                }
                Behavior::Charge { amount } => self.gain_charge(*amount, ev),
                Behavior::Summon { enemy, count } => {
                    for _ in 0..*count {
                        let unit = self.new_enemy(enemy);
                        ev.push(Event::Summoned { unit: unit.id, def: unit.def.clone(), by: id, side: loc.side });
                        self.battle.board.side_mut(loc.side).airlock.push(unit);
                    }
                }
            }
        }
    }

    /// Melee (front target) or cleave (every target). Enemies in a core zone hit the core.
    fn strike(&mut self, id: u32, loc: Loc, team: Team, all: bool, ev: &mut Events) {
        let attack = self.attack_value(id);
        if attack <= 0 {
            return;
        }
        if team == Team::Enemy && loc.zone == Zone::Core {
            self.hit_core(Some(id), attack, ev);
            return;
        }
        let board = &self.battle.board;
        let opposing = match team {
            Team::Crew => board.enemies(loc).as_slice(),
            Team::Enemy => board.crew(loc),
        };
        let take = if all { opposing.len() } else { 1 };
        let targets: Vec<u32> = opposing.iter().take(take).map(|u| u.id).collect();
        for target in targets {
            if self.lost() {
                return;
            }
            ev.push(Event::Attacked { attacker: id, target });
            self.hit_unit(target, attack, false, ev);
        }
    }

    // ---- round resolution (§7) ----

    pub(crate) fn end_turn(&mut self, ev: &mut Events) {
        // 1. Discard.
        let b = &mut self.battle;
        b.discard.append(&mut b.hand);
        ev.push(Event::RoundStarted { round: b.turn });

        // 2. Tick.
        for side in &mut self.battle.board.sides {
            let units = side
                .compartments
                .iter_mut()
                .flat_map(|c| c.crew.iter_mut().chain(c.enemies.iter_mut()))
                .chain(side.core_zone.iter_mut());
            for u in units {
                u.countdown = u.countdown.saturating_sub(1);
            }
        }

        // 3-4. Crew phase, then enemy phase, from a snapshot of board order.
        for team in [Team::Crew, Team::Enemy] {
            for id in self.battle.board.order(team) {
                match self.battle.board.unit(id) {
                    Some(u) if u.countdown == 0 => {}
                    _ => continue,
                }
                self.unit_act(id, ev);
                if self.lost() {
                    return;
                }
                if let Some(u) = self.battle.board.unit_mut(id) {
                    u.countdown = u.period;
                }
            }
        }

        self.advance(ev);
        self.arrive_waves(ev);
        self.board_airlocks(ev);
        self.upkeep(ev);
        self.check_victory(ev);
        if self.phase == Phase::Battle {
            self.start_turn(ev);
        }
    }

    /// 5. Advance: core outward on each side, front to back, one step each.
    fn advance(&mut self, ev: &mut Events) {
        let cap = self.config.enemy_slots as usize;
        let board = &mut self.battle.board;
        for side in Side::BOTH {
            for c in 0..=board.outermost() {
                let from = Loc { side, zone: Zone::Compartment(c) };
                if !board.crew(from).is_empty() {
                    continue;
                }
                let to = Loc { side, zone: if c == 0 { Zone::Core } else { Zone::Compartment(c - 1) } };
                let movers: Vec<u32> =
                    board.enemies(from).iter().filter(|u| !u.hold).map(|u| u.id).collect();
                for id in movers {
                    if to.zone != Zone::Core && board.enemies(to).len() >= cap {
                        break;
                    }
                    let i = board.enemies(from).iter().position(|u| u.id == id).expect("here");
                    let unit = board.enemies_mut(from).remove(i);
                    board.enemies_mut(to).push(unit);
                    ev.push(Event::Moved { unit: id, from, to });
                }
            }
        }
    }

    /// 6. Waves: timer, or early call when no enemy is anywhere.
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
        for (side, enemies) in [(Side::Port, &wave.port), (Side::Starboard, &wave.starboard)] {
            for def in enemies {
                let unit = self.new_enemy(def);
                ev.push(Event::Queued { unit: unit.id, def: unit.def.clone(), side });
                self.battle.board.side_mut(side).airlock.push(unit);
            }
        }
    }

    /// 7. Boarding: airlock queue into the outermost compartment while it has room.
    fn board_airlocks(&mut self, ev: &mut Events) {
        let cap = self.config.enemy_slots as usize;
        let board = &mut self.battle.board;
        let compartment = board.outermost();
        for side in Side::BOTH {
            let outer = Loc { side, zone: Zone::Compartment(compartment) };
            while !board.side(side).airlock.is_empty() && board.enemies(outer).len() < cap {
                let unit = board.side_mut(side).airlock.remove(0);
                ev.push(Event::Boarded { unit: unit.id, side, compartment });
                board.enemies_mut(outer).push(unit);
            }
        }
    }

    /// 8. Upkeep: growth, then core charge.
    fn upkeep(&mut self, ev: &mut Events) {
        let board = &mut self.battle.board;
        for loc in board.zone_locs() {
            for u in board.enemies_mut(loc) {
                if let Some(g) = &u.growth {
                    u.attack += g.attack;
                    u.hp += g.hp;
                    u.max_hp += g.hp;
                    ev.push(Event::Grew { unit: u.id, attack: u.attack, hp: u.hp });
                }
            }
        }
        self.gain_charge(self.config.charge_per_round, ev);
    }
}
