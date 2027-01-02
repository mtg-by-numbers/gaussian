//! `gx-scenario::run::engine::snapshot`: one read of a whole game, every
//! zone and object at once, for a harness that prints every fact rather
//! than checking one (the corpus adapter, docs/compliance.md). It writes
//! nothing the run reads: counters are counted as `observe` counts them.

mod printed;
mod read;
pub(super) use read::{resolve_dest, resolve_obj, source_slot};

use super::*;
use gx_state::event::{mana, tally};
use gx_state::zone::status;
use gx_view::derive::Buffer;

/// One object as the game holds it now.
#[derive(Clone, Debug, Default)]
pub struct ObjectRead {
    pub slot: usize,
    /// The handles whose card this slot holds now (CR 400.7: the card's).
    pub handles: Vec<String>,
    /// The object's current name after layer 1 (CR 201.2, 708.2), or `None`
    /// when it has none (a face-down object or an emblem).
    pub name: Option<String>,
    pub owner: u8,
    pub controller: u8,
    pub status: u16,
    pub damage: u32,
    /// Back face currently up (transforming or modal DFC, CR 712.9, 712.11).
    pub back_face: bool,
    /// Stack ability (`Slot.stack_source != 0`, CR 113.1).
    pub stack_ability: bool,
    /// Counter kinds by scenario name, nonzero only.
    pub counters: Vec<(String, u32)>,
    /// 02-signature card type, supertype and colour bits after the layers.
    pub types: u16,
    pub supertypes: u8,
    pub colours: u8,
    pub subtypes: Vec<String>,
    pub all_creature_types: bool,
    pub power: i16,
    pub toughness: i16,
    /// Printed planeswalker loyalty (CR 306.5b) or battle defense (CR 310.4a).
    pub printed_loyalty: Option<i16>,
    pub printed_defense: Option<i16>,
    /// Commander eligibility (CR 903.3) and unlimited-copy permission (CR 100.2a).
    pub can_be_commander: Option<bool>,
    pub unlimited_copies: Option<bool>,
}

impl ObjectRead {
    pub fn tapped(&self) -> bool {
        self.status & status::TAPPED != 0
    }
    pub fn flipped(&self) -> bool {
        self.status & status::FLIPPED != 0
    }
    pub fn sick(&self) -> bool {
        self.status & status::SICK != 0
    }
    pub fn token(&self) -> bool {
        self.status & status::TOKEN != 0
    }
    /// A copy of a spell on the stack (CR 707.10).
    pub fn copy(&self) -> bool {
        self.status & status::COPY != 0
    }
    pub fn face_down(&self) -> bool {
        self.status & (status::FACE_DOWN | status::PILE_DOWN) != 0
    }
    pub fn phased_out(&self) -> bool {
        self.status & status::PHASED_OUT != 0
    }
}

/// One seat as the game holds it now.
#[derive(Clone, Copy, Debug, Default)]
pub struct SeatRead {
    pub life: i32,
    pub left: bool,
    /// Whether the seat won the match that is over (CR 104.2).
    pub won: bool,
    pub drew_empty: bool,
    /// This turn's tallies (CR 305.2, 121, 601.2i).
    pub lands: u8,
    pub draws: u16,
    pub casts: u16,
    pub poison: u16,
    pub energy: u16,
    pub rad: u16,
    pub experience: u16,
    pub tickets: u16,
    /// The venture marker: its dungeon's card plus one, and the room from 0 (CR 309.4a).
    pub marker: (u16, u8),
    /// Mana units in the pool and raw mana pool cells (`gx_state::event::mana`).
    pub pool: u32,
    pub pool_cells: [u32; gx_state::event::mana::CELLS],
    /// The library's identity epoch: shuffles, effects that put cards back
    /// on it, and random-order bottom placements of several cards (see `Counts::epoch_of`).
    pub library_shuffles: u32,
}

