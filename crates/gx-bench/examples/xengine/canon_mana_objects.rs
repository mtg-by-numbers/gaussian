//! Mana abilities whose cost takes other objects: "Sacrifice a creature: Add
//! one mana of any color", "`{T}`, Tap an untapped creature you control: ..."
//! (D-XPAR1; CR 605.1a, 602.2b; `canon.rs` grain rule 2).
//!
//! The source is one candidate however often it is activated. One without
//! `{T}` offers the plan one alternative per number of activations and choice
//! of their types ([`SlotYield::repeat`](super::multi::SlotYield::repeat)), the
//! fewest activations first; [`ABIL_REPEAT`] marks such an alternative, and
//! `repeat_steps` turns a chosen one back into its activations.
//!
//! Which objects such a cost takes is no decision: `object_pick` answers by the
//! contract's rule and writes a `G` record, so that a trace says how many picks
//! were made this way and not compared.

use core::mem::offset_of;

use gx_core::control::activate::{self, object_reps};
use gx_core::control::cast::autopay::plan::{Cand as PlanCand, MAX_CANDS, Yield};
use gx_core::control::choose;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, FrameKind, Topic, frame_at};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::{REF_NONE, unpack};
use gx_prog::filter::Filter;
use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::{EmitStore, mana as unit};
use gx_state::journal::NoJournal;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_view::ce::part::Program;

use super::multi::{MAX_ALTS, SlotYield};
use super::tap_once::{self, Taken};
use super::{CanonSession, gives_up_self, sacrifices_alone};
use crate::canon_adapter::St;
use crate::canon_state::CountingRng;

/// The ability index of an alternative made of several activations.
pub(super) const ABIL_REPEAT: u8 = 252;

/// Whether `ab` is a mana ability that costs no mana and takes other objects,
/// or counters of its own source: it can be activated as often as they last.
/// One that sacrifices is admitted only when `sacrifice` is set (the second
/// pass, CR 601.2g).
pub(super) fn object_cost(ab: &Ability<'_>, sacrifice: bool) -> bool {
    let sacrifices = |k| matches!(k, leg::SACRIFICE | leg::SACRIFICE_OTHER);
    let takes = |k| {
        matches!(
            k,
            leg::TAP_UNTAPPED
                | leg::DISCARD
                | spell_legs::EXILE_FROM_GRAVEYARD
                | spell_legs::FORAGE
                | leg::REMOVE_COUNTERS_SELF
        ) || (sacrifice && sacrifices(k))
    };
    ab.mana
        && ab.cost == [0; 8]
        && ab.costs.iter().any(|l| takes(l.kind))
        && ab
            .costs
            .iter()
            .all(|l| takes(l.kind) || matches!(l.kind, leg::REQUIRES_CONTROL | leg::ONCE_PER_TURN))
}

