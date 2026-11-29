//! `gx-scenario::run::engine::mutant`: deliberately wrong engines for the
//! mutation check (AUDIT-w3 W3-7, REVIEW-219 F20). A scenario that passes must
//! prove its rule, so each [`Mutation`] breaks one rule and the corpus test
//! asserts that every passing scenario citing that rule fails on it.
//!
//! A mutation edits the action's operands before `exec` runs, or the store
//! after it, outside `emit`: the wrong engine is a test fixture, never a game.

use super::{Game, Layout};
use crate::dsl::Zone;
use gx_prog::op::Opcode;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;

/// One way to break `CoreEngine`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mutation {
    /// The real engine.
    #[default]
    None,
    /// Life ops act on the acting seat, not their seat operand (CR 119.3, 119.5).
    LifeOnActor,
    /// A zone change keeps the old object: its incarnation and its tapped,
    /// damage and counter fields stay (CR 400.7).
    MoveKeepsObject,
    /// A draw takes the bottom card of the library (CR 121.1).
    DrawFromBottom,
}

impl Mutation {
    /// Every wrong engine, with the CR id groups whose scenarios must fail on it.
    pub const ALL: [(Mutation, &'static [&'static str]); 3] = [
        (Mutation::LifeOnActor, &["119.3", "119.5"]),
        (Mutation::MoveKeepsObject, &["400.7"]),
        (Mutation::DrawFromBottom, &["121.1"]),
    ];
}

/// What a mutation saw before `exec` ran.
pub(super) struct Before {
    slots: Vec<Slot>,
    /// The drawing seat's library, top first.
    library: Vec<u16>,
}

impl<G: Layout> Game<G> {
    /// Rewrites the operands of the action, before `exec`.
    pub(super) fn mutate_operands(&self, code: Opcode, actor: u8, regs: &mut [u32; 8]) {
        let life = matches!(
            code,
            Opcode::GainLife | Opcode::LoseLife | Opcode::SetLife | Opcode::PayLife
        );
        if self.mutation == Mutation::LifeOnActor && life && regs[0] < 8 {
            regs[0] = u32::from(actor);
        }
    }

    /// The store as the mutation needs it, before `exec`.
    pub(super) fn before(&mut self, code: Opcode, regs: &[u32; 8]) -> Option<Before> {
        if self.mutation == Mutation::None {
            return None;
        }
        let seat = regs[0] as usize;
        let library = if code == Opcode::Draw && seat < self.seats as usize {
            let zn = self.zone_number(Zone::Library, seat);
            let r = self.g.regions();
            zone::segment(r.order, r.zones, r.index, zn).to_vec()
        } else {
            Vec::new()
        };
        Some(Before {
            slots: self.g.regions().slots.to_vec(),
            library,
        })
    }

    /// Breaks the store after `exec`.
    pub(super) fn after(&mut self, b: Option<Before>) {
        let Some(b) = b else { return };
        let r = self.g.regions();
        match self.mutation {
            Mutation::MoveKeepsObject => {
                for (s, old) in r.slots.iter_mut().zip(&b.slots) {
                    if s.zone != old.zone && old.zone != zone::NONE && s.zone != zone::NONE {
                        s.incarnation = old.incarnation;
                        s.status = old.status;
                        s.damage = old.damage;
                        s.counters_0 = old.counters_0;
                        s.counters_1 = old.counters_1;
                        s.counters_2 = old.counters_2;
                    }
                }
            }
            Mutation::DrawFromBottom => {
                // The drawn card takes the identity of the library's bottom card.
                let (Some(&top), Some(&bottom)) = (b.library.first(), b.library.last()) else {
                    return;
                };
                let (t, m) = (top as usize, bottom as usize);
                if t == m || t >= r.slots.len() || m >= r.slots.len() {
                    return;
                }
                let (a, c) = (r.slots[t], r.slots[m]);
                for (i, from) in [(t, c), (m, a)] {
                    let s = &mut r.slots[i];
                    s.card = from.card;
                    s.face = from.face;
                    s.cmdr = from.cmdr;
                }
            }
            Mutation::None | Mutation::LifeOnActor => {}
        }
    }
}