/// A whole game, read once.
#[derive(Clone, Debug, Default)]
pub struct GameRead {
    pub seats: Vec<SeatRead>,
    /// Each zone's objects, top first: (zone, its seat for the per-seat zones).
    pub zones: Vec<(Zone, Option<u8>, Vec<ObjectRead>)>,
    pub turn: u32,
    pub active: u8,
    /// The step's scenario word (`dsl::STEPS`).
    pub step: &'static str,
    /// The pending decision: answering seat and kind word; `None` when the game is over.
    pub decision: Option<(u8, &'static str)>,
    /// Consecutive priority passes recorded in the open `Priority` frame.
    pub priority_passes: u8,
    /// Triggered abilities waiting to be put on the stack.
    pub pending_triggers: usize,
    /// Whether every waiting trigger has one controller and one ability, so
    /// the order they are put on the stack in changes nothing (CR 603.3b).
    pub pending_alike: bool,
    /// The seats of the queued extra turns, next turn first (CR 500.7).
    pub extra_turns: Vec<u8>,
}

impl CoreEngine {
    /// Re-binds every handle to its card's current object across zone changes
    /// (CR 400.7), for harnesses whose aliases name the physical card.
    pub fn rebind_handles(&mut self) {
        match &mut self.game {
            Some(Either::N2(g)) => g.rebind_handles(),
            Some(Either::N4(g)) => g.rebind_handles(),
            Some(Either::N8(g)) => g.rebind_handles(),
            None => {}
        }
    }

    /// What printed ability `n` (from 0) of `handle` names on its active face
    /// (CR 113.1, 602.1), optionally filtered to a mana type `0..6` (CR 106.1).
    pub fn printed_ability(
        &mut self,
        handle: &str,
        n: usize,
        producing: Option<u8>,
    ) -> super::Printed {
        match &mut self.game {
            Some(Either::N2(g)) => g.printed_ability(handle, n, producing),
            Some(Either::N4(g)) => g.printed_ability(handle, n, producing),
            Some(Either::N8(g)) => g.printed_ability(handle, n, producing),
            None => super::Printed::Missing,
        }
    }

    /// What the `n`-th ability (from 0) is that the first of `pair` has from the second (CR 113.10a).
    pub fn given_ability(
        &mut self,
        pair: (&str, &str),
        n: usize,
        producing: Option<u8>,
    ) -> super::Printed {
        match &mut self.game {
            Some(Either::N2(g)) => g.given_ability(pair, n, producing),
            Some(Either::N4(g)) => g.given_ability(pair, n, producing),
            Some(Either::N8(g)) => g.given_ability(pair, n, producing),
            None => super::Printed::Missing,
        }
    }

    /// The keyword special action printed line `n` (from 0) of `handle` names
    /// in its current state (CR 116.2b, 116.2f, 116.2h, 116.2k), or `None`.
    pub fn printed_special(&mut self, handle: &str, n: usize) -> Option<super::Special> {
        match &mut self.game {
            Some(Either::N2(g)) => g.printed_special(handle, n),
            Some(Either::N4(g)) => g.printed_special(handle, n),
            Some(Either::N8(g)) => g.printed_special(handle, n),
            None => None,
        }
    }

