//! `gx-search::eval::mix`: the mixer, signals to a score per seat, and the
//! normaliser, scores to a value per seat.
//!
//! Design: [the leaf evaluator](../../../../docs/search-bot.md#the-leaf-evaluator); module map row in
//! [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! Integer throughout. A mixer reads the signals and nothing else; a
//! normaliser reads the scores and which seats are still in the game.

use super::signals::PerSeat;
use crate::sim::SEATS;
use crate::sim::leaf;

/// How the signals become a score per seat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mixer {
    /// One weight row: each seat's score is the weighted sum of its signals
    /// (`mixer = "fixed"`, today's leaf).
    #[default]
    Fixed,
}

/// How the scores become a value per seat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Normalise {
    /// Shares of the pot: the integer softmax of `sim::leaf::shares`
    /// (`normalise = "shares"`, today's leaf).
    #[default]
    Shares,
}

impl Mixer {
    /// Its name in `[seat.eval] mixer`.
    pub const fn name(self) -> &'static str {
        match self {
            Mixer::Fixed => "fixed",
        }
    }

    /// Each relative seat's score from `signals` under weights `w` (one per
    /// signal id; an unread signal is 0 and so adds nothing). The fixed
    /// mixer's score of two blocks of signals is the sum of their scores, so
    /// the evaluator adds the net slots' block to the registered one.
    pub fn score<const N: usize>(self, signals: &[PerSeat; N], w: &[i16; N]) -> PerSeat {
        match self {
            Mixer::Fixed => core::array::from_fn(|r| {
                signals
                    .iter()
                    .zip(w)
                    .map(|(s, &w)| i64::from(w) * s[r])
                    .sum()
            }),
        }
    }
}

impl Normalise {
    /// Its name in `[seat.eval] normalise`.
    pub const fn name(self) -> &'static str {
        match self {
            Normalise::Shares => "shares",
        }
    }

    /// Each absolute seat's value from its score; `live` is the mask of the
    /// seats still in the game.
    pub fn value(self, score: [i64; SEATS], live: u8) -> [i64; SEATS] {
        match self {
            Normalise::Shares => leaf::shares(score, live),
        }
    }
}

/// The net slots' summed score in material points ([`super::NET_UNIT`]), rounded
/// symmetrically to the nearest integer (half away from zero).
pub(super) fn net_points(score: i64) -> i64 {
    const HALF: i128 = super::NET_UNIT as i128 / 2;
    const UNIT: i128 = super::NET_UNIT as i128;
    let s = i128::from(score);
    let r = if s >= 0 {
        (s + HALF) / UNIT
    } else {
        -((-s + HALF) / UNIT)
    };
    r as i64
}
