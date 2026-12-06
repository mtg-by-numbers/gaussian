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
    /// The seat that plays first draws on its first turn even in a two-seat
    /// game (CR 103.8a).
    FirstDrawKept,
    /// The seat that plays first skips its first draw in a multiplayer game
    /// too (CR 103.8c).
    FirstDrawSkippedMulti,
    /// A `LOSE_GAME` effect does nothing (CR 104.3e).
    LoseGameIgnored,
    /// A seat that lost is never marked as departed (CR 104.5).
    LossKeepsSeat,
    /// A life total at 0 or less is read as 1 (CR 104.3b).
    ZeroLifeKept,
    /// A seat that drew past its library keeps no mark (CR 104.3c).
    ShortDrawForgiven,
    /// Poison is read as at most 9 (CR 104.3d).
    PoisonCapNine,
    /// Mana of any colour pays a coloured symbol (CR 107.4a).
    AnyManaPaysColour,
    /// Coloured mana cannot pay a generic symbol (CR 107.4b).
    ColourNotGeneric,
    /// Coloured mana pays {C}: a colourless unit always comes with it (CR 107.4c).
    ColourPaysColourless,
    /// Green is no type of mana: green units vanish from the pool (CR 106.1a).
    GreenNotMana,
    /// Colourless is no type of mana: colourless units vanish (CR 106.1b).
    ColourlessNotMana,
    /// Tapping a permanent for mana leaves it untapped (CR 106.12).
    TapForManaFree,
    /// The first mulligan of a multiplayer game counts: the first seat's
    /// last hand card goes to the bottom of its library (CR 103.5c).
    FreeMulliganCounted,
    /// The game does not end when one seat is left (CR 104.1).
    GameGoesOn,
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
    (M::FirstDrawKept, &["103.8a"]),
    (M::FirstDrawSkippedMulti, &["103.8c"]),
    (M::LoseGameIgnored, &["104.3e"]),
    (M::LossKeepsSeat, &["104.5"]),
    (M::ZeroLifeKept, &["104.3b"]),
    (M::ShortDrawForgiven, &["104.3c"]),
    (M::PoisonCapNine, &["104.3d"]),
    (M::AnyManaPaysColour, &["107.4a", "107.4"]),
    (M::ColourNotGeneric, &["107.4b", "107.4"]),
    (M::ColourPaysColourless, &["107.4c", "107.4"]),
    (M::GreenNotMana, &["106.1a"]),
    (M::ColourlessNotMana, &["106.1b"]),
    (M::TapForManaFree, &["106.12"]),
    (M::FreeMulliganCounted, &["103.5c"]),
    (M::GameGoesOn, &["104.1"]),
    (M::NonactiveDraws, &["102.1"]),
    (M::NegativeClamped, &["107.1b"]),
    (M::TappedTapsAgain, &["107.5"]),
];

/// The main phase's index in `dsl::STEPS`.
const MAIN1: u8 = 3;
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
        if self.mutation == Mutation::GameGoesOn {
            // The seat header's flags byte (13-seat-header byte 7): GameOver.
            self.g.regions().header.seat_fields[7] &= !gx_state::event::verify::GAME_OVER;
        }
        match self.mutation {
            Mutation::AnyManaPaysColour => self.pool_adds("{W}{U}{B}{R}{G}")?,
            Mutation::ColourPaysColourless => self.pool_adds("{1}")?,
            Mutation::ColourNotGeneric => self.pool_not_generic(),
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
            Mutation::FirstDrawKept | Mutation::FirstDrawSkippedMulti => self.first_draw()?,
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
            Mutation::FreeMulliganCounted if b.turns == 0 => self.free_mulligan_counted()?,
            _ => {}
        }
        Ok(())
    }

    /// The first seat's last hand card goes to the bottom of its library
    /// once the first turn begins in a multiplayer game.
    fn free_mulligan_counted(&mut self) -> Result<(), Refusal> {
        if self.seats <= 2 || self.log.of(gx_state::event::EventKind::TurnBegin as u8) != 1 {
            return Ok(());
        }
        let (hand, lib) = (zone::hand(0), zone::library(0));
        let slot = {
            let r = self.g.regions();
            zone::segment(r.order, r.zones, r.index, hand).last().copied()
        };
        if let Some(slot) = slot {
            self.move_slot_dirty(slot as usize, hand, lib, zone::Pos::Bottom)?;
        }
        Ok(())
    }

    /// Every seat holding mana is given `m` more.
    fn pool_adds(&mut self, m: &str) -> Result<(), Refusal> {
        for s in 0..self.seats {
            if self.pool_units(s as usize) > 0 {
                self.add_mana(s, m)?;
            }
        }
        Ok(())
    }

    /// Mana of a colour no longer pays generic costs (the attribute bit
    /// 106.6 clears); colourless mana still does.
    fn pool_not_generic(&mut self) {
        use gx_state::event::{facet, mana};
        for s in 0..self.seats as usize {
            let Some(x) = self.g.regions().seats.get_mut(s) else {
                continue;
            };
            for i in 0..mana::CELLS {
                let at = 4 * i;
                let Some(c) = x.mana_pool.get_mut(at..at + 4) else {
                    continue;
                };
                if mana::ty(u16::from_le_bytes([c[0], c[1]])) != (mana::TYPES - 1) as u8 {
                    c[1] &= !(mana::GENERIC << 4);
                }
            }
            self.touched(None, Some(s), facet::POOL);
        }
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
                Mutation::ShortDrawForgiven => x.flags &= !zone::DREW_EMPTY,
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

    /// On the first turn, from its main phase on: a two-seat game's first
    /// seat gets the draw (`FirstDrawKept`); a multiplayer game's loses it.
    fn first_draw(&mut self) -> Result<(), Refusal> {
        if self.log.of(gx_state::event::EventKind::TurnBegin as u8) != 1 {
            return Ok(());
        }
        let r = self.g.regions();
        if r.turn_plan.cursor < MAIN1 {
            return Ok(());
        }
        let a = r.turn_plan.active as usize;
        let (hand, lib) = (zone::hand(a), zone::library(a));
        let hand_n = zone::segment(r.order, r.zones, r.index, hand).len();
        let two = self.seats == 2;
        let (from, to, go) = match (self.mutation, hand_n) {
            (Mutation::FirstDrawKept, 7) if two => (lib, hand, true),
            (Mutation::FirstDrawSkippedMulti, 8) if !two => (hand, lib, true),
            _ => (hand, hand, false),
        };
        if !go {
            return Ok(());
        }
        let slot = {
            let r = self.g.regions();
            zone::segment(r.order, r.zones, r.index, from).first().copied()
        };
        let Some(slot) = slot else {
            return Ok(());
        };
        self.move_slot_dirty(slot as usize, from, to, zone::Pos::Top)
    }
}