    /// Reads the whole current game; `None` before a setup.
    pub fn read(&mut self) -> Option<Result<GameRead, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.read()),
            Some(Either::N4(g)) => Some(g.read()),
            Some(Either::N8(g)) => Some(g.read()),
            None => None,
        }
    }

    /// Enables automatic mana payment (`verify::AUTOPAY`, CR 601.2g, 601.2h)
    /// in the store's seat header so mana windows tap mechanical battlefield
    /// sources automatically; preserved across checkpoints and replays.
    pub fn enable_autopay(&mut self) {
        match &mut self.game {
            Some(Either::N2(g)) => g.enable_autopay(),
            Some(Either::N4(g)) => g.enable_autopay(),
            Some(Either::N8(g)) => g.enable_autopay(),
            None => {}
        }
    }

    /// Whether the pending decision is a yes/no choice (`Topic::YesNo`,
    /// CR 603.5, 702.85a). `None` before a setup.
    pub fn yes_no_pending(&mut self) -> Option<Result<bool, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.yes_no_pending()),
            Some(Either::N4(g)) => Some(g.yes_no_pending()),
            Some(Either::N8(g)) => Some(g.yes_no_pending()),
            None => None,
        }
    }

    /// Whether the pending decision is an `Activate` cost choice for `seat`
    /// whose sole legal option is `handle` itself (e.g., cycling's forced
    /// self-discard cost, CR 702.29a). `None` before a setup.
    pub fn singleton_self_cost(&mut self, seat: u8, handle: &str) -> Option<Result<bool, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.singleton_self_cost(seat, handle)),
            Some(Either::N4(g)) => Some(g.singleton_self_cost(seat, handle)),
            Some(Either::N8(g)) => Some(g.singleton_self_cost(seat, handle)),
            None => None,
        }
    }

    /// Whether the pending decision is a yes/no choice (`Topic::YesNo`,
    /// CR 603.5, 702.85a) whose own source or sole offered object is
    /// `handle`. `None` before a setup.
    pub fn yes_no_accepts(&mut self, handle: &str) -> Option<Result<bool, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.yes_no_accepts(handle)),
            Some(Either::N4(g)) => Some(g.yes_no_accepts(handle)),
            Some(Either::N8(g)) => Some(g.yes_no_accepts(handle)),
            None => None,
        }
    }

    /// The current store as its canonical blob (12-state-blob); `None`
    /// before a setup.
    pub fn state_blob(&mut self) -> Option<Result<Vec<u8>, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.blob()),
            Some(Either::N4(g)) => Some(g.blob()),
            Some(Either::N8(g)) => Some(g.blob()),
            None => None,
        }
    }

    /// Saves and restores the game through its blob: the store is encoded,
    /// decoded into a fresh store that must encode to the same bytes, and
    /// swapped in; `derived` is zeroed and every view pulled again (D4).
    /// `NotImpl` when state outside the store is live (an `op ... may`
    /// waiting, a deferred concession); `Refused` when the round trip
    /// differs. `None` before a setup.
    pub fn checkpoint(&mut self) -> Option<Result<(), Refusal>> {
        gx_state::mutant::with(self.mutation.switch(), || match &mut self.game {
            Some(Either::N2(g)) => Some(g.checkpoint()),
            Some(Either::N4(g)) => Some(g.checkpoint()),
            Some(Either::N8(g)) => Some(g.checkpoint()),
            None => None,
        })
    }

    /// Adds the exact unique normal mana cost of `handle`'s face-0 spell to
    /// `seat`'s pool when that pool is empty (CR 601.2f, 601.2h; compliance
    /// profile `exact_unique_normal_cost`). Does nothing when the pool is
    /// non-empty or the spell has no unique normal mana cost. `None` before
    /// a setup.
    pub fn complete_cast_mana(
        &mut self,
        seat: u8,
        handle: &str,
        (face, modes): (u8, usize),
        x: Option<u32>,
    ) -> Option<Result<(), Refusal>> {
        gx_state::mutant::with(self.mutation.switch(), || match &mut self.game {
            Some(Either::N2(g)) => Some(g.complete_cast_mana(seat, handle, (face, modes), x)),
            Some(Either::N4(g)) => Some(g.complete_cast_mana(seat, handle, (face, modes), x)),
            Some(Either::N8(g)) => Some(g.complete_cast_mana(seat, handle, (face, modes), x)),
            None => None,
        })
    }
}

