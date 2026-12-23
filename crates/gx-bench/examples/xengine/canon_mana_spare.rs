//! Sources a payment plan need not read (D-XPAR1; `canon.rs` grain rule 2).
//!
//! A plan holds at most [`MAX_CANDS`] sources. A late board can offer more,
//! most of them the same few cards (basic lands, Treasures). Of sources that
//! are the same in everything the plan reads, the best set takes the lowest
//! refs, and never more of them than the cost has pips: the others are spare.

use gx_core::chosen::chosen_colour;
use gx_core::control::cast::autopay::plan::MAX_CANDS;
use gx_core::legal::operand::{Action, decode};
use gx_state::event::EmitStore;
use gx_view::ce::part::Program;
use gx_view::sba_cand::counter;

use super::CanonSession;

/// Most sources one window reads; past that none is spare.
const MAX_SOURCES: usize = 128;

/// What the plan reads of one source.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Kind {
    card: u16,
    face: u8,
    creature: bool,
    colour: Option<u8>,
    /// The offered abilities, by number and routine.
    abilities: u64,
}

/// The slots to leave out of a plan.
pub(super) struct Spare {
    slots: [u16; MAX_SOURCES],
    n: usize,
}

impl Spare {
    pub(super) fn has(&self, slot: u16) -> bool {
        self.slots[..self.n].contains(&slot)
    }
}

impl<P: Program> CanonSession<'_, P> {
    /// The spare sources of a window that offers `codes` for `pips`: none while
    /// all fit, and none in a trial, where a tap may add more for one than for
    /// another like it. Caller must have pulled `chars` on `self.d`.
    pub(super) fn spare_sources(&mut self, codes: &[u32], pips: &[u8; 8]) -> Spare {
        let mut spare = Spare {
            slots: [0; MAX_SOURCES],
            n: 0,
        };
        let mut all = [(u16::MAX, u16::MAX, None::<Kind>); MAX_SOURCES];
        let mut n = 0;
        for &c in codes {
            let Action::Mana { slot, ability } = decode(c) else {
                continue;
            };
            if n == 0 || all[n - 1].0 != slot {
                let Some(r) = self.refs.ref_of(self.g, slot) else {
                    return spare;
                };
                let kind = self.kind_of(slot);
                let Some(to) = all.get_mut(n) else {
                    return spare;
                };
                (*to, n) = ((slot, r, kind), n + 1);
            }
            let routine = self
                .slot_ability(slot, ability)
                .map_or(0, |a| a.effect.routine);
            if let Some(k) = &mut all[n - 1].2 {
                let word = u64::from(ability) << 16 | u64::from(routine);
                k.abilities = (k.abilities ^ (word + 1)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        if n <= MAX_CANDS || self.mana_plan.trial.is_some() {
            return spare;
        }
        let need: usize = pips.iter().map(|&p| usize::from(p)).sum();
        for (slot, r, kind) in &all[..n] {
            let like = |o: &&(u16, u16, Option<Kind>)| kind.is_some() && o.2 == *kind && o.1 < *r;
            if all[..n].iter().filter(like).count() >= need {
                (spare.slots[spare.n], spare.n) = (*slot, spare.n + 1);
            }
        }
        spare
    }

    /// `None` for a source with counters, which is like no other.
    fn kind_of(&mut self, slot: u16) -> Option<Kind> {
        let (card, face, creature) = self.slot_ability_face(slot)?;
        let colour = chosen_colour(&mut *self.g, usize::from(slot));
        let r = EmitStore::regions(self.g);
        let s = r.slots.get(usize::from(slot))?;
        (counter::counters_total(r.counter_spill, s) == 0).then_some(Kind {
            card,
            face,
            creature,
            colour,
            abilities: 0xcbf2_9ce4_8422_2325,
        })
    }
}
