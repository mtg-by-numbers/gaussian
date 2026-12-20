//! `gx-scenario::run::engine::mutant::cr_1a`: the mutations of CR 100 to 108
//! (lane cr-1a): the start of the game (103.4, 103.8), the ways a game ends
//! (104) and mana (106). Each edits the store after an action, outside
//! `emit`. A fixture, never a game.

use super::super::{Game, Layout};
use super::{Before, Mutation};
use crate::run::Refusal;
use gx_prog::op::Opcode;
use gx_state::zone;

group! {
    Cr1a;
    /// The game starts at 30 life, not 20 (CR 103.4, 119.1).
    StartThirty,
    /// A Commander game starts at 20 life, not 40 (CR 103.4c, 119.1c).
    StartCommanderTwenty,
    /// A `LOSE_GAME` effect does nothing (CR 104.3e).
    LoseGameIgnored,
    /// A seat that lost is never marked as departed (CR 104.5).
    LossKeepsSeat,
    /// A life total at 0 or less is read as 1 (CR 104.3b).
    ZeroLifeKept,
    /// Poison is read as at most 9 (CR 104.3d).
    PoisonCapNine,
    /// Green is no type of mana: green units vanish from the pool (CR 106.1a).
    GreenNotMana,
    /// Colourless is no type of mana: colourless units vanish (CR 106.1b).
    ColourlessNotMana,
    /// Tapping a permanent for mana leaves it untapped (CR 106.12).
    TapForManaFree,
    /// The draw step draws for the seat after the active seat (CR 102.1).
    NonactiveDraws,
    /// A life total below zero reads as 0 (CR 107.1b).
    NegativeClamped,
    /// A tapped permanent can pay {T} again: nothing stays tapped (CR 107.5).
    TappedTapsAgain,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::StartThirty, &["103.4", "119.1"]),
    (M::StartCommanderTwenty, &["103.4c", "119.1c"]),
    (M::LoseGameIgnored, &["104.3e"]),
    (M::LossKeepsSeat, &["104.5"]),
    (M::ZeroLifeKept, &["104.3b"]),
    (M::PoisonCapNine, &["104.3d"]),
    (M::GreenNotMana, &["106.1a"]),
    (M::ColourlessNotMana, &["106.1b"]),
    (M::TapForManaFree, &["106.12"]),
    (M::NonactiveDraws, &["102.1"]),
    (M::NegativeClamped, &["107.1b"]),
    (M::TappedTapsAgain, &["107.5"]),
];

/// The draw step's index in `dsl::STEPS`.
const DRAW: u8 = 2;

impl<G: Layout> Game<G> {
    /// An `op` the cr-1a mutation replaces: `Some` when it did.
    pub(in crate::run::engine) fn cr_1a_op(&mut self, code: Opcode) -> Option<u32> {
        (self.mutation == Mutation::LoseGameIgnored && code == Opcode::LoseGame).then_some(1)
    }

    /// Breaks the store after an action as the cr-1a mutation says.
    pub(super) fn cr_1a_after(&mut self, b: &Before) -> Result<(), Refusal> {
        if self.mutation == Mutation::LossKeepsSeat {
            // The departed-seat mask (13-seat-header byte 4) is never kept.
            self.g.regions().header.seat_fields[4] = 0;
        }
        match self.mutation {
            Mutation::GreenNotMana => self.pool_drops(4),
            Mutation::ColourlessNotMana => self.pool_drops(5),
            Mutation::TapForManaFree | Mutation::TappedTapsAgain => self.untap_every(),
            _ => {}
        }
        if !b.decided {
            self.cr_1a_op_after();
            return Ok(());
        }
        match self.mutation {
            Mutation::StartThirty => self.life_map(20, 30),
            Mutation::StartCommanderTwenty => self.life_map(40, 20),
            Mutation::NonactiveDraws if b.cursor < DRAW && self.g.regions().turn_plan.cursor >= DRAW => {
                let slot = {
                    let r = self.g.regions();
                    let a = r.turn_plan.active as usize;
                    let from = zone::hand(a);
                    zone::segment(r.order, r.zones, r.index, from)
                        .last()
                        .map(|&slot| (slot, from, zone::hand((a + 1) % self.seats as usize)))
                };
                if let Some((slot, from, to)) = slot {
                    self.move_slot_dirty(slot as usize, from, to, zone::Pos::Top)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Units of mana type `ty` leave every pool.
    fn pool_drops(&mut self, ty: u8) {
        use gx_state::event::{facet, mana};
        for s in 0..self.seats as usize {
            let Some(x) = self.g.regions().seats.get_mut(s) else {
                continue;
            };
            for i in 0..mana::CELLS {
                let Some(c) = x.mana_pool.get_mut(4 * i..4 * i + 4) else {
                    continue;
                };
                if mana::ty(u16::from_le_bytes([c[0], c[1]])) == ty {
                    c[2] = 0;
                    c[3] = 0;
                }
            }
            self.touched(None, Some(s), facet::POOL);
        }
    }

    /// No permanent stays tapped.
    fn untap_every(&mut self) {
        let live: Vec<usize> = {
            let r = self.g.regions();
            (0..r.slots.len()).filter(|&i| !zone::bit(r.free, i)).collect()
        };
        for si in live {
            self.write_slot(si, |x| x.status &= !zone::status::TAPPED);
        }
    }

    /// After an `op`: the store a seat's loss is read from is broken.
    fn cr_1a_op_after(&mut self) {
        for s in 0..self.seats as usize {
            let Some(x) = self.g.regions().seats.get_mut(s) else {
                continue;
            };
            match self.mutation {
                Mutation::ZeroLifeKept if x.life <= 0 => self.set_life(s, 1),
                Mutation::NegativeClamped if x.life < 0 => self.set_life(s, 0),
                Mutation::PoisonCapNine if x.poison > 9 => x.poison = 9,
                _ => continue,
            }
            self.touched(None, Some(s), gx_state::event::facet::SEAT_STATUS | gx_state::event::facet::SEAT_COUNTERS);
        }
    }

    /// Every seat at life `from` goes to `to`.
    fn life_map(&mut self, from: i32, to: i32) {
        for s in 0..self.seats as usize {
            if self.g.regions().seats.get(s).is_some_and(|x| x.life == from) {
                self.set_life(s, to);
            }
        }
    }
}