impl<G: Layout> Game<G> {
    fn enable_autopay(&mut self) {
        let off = core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, flags);
        if let Some(b) = self.g.regions().header.seat_fields.get_mut(off) {
            *b |= verify::AUTOPAY;
        }
        self.touched(None, None, facet::TURN | facet::CONTROL);
    }

    fn potential_pays(&mut self, seat: u8, pips: &gx_prog::spell::Pips) -> Result<bool, Refusal> {
        self.control(|g, d, log, env| {
            let mut cx =
                gx_core::control::Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            let mut s = gx_core::mana::Supply::of([0; gx_state::event::mana::CELLS]);
            gx_core::control::activate::potential_into(&mut cx, seat, &mut s);
            Ok(gx_core::mana::pays(&s, pips, 0))
        })
    }

    fn complete_cast_mana(
        &mut self,
        seat: u8,
        handle: &str,
        (face, modes): (u8, usize),
        x: Option<u32>,
    ) -> Result<(), Refusal> {
        use gx_prog::spell::FlexKind;
        use gx_view::ce::part::Program;
        let floating = self.pool_units(usize::from(seat)) > 0;
        let Ok(slot) = self.slot_of(handle) else {
            return Ok(());
        };
        let Some(s) = self.g.regions().slots.get(slot as usize).copied() else {
            return Ok(());
        };
        if s.status & status::FACE_DOWN != 0 {
            return Ok(());
        }
        let card = s.card;
        if self.prog.face(card, face).no_cost {
            return Ok(());
        }
        let Some(spell) = self.prog.spell(card, face) else {
            return Ok(());
        };
        // The other symbols than two-colour hybrids have no one normal cost.
        let flex: Vec<_> = self.prog.flex_pips(card, face).to_vec();
        if flex.iter().any(|p| p.kind != FlexKind::Hybrid) {
            return Ok(());
        }
        let extra_modes = modes.saturating_sub(1);
        let surcharge = if extra_modes > 0 {
            Some(self.prog.mode_pick(spell.routine).surcharge)
        } else {
            None
        };
        let Some((units, pips)) = unique_normal_pips(&spell, extra_modes, surcharge, x) else {
            return Ok(());
        };
        if flex.is_empty() && units.iter().all(|&n| n == 0) {
            return Ok(());
        }
        let Some(units) = self.least_missing(seat, (units, pips), &flex, floating)? else {
            return Ok(());
        };
        if !flex.is_empty() && self.prog.has_mana_spent() {
            return Err(not_impl(
                "which colour pays a hybrid symbol, where a card asks what was spent",
            ));
        }
        self.add_mana_units(seat, units)?;
        self.control(|g, d, log, env| {
            let mut cx =
                gx_core::control::Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            gx_core::control::priority::after_injected(&mut cx)
        })
    }

    /// What `seat` lacks of the cost `units` (`pips` without its generic part) with the two-colour hybrid
    /// symbols `flex`. Either colour pays one (CR 107.4e): `None` where one choice of halves can be paid.
    /// Else the choice that lacks least, of equals the one with the most first colours at the front.
    fn least_missing(
        &mut self,
        seat: u8,
        (units, pips): ([u8; mana::TYPES], gx_prog::spell::Pips),
        flex: &[gx_prog::spell::FlexPip],
        floating: bool,
    ) -> Result<Option<[u8; mana::TYPES]>, Refusal> {
        let mut least: Option<[u8; mana::TYPES]> = None;
        for halves in 0..1u32 << flex.len().min(8) {
            let (mut units, mut pips) = (units, pips);
            for (i, p) in flex.iter().enumerate() {
                let half = usize::from(if halves >> i & 1 == 0 { p.a } else { p.b });
                units[half] += 1;
                pips[half] += 1;
            }
            if self.potential_pays(seat, &pips)? {
                return Ok(None);
            }
            let missing = if floating {
                let Some(missing) = self.missing_units(seat, units) else {
                    return Ok(None);
                };
                missing
            } else {
                units
            };
            let sum = |u: &[u8; mana::TYPES]| u.iter().map(|&n| u32::from(n)).sum::<u32>();
            if least.is_none_or(|l| sum(&missing) < sum(&l)) {
                least = Some(missing);
            }
        }
        Ok(least)
    }

    fn blob(&mut self) -> Result<Vec<u8>, Refusal> {
        let mut out = vec![0u8; G::MAX_BYTES];
        let n = self
            .g
            .encode(&mut out)
            .map_err(|e| refused(format!("encoding the store: {e:?}")))?;
        out.truncate(n);
        Ok(out)
    }

    fn checkpoint(&mut self) -> Result<(), Refusal> {
        if self.may.is_some() || self.deferred != 0 {
            return Err(not_impl("harness state outside the store is open"));
        }
        let saved = self.blob()?;
        let mut restored = G::fresh();
        restored
            .decode(&saved)
            .map_err(|e| refused(format!("decoding the blob: {e:?}")))?;
        let mut again = vec![0u8; G::MAX_BYTES];
        let n = restored
            .encode(&mut again)
            .map_err(|e| refused(format!("encoding the restored store: {e:?}")))?;
        if again[..n] != saved[..] {
            return Err(refused("the restored store encodes to other bytes"));
        }
        self.g = restored;
        *self.d = *G::fresh_derived();
        super::views::pull_all(self).map_err(refused)
    }

    /// Whether the pending decision is a yes/no choice (`Topic::YesNo`).
    fn yes_no_pending(&mut self) -> Result<bool, Refusal> {
        use gx_core::control::{DecisionKind, Topic};
        let Some(dec) = self.pending()? else {
            return Ok(false);
        };
        Ok(dec.kind == DecisionKind::Choose && dec.topic == Topic::YesNo)
    }

    /// Whether the pending decision is an `Activate` cost choice for `seat`
    /// whose sole legal option is `handle` itself (CR 702.29a).
    fn singleton_self_cost(&mut self, seat: u8, handle: &str) -> Result<bool, Refusal> {
        use gx_core::control::{DecisionKind, FrameKind, Topic, frame_at};
        use gx_core::legal::{class, code, operand::OBJECT_BASE};
        let Some(dec) = self.pending()? else {
            return Ok(false);
        };
        if dec.kind != DecisionKind::Choose
            || dec.topic != Topic::Permanent
            || dec.answerer != seat
            || dec.count != 1
        {
            return Ok(false);
        }
        let is_activate = {
            let r = self.g.regions();
            frame_at(r.frames, r.control.used, dec.frame)
                .is_some_and(|f| f.kind == FrameKind::Activate)
        };
        if !is_activate {
            return Ok(false);
        }
        let Some(slot) = self.live_slot(handle).or_else(|| self.follow(handle)) else {
            return Ok(false);
        };
        self.listed(code(class::CHOOSE, OBJECT_BASE + slot as u32))
    }

    /// Whether the pending decision is a yes/no choice (`Topic::YesNo`,
    /// CR 603.5, 702.85a) whose own source or sole offered object is `handle`.
    fn yes_no_accepts(&mut self, handle: &str) -> Result<bool, Refusal> {
        use gx_core::control::{DecisionKind, Topic};
        let Some(dec) = self.pending()? else {
            return Ok(false);
        };
        if dec.kind != DecisionKind::Choose || dec.topic != Topic::YesNo {
            return Ok(false);
        }
        let Some(slot) = self.live_slot(handle).or_else(|| self.follow(handle)) else {
            return Ok(false);
        };
        let r = self.g.regions();
        let Some(res) = resolve_dest(r.frames, r.control.used, dec.frame) else {
            return Ok(false);
        };
        let Some(obj) = resolve_obj(r.frames, res) else {
            return Ok(false);
        };
        Ok(source_slot(r.slots, obj) == Some(slot)
            || sole_object_target(r.slots, r.targets, obj) == Some(slot)
            || sole_set0_slot(r.frames, r.free, r.slots.len(), res) == Some(slot))
    }

    fn read(&mut self) -> Result<GameRead, Refusal> {
        let pending = self.pending()?;
        let priority_passes = self.priority_passes(pending);
        let decision = pending.map(|d| (d.answerer, super::observe::kind_name(d.kind)));
        let by_slot = self.handles_by_slot();
        let mut zones = Vec::new();
        for s in 0..self.seats {
            for z in [
                Zone::Library,
                Zone::Hand,
                Zone::Graveyard,
                Zone::AttractionDeck,
                Zone::Junkyard,
            ] {
                zones.push((z, Some(s), self.zone_read(z, usize::from(s), &by_slot)?));
            }
        }
        for z in [Zone::Battlefield, Zone::Stack, Zone::Exile, Zone::Command] {
            zones.push((z, None, self.zone_read(z, 0, &by_slot)?));
        }
        let r = self.g.regions();
        let [left, won] = [4, 5].map(|i| r.header.seat_fields[i]);
        let seats = (0..usize::from(self.seats))
            .map(|i| {
                let s = &r.seats[i];
                let h = &r.history[i];
                let pool_cells =
                    core::array::from_fn(|j| gx_state::event::mana::cell(&s.mana_pool, j));
                let pool = pool_cells
                    .iter()
                    .map(|&c| u32::from(gx_state::event::mana::count(c)))
                    .sum();
                SeatRead {
                    life: s.life,
                    left: left & (1 << i) != 0,
                    won: won & (1 << i) != 0,
                    drew_empty: s.flags & zone::DREW_EMPTY != 0 || self.log.drew_empty_lost(i),
                    lands: s.lands_played,
                    draws: h[tally::DRAWS],
                    casts: h[tally::CASTS],
                    poison: s.poison,
                    energy: s.energy,
                    rad: s.rad,
                    experience: r.seat_facts.get(i).map_or(0, |f| f.experience),
                    tickets: r.seat_facts.get(i).map_or(0, |f| f.tickets),
                    marker: (r.seat_facts.get(i)).map_or((0, 0), |f| (f.dungeon, f.room)),
                    pool,
                    pool_cells,
                    library_shuffles: self.log.epoch_of(i),
                }
            })
            .collect::<Vec<_>>();
        let pending_triggers = (0..r.pending.len())
            .filter(|&i| !zone::bit(r.pending_free, i))
            .count();
        let mut waiting = (0..r.pending.len())
            .filter(|&i| !zone::bit(r.pending_free, i))
            .filter_map(|i| r.pending.get(i));
        let pending_alike = waiting.next().is_none_or(|a| {
            waiting
                .all(|b| (b.ability, b.controller, b.flags) == (a.ability, a.controller, a.flags))
        });
        let (turn, active, cursor) = (
            r.turn_plan.turn_no,
            r.turn_plan.active,
            usize::from(r.turn_plan.cursor),
        );
        let q = &r.turn_plan;
        let extra_turns = (0..usize::from(q.n_extra())).map(|i| q.extra_turns[2 * i]);
        Ok(GameRead {
            seats,
            zones,
            turn,
            active,
            step: dsl::STEPS.get(cursor).copied().unwrap_or("?"),
            decision,
            priority_passes,
            pending_triggers,
            pending_alike,
            extra_turns: extra_turns.collect(),
        })
    }

    fn zone_read(
        &mut self,
        z: Zone,
        seat: usize,
        by_slot: &BTreeMap<usize, Vec<String>>,
    ) -> Result<Vec<ObjectRead>, Refusal> {
        let zn = self.zone_number(z, seat);
        let slots: Vec<u16> = {
            let r = self.g.regions();
            let left = zone::left_seats(&r.header.seat_fields);
            // CR 800.4a: an ability that only finishes its text (608.2m) is no object on the stack.
            let there = |i: &u16| !zone::ceased(&r.slots[usize::from(*i)], r.n, left);
            let all = zone::segment(r.order, r.zones, r.index, zn).iter();
            all.copied().filter(there).collect()
        };
        gx_view::chars::pull(&*self.g, &mut *self.d, &self.prog, &mut *self.walk)
            .map_err(|e| refused(format!("chars pull failed: {e:?}")))?;
        let mut out = Vec::with_capacity(slots.len());
        for sl in slots {
            let si = usize::from(sl);
            let s = self.g.regions().slots[si];
            let v = self.d.view();
            let e = gx_view::chars::get(&v, si);
            let mut o = ObjectRead {
                slot: si,
                handles: by_slot.get(&si).cloned().unwrap_or_default(),
                owner: s.owner(),
                controller: e.map_or(s.owner(), |e| e.controller()),
                status: s.status,
                damage: u32::from(s.damage),
                ..ObjectRead::default()
            };
            if let Some(e) = e {
                o.name = (e.name != 0)
                    .then(|| self.prog.name_of(e.name).map(str::to_string))
                    .flatten();
                o.types = gx_view::chars::types(&e);
                o.supertypes = gx_view::sba_cand::supertypes(&e);
                o.colours = gx_view::chars::colours(&e);
                o.power = gx_view::chars::power(&v, si).unwrap_or(0);
                o.toughness = gx_view::chars::toughness(&v, si).unwrap_or(0);
                o.subtypes = gx_view::chars::subtypes(&self.prog, &e)
                    .iter()
                    .filter(|&&id| id != 0)
                    .filter_map(|&id| self.prog.subtype_name(id).map(str::to_string))
                    .collect();
                o.all_creature_types = e.flags & gx_view::chars::ch_flag::ALL_CREATURE_TYPES != 0;
            }
            self.fill_object_extras(sl, s, &mut o)?;
            out.push(o);
        }
        Ok(out)
    }
}