impl<P: Program> CanonSession<'_, P> {
    /// How often `seat` can pay the objects `ab` of `slot` takes now; `taken`
    /// gets the refs of the permanents it could tap or sacrifice.
    pub(super) fn object_reps(
        &mut self,
        seat: u8,
        slot: u16,
        ab: &Ability<'_>,
        taken: &mut Taken,
    ) -> u8 {
        let mut slots = [0u16; tap_once::MAX_TAPPED];
        let mut n = 0;
        let mut env = Env::new(&mut self.rng, self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(self.g, self.d, &mut log, &mut env);
        let reps = object_reps(&mut cx, seat, slot, ab, |kind, s| {
            taken.gives = kind != leg::TAP_UNTAPPED;
            if let Some(to) = slots.get_mut(n) {
                (*to, n) = (s, n + 1);
            }
        });
        for &s in &slots[..n] {
            if let Some(r) = self.refs.ref_of(self.g, s) {
                taken.set.push(r);
            }
        }
        // One Food pays a forage as three cards do (CR 701.61a); one that cannot be paid is no
        // candidate (`forages`).
        let forage = ab.costs.iter().any(|l| l.kind == spell_legs::FORAGE);
        reps.max(u8::from(forage))
    }

    /// Whether `seat` can pay the forage leg of `ab`, if it has one, in the payment being
    /// planned: three cards of the graveyard, or a Food the ability paid for does not itself
    /// give up as its cost (CR 701.61a, 602.2b, 701.21a). The engine lists the ability either way.
    pub(super) fn forages(&mut self, seat: u8, slot: u16, ab: &Ability<'_>) -> bool {
        let Some(l) = ab.costs.iter().find(|l| l.kind == spell_legs::FORAGE) else {
            return true;
        };
        let kept = self.window_gives_up();
        let mut env = Env::new(&mut self.rng, self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(self.g, self.d, &mut log, &mut env);
        let as_leg = |kind| [Leg { kind, ..*l }];
        let (cards, foods) = (
            [Leg {
                filter: Filter::ANY,
                ..as_leg(spell_legs::EXILE_FROM_GRAVEYARD)[0]
            }],
            as_leg(leg::SACRIFICE),
        );
        let of = |costs| Ability {
            mana: true,
            costs,
            ..Ability::default()
        };
        let mut food = false;
        object_reps(&mut cx, seat, slot, &of(&foods[..]), |_, s| {
            food |= Some(s) != kept;
        });
        food || object_reps(&mut cx, seat, slot, &of(&cards[..]), |_, _| {}) > 0
    }

    /// The permanent whose ability the window being planned pays for, when that ability's cost
    /// gives it up.
    fn window_gives_up(&mut self) -> Option<u16> {
        let d = self.mana_plan.pays_for?;
        let r = EmitStore::regions(self.g);
        let f = frame_at(r.frames, r.control.used, d.frame)?;
        let read = |off: usize| r.frames.get(usize::from(f.at) + off).copied();
        let word = |off: usize| Some(u16::from_le_bytes([read(off)?, read(off + 1)?]));
        if f.kind != FrameKind::Activate
            || read(offset_of!(CastFrame, flags))? & activate::flag::COST_ONLY != 0
        {
            return None;
        }
        let ab = self
            .book
            .ability_by_routine(word(offset_of!(CastFrame, ability))?)?;
        // The slot is the low half of the object word.
        gives_up_self(&ab)
            .then(|| word(offset_of!(CastFrame, obj)))
            .flatten()
    }

    /// Remembers that `code`, the step about to be taken in payment window `d`,
    /// activates a mana ability that takes objects.
    pub(crate) fn note_taking(&mut self, d: &Decision, code: u32) {
        self.mana_plan.taking = None;
        if let Action::Mana { slot, ability } = decode(code) {
            self.note_units(d, (slot, ability));
        }
        if let Action::Mana { slot, ability } = decode(code)
            && self
                .slot_ability(slot, ability)
                .is_some_and(|ab| object_cost(&ab, true))
        {
            let source = self.refs.ref_of(self.g, slot).unwrap_or(REF_NONE);
            self.mana_plan.taking = Some((d.frame, source));
        }
    }

    /// Whether `d` asks for an object the payment step just taken costs, or for
    /// the type of a unit it adds (`canon_mana_each.rs`): a pick
    /// of the activation's own frame, not of the spell or ability being paid
    /// for, whose cost picks are decisions.
    pub(crate) fn taking_objects(&mut self, d: &Decision) -> bool {
        if self.choosing_units(d) {
            return true;
        }
        let r = EmitStore::regions(self.g);
        self.mana_plan.taking.is_some_and(|t| t.0 != d.frame)
            && d.kind == DecisionKind::Choose
            && d.topic == Topic::Permanent
            && frame_at(r.frames, r.control.used, d.frame).is_some_and(|f| {
                // Several objects are picked in a list over the activation (CR 602.2b).
                let f = choose::several::paid_by(r.frames, r.control.used, f).unwrap_or(f);
                f.kind == FrameKind::Activate && self.mana_plan.taking.is_some_and(|t| t.0 != f.at)
            })
    }

    /// The object a mana ability's cost takes next in a payment (`canon.rs`
    /// grain rule 2): the lowest ref on offer that is no source the plan has
    /// still to activate, else the lowest on offer. Writes the `G` record.
    pub(crate) fn object_pick(&mut self, d: &Decision, codes: &[u32]) -> Option<u16> {
        if !self.taking_objects(d) {
            return None;
        }
        if self.choosing_units(d) {
            return self.unit_pick(codes);
        }
        let source = self.mana_plan.taking?.1;
        self.encode_choose_options(d, codes)?;
        let p = &self.mana_plan;
        let waits =
            |r: u16| (0..usize::from(p.len)).any(|i| p.used & (1 << i) == 0 && p.refs[i] == r);
        let (taken, native) = self
            .cands
            .iter()
            .map(|c| (unpack(c.code).a, c.native_idx))
            .min_by_key(|&(r, _)| (waits(r), r))?;
        let line = format!(
            "G\t{}\t{}\t{}\t{source}\t{taken}",
            self.out.game_idx, self.k, d.answerer
        );
        self.out.pay_line(&line);
        Some(native)
    }

    /// The mana abilities of the source in `slot` a plan can use, those with
    /// `{T}` first: the offered ones, and any that sacrifices the source, which
    /// the engine offers only once the source is tapped if both are needed.
    pub(super) fn mana_abilities(&mut self, slot: u16, codes: &[u32]) -> ([u8; MAX_ALTS], usize) {
        let (mut out, mut n) = ([0u8; MAX_ALTS], 0);
        let offered = |i: u8| {
            let of = |&c: &u32| matches!(decode(c), Action::Mana { slot: s, ability } if s == slot && ability == i);
            codes.iter().any(of)
        };
        for tap in [true, false] {
            for i in 0..=u8::MAX {
                let Some(ab) = self.slot_ability(slot, i) else {
                    break;
                };
                if ab.tap == tap
                    && (offered(i) || sacrifices_alone(&ab))
                    && let Some(to) = out.get_mut(n)
                {
                    (*to, n) = (i, n + 1);
                }
            }
        }
        (out, n)
    }

    /// Makes `cy`, the yields of the source in `slot`, count both a tap and the
    /// sacrifice after it (CR 601.2g, 605.1a).
    pub(super) fn after_tap(
        &mut self,
        (seat, slot, admit): (u8, u16, u128),
        codes: &[u32],
        cy: &mut SlotYield,
    ) {
        let (abils, n) = self.mana_abilities(slot, codes);
        for &i in &abils[..n] {
            let Some(ab) = self.slot_ability(slot, i) else {
                continue;
            };
            let alone = sacrifices_alone(&ab);
            if alone && !cy.noted(i) {
                let Some(y) = self.read_yield(seat, slot, &ab, admit) else {
                    continue;
                };
                cy.note(i, Some(y));
            }
            cy.legs(i, ab.tap, alone);
        }
        cy.tap_then_sacrifice();
    }

    /// Writes the activations of each chosen [`ABIL_REPEAT`] candidate to `out`
    /// as `(ref, ability)`, takes it out of `chosen`, and returns how many there
    /// are: an ability makes the units of its own type. `None` when they do not
    /// add up or do not fit.
    pub(super) fn repeat_steps(
        &mut self,
        (seat, admit): (u8, u128),
        codes: &[u32],
        cands: &[PlanCand],
        chosen: &mut [bool],
        out: &mut [(u16, u8); MAX_CANDS],
    ) -> Option<usize> {
        let mut k = 0;
        for (c, on) in cands.iter().zip(chosen).filter(|(_, on)| **on) {
            let Yield::Fixed {
                mut words,
                len,
                abil,
            } = c.yield_
            else {
                continue;
            };
            if abil != ABIL_REPEAT {
                continue;
            }
            *on = false;
            let owed = &mut words[..usize::from(len)];
            let slot = codes.iter().find_map(|&code| match decode(code) {
                Action::Mana { slot, .. } => {
                    let r = self.refs.ref_of(self.g, slot).map(u32::from);
                    (r == Some(c.key)).then_some(slot)
                }
                _ => None,
            })?;
            let (abils, n) = self.mana_abilities(slot, codes);
            for &ability in &abils[..n] {
                let Some(ab) = self.slot_ability(slot, ability) else {
                    continue;
                };
                let Some(y) = self.linear_yield(seat, slot, &ab, admit) else {
                    continue;
                };
                let (key, each) = (unit::key_of(y.words[0]), unit::count(y.words[0]));
                let Some(w) = owed
                    .iter_mut()
                    .find(|w| unit::count(**w) > 0 && unit::key_of(**w) == key)
                else {
                    continue;
                };
                for _ in 0..unit::count(*w) / each.max(1) {
                    *out.get_mut(k)? = (u16::try_from(c.key).ok()?, ability);
                    k += 1;
                }
                *w = 0;
            }
            if owed.iter().any(|&w| unit::count(w) > 0) {
                return None;
            }
        }
        Some(k)
    }
}

#[cfg(test)]
#[path = "canon_mana_objects_tests.rs"]
mod tests;
