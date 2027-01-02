//! What an activation costs `hbot-v3` besides mana, and when it is not worth it.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); the frame and its rule table are
//! in [`super`]. The facts are the printed ones ([`AbilityFacts::spent`]), counted for every kind of
//! cost part the program knows.
//!
//! | Rule | Answer | Reason | CR |
//! |---|---|---|---|
//! | C1 | everything a cost takes lowers the rank: a point for each mana, life, energy, counter and graveyard card, [`OBJECT`] for a permanent or a card in hand, the source too | energy and permanents are spent as mana is, and mana comes back | 118.3, 602.2b |
//! | C2 | never an ability that gives up another permanent, a card in hand, or for no mana its own source, unless it draws, removes, makes a token or mana, or brings something back; the same for an effect that takes its own source away, whatever it costs | a card for nothing is a loss | 701.21a, 701.9a, 400.7 |
//! | C3 | never all of something, and a land only when more than [`LANDS`] are there | a land given up is mana lost in every later turn | 701.21a |
//! | C4 | never life down to [`LIFE`] or less | a player at 0 loses | 119.4, 704.5a |
//! | C5 | crew and saddle only in the first main phase, for a source that could attack | the creature it makes is one until the turn ends, and one that came this turn cannot attack | 302.6, 702.122a, 702.171a |

use gx_core::control::step::id::MAIN1;
use gx_encode::SeatView;
use gx_encode::facts::{AbilityFacts, ability_effect};

use super::board::{Board, Source};

/// C1: the points of an object, the worth [`super::board::worth`] gives a creature without power.
const OBJECT: i32 = 30;

/// The lands a seat keeps: one past them is to spare.
pub(super) const LANDS: u16 = 6;

/// C4: the life a seat does not pay into.
const LIFE: i32 = 5;

/// What an object is given up for (C2).
const GAIN: u16 = ability_effect::DRAW
    | ability_effect::RAMP
    | ability_effect::REMOVAL
    | ability_effect::TOKEN
    | ability_effect::RECURSION;

/// What the rules read of the seat that activates.
#[derive(Clone, Copy, Debug)]
pub(super) struct Seat {
    /// Its life.
    life: i32,
    /// The lands it controls.
    lands: u16,
    /// Its combat is still to come.
    first_main: bool,
}

impl Seat {
    /// The seat `v` is the view of, in a main phase of its own turn.
    pub fn of(v: &SeatView<'_>, b: &Board) -> Seat {
        Seat {
            life: v.seat_facts(0).life,
            lands: b.lands,
            first_main: v.step() == MAIN1,
        }
    }
}

/// The points ability `ab` of `s` costs besides the mana its rank counts (C1); `None` when it is not
/// worth its cost (C2 to C5).
pub(super) fn besides_mana(s: &Source, ab: &AbilityFacts, seat: &Seat) -> Option<i32> {
    let c = &ab.spent;
    if ab.rides && (!seat.first_main || s.sick) {
        return None;
    }
    let free = ab.cost == 0 && c.mana == 0;
    let gives = c.objects != 0 || ab.leaves || (c.source && free);
    if gives && ab.effects & GAIN == 0 {
        return None;
    }
    if c.objects == u8::MAX || (c.lands && seat.lands <= LANDS) {
        return None;
    }
    if c.life != 0 && seat.life - i32::from(c.life) <= LIFE {
        return None;
    }
    let points = [c.mana, c.life, c.energy, c.counters, c.yard];
    let points: i32 = points.iter().map(|&n| i32::from(n)).sum();
    let objects = i32::from(c.objects) + i32::from(c.source || ab.leaves);
    Some(points + OBJECT * objects)
}

#[cfg(test)]
mod tests;