/// The sole live object target of stack object `obj`, when it has exactly one.
fn sole_object_target(slots: &[StoreSlot], targets: &[ObjRef], obj: ObjRef) -> Option<usize> {
    use gx_state::event::stack_word;
    let (first, n) = stack_word::run(slots.get(usize::from(obj.slot))?.targets_at)?;
    let mut sole = None;
    for &t in targets.get(first..first + n.min(8))? {
        let raw = t.to_u32();
        if raw < gx_core::exec::SEAT_LIMIT || raw == stack_word::UNCHOSEN {
            continue;
        }
        let Some(si) = store::resolve(slots, t) else {
            continue;
        };
        if sole.replace(usize::from(si)).is_some() {
            return None;
        }
    }
    sole
}

/// The answer that keeps the target already at the open new-targets `Cast`
/// frame `f`'s cursor (CR 115.7c-d, 707.10c): `None` outside a new-targets
/// decision where the target may be left as it is (or when nothing was chosen
/// there), `Some(Some(code))` for a seat or live object's `CHOOSE` operand,
/// and `Some(None)` when the old target object has left its zone (CR 400.7).
pub(super) fn copy_kept_target(
    frames: &[u8],
    slots: &[StoreSlot],
    targets: &[ObjRef],
    f: gx_core::control::FrameRef,
) -> Option<Option<u32>> {
    use core::mem::offset_of;
    use gx_core::control::cast::{flag, stage};
    use gx_state::event::stack_word;
    use gx_state::store::d05_cast_resolve::CastFrame;
    if f.kind != gx_core::control::FrameKind::Cast || f.pc != stage::TARGETS {
        return None;
    }
    let at = usize::from(f.at);
    let flags = *frames.get(at + offset_of!(CastFrame, flags))?;
    if flags & flag::NEW_TARGETS == 0 || flags & flag::MUST_CHANGE != 0 {
        return None;
    }
    let obj_at = at + offset_of!(CastFrame, obj);
    let obj = ObjRef::from_u32(u32::from_le_bytes(
        frames.get(obj_at..obj_at + 4)?.try_into().ok()?,
    ));
    let cursor = usize::from(*frames.get(at + offset_of!(CastFrame, cursor))?);
    let si = store::resolve(slots, obj)?;
    let s = slots.get(usize::from(si))?;
    let (first, n) = stack_word::run(s.targets_at)?;
    let t = *targets.get(first + cursor).filter(|_| cursor < n)?;
    let raw = t.to_u32();
    if raw == stack_word::UNCHOSEN {
        return None;
    }
    if raw < gx_core::exec::SEAT_LIMIT {
        return Some(Some(raw));
    }
    Some(store::resolve(slots, t).map(|ti| gx_core::legal::operand::OBJECT_BASE + u32::from(ti)))
}

/// The sole live slot in `s0` of `res`'s set tail (cascade, discover, explore,
/// madness, rebound, suspend, siege), when `s0` holds exactly one live object.
fn sole_set0_slot(
    frames: &[u8],
    free: &[u32],
    slot_count: usize,
    res: gx_core::control::FrameRef,
) -> Option<usize> {
    use gx_state::event::emit::set_tail;
    use gx_state::store::d04_control_stack::FrameResolve;
    if !gx_core::control::resolve::has_tail(res) {
        return None;
    }
    let tail = usize::from(res.at) + FrameResolve::SIZE;
    let k = *frames.get(tail + set_tail::K)?;
    if k == 0 {
        return None;
    }
    let len = slot_count / 8;
    let s0 = frames.get(tail + set_tail::SETS..tail + set_tail::SETS + len)?;
    let mut sole = None;
    for (bi, &byte) in s0.iter().enumerate() {
        let mut m = byte;
        while m != 0 {
            let bit = m.trailing_zeros() as usize;
            m &= m - 1;
            let si = bi * 8 + bit;
            if si < slot_count && !zone::bit(free, si) && sole.replace(si).is_some() {
                return None;
            }
        }
    }
    sole
}

/// Exact mana pool units (`[W, U, B, R, G, C]`) and cost pips for a spell's
/// normal cost when it has one unique mana breakdown (CR 601.2f, 601.2h):
/// WUBRG pips, colourless for `{C}` and generic pips (plus announced `x` when
/// `spell.x`), mandatory additional mana and multi-mode surcharges. `None` for
/// snow pips, unannounced `{X}`, or overflow past one `AddMana` event's u8 cap.
pub(super) fn unique_normal_pips(
    spell: &gx_prog::spell::Spell<'_>,
    extra_modes: usize,
    surcharge: Option<gx_prog::spell::Pips>,
    x: Option<u32>,
) -> Option<([u8; gx_state::event::mana::TYPES], gx_prog::spell::Pips)> {
    use gx_prog::spell::{GENERIC, SNOW};
    if spell.x != 0 && x.is_none() {
        return None;
    }
    let mut sum = [0u32; 8];
    for (s, (&c, &a)) in sum.iter_mut().zip(spell.cost.iter().zip(&spell.additional)) {
        *s = u32::from(c) + u32::from(a);
    }
    if let Some(sur) = surcharge {
        let k = u32::try_from(extra_modes).ok()?;
        for (s, &p) in sum.iter_mut().zip(&sur) {
            *s = s.checked_add(u32::from(p).checked_mul(k)?)?;
        }
    }
    if sum[SNOW] > 0 {
        return None;
    }
    let mut generic = sum[GENERIC];
    if spell.x != 0
        && let Some(xv) = x
    {
        generic = generic.checked_add(xv.checked_mul(u32::from(spell.x))?)?;
    }
    let c = sum[5].checked_add(generic)?;
    let units = [
        u8::try_from(sum[0]).ok()?,
        u8::try_from(sum[1]).ok()?,
        u8::try_from(sum[2]).ok()?,
        u8::try_from(sum[3]).ok()?,
        u8::try_from(sum[4]).ok()?,
        u8::try_from(c).ok()?,
    ];
    let pips = [
        units[0],
        units[1],
        units[2],
        units[3],
        units[4],
        u8::try_from(sum[5]).ok()?,
        0,
        u8::try_from(generic).ok()?,
    ];
    Some((units, pips))
}

#[cfg(test)]
fn unique_normal_mana(
    spell: &gx_prog::spell::Spell<'_>,
    extra_modes: usize,
    surcharge: Option<gx_prog::spell::Pips>,
    x: Option<u32>,
) -> Option<[u8; gx_state::event::mana::TYPES]> {
    unique_normal_pips(spell, extra_modes, surcharge, x).map(|(u, _)| u)
}

#[cfg(test)]
mod tests {
    use super::unique_normal_mana;
    use gx_prog::spell::Spell;

    #[test]
    fn unique_normal_mana_maps_pips_and_rejects_ambiguous_costs() {
        let jab = Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 0],
            ..Spell::EMPTY
        };
        assert_eq!(
            unique_normal_mana(&jab, 0, None, None),
            Some([0, 0, 0, 1, 0, 0])
        );

        let bear = Spell {
            cost: [0, 0, 0, 0, 1, 0, 0, 1],
            ..Spell::EMPTY
        };
        assert_eq!(
            unique_normal_mana(&bear, 0, None, None),
            Some([0, 0, 0, 0, 1, 1])
        );

        let colourless_and_addl = Spell {
            cost: [0, 0, 0, 0, 0, 1, 0, 2],
            additional: [1, 0, 0, 0, 0, 0, 0, 1],
            ..Spell::EMPTY
        };
        assert_eq!(
            unique_normal_mana(&colourless_and_addl, 0, None, None),
            Some([1, 0, 0, 0, 0, 4])
        );

        let snow = Spell {
            cost: [0, 0, 0, 0, 0, 0, 1, 0],
            ..Spell::EMPTY
        };
        assert_eq!(unique_normal_mana(&snow, 0, None, None), None);

        let x_spell = Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 0],
            x: 1,
            ..Spell::EMPTY
        };
        assert_eq!(unique_normal_mana(&x_spell, 0, None, None), None);
        assert_eq!(
            unique_normal_mana(&x_spell, 0, None, Some(3)),
            Some([0, 0, 0, 1, 0, 3])
        );

        let modal = Spell {
            cost: [0, 0, 1, 0, 0, 0, 0, 1],
            ..Spell::EMPTY
        };
        let sur = [0, 0, 1, 0, 0, 0, 0, 1];
        assert_eq!(
            unique_normal_mana(&modal, 2, Some(sur), None),
            Some([0, 0, 3, 0, 0, 3])
        );
    }
}
