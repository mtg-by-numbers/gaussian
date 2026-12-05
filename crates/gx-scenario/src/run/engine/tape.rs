//! `gx-scenario::run::engine::tape`: [`ScenarioTape`], a scenario's random
//! results in file order, read by `exec` as a `ChanceSource` with `Tape`'s flag.
//!
//! Design: [03-events-journal.md](../../../../../docs/hld/03-events-journal.md)
//! ("Tape runs out": kind, bound and purpose must match) and
//! [16-scenarios.md](../../../../../docs/hld/16-scenarios.md) ("Failure modes":
//! the engine refuses the action; CR 705.1, 706.1).

use super::Refusal;
use crate::dsl::TapeEntry;
use gx_state::event::{Purpose, SourceFlag};
use gx_state::rng::{Ask, ChanceError, ChanceSource};

/// One queued random result.
#[derive(Clone, Debug)]
pub(super) enum Rec {
    Chance {
        purpose: Purpose,
        bound: u32,
        value: u32,
    },
    /// `order[k]`: the pre-shuffle position of the card now at `k`, for `seat`'s library.
    Shuffle { seat: u8, order: Vec<u16> },
}

impl Rec {
    /// The record of a `tape` statement.
    pub(super) fn of(t: &TapeEntry, seats: u8) -> Result<Rec, Refusal> {
        Ok(match t {
            // CR 705.1: heads is result 0.
            TapeEntry::Coin(heads) => Rec::Chance {
                purpose: Purpose::Coin,
                bound: 2,
                value: u32::from(!*heads),
            },
            // CR 706.1: a natural result 1..=sides is chance value - 1.
            TapeEntry::Die { sides, value } => Rec::Chance {
                purpose: Purpose::Die,
                bound: *sides,
                value: value.saturating_sub(1),
            },
            TapeEntry::Pick { bound, value } => Rec::Chance {
                purpose: Purpose::Pick,
                bound: *bound,
                value: *value,
            },
            TapeEntry::Shuffle { seat, order } => Rec::Shuffle {
                seat: seat.0,
                order: order.iter().map(|p| p.saturating_sub(1) as u16).collect(),
            },
            // CR 103.1: the starting seat, one result among the game's seats.
            TapeEntry::Seating(s) => Rec::Chance {
                purpose: Purpose::Seating,
                bound: u32::from(seats),
                value: u32::from(s.0),
            },
        })
    }

    fn ask(&self) -> Ask {
        match self {
            Rec::Chance { purpose, bound, .. } => Ask::chance(*purpose, *bound),
            Rec::Shuffle { order, .. } => Ask::shuffle(order.len()),
        }
    }
}

/// The scenario's tape. A result of another kind, purpose or bound, or a
/// shuffle of another seat's library, is a divergence; an empty tape is exhausted.
#[derive(Clone, Debug, Default)]
pub struct ScenarioTape {
    recs: Vec<Rec>,
    at: usize,
    /// The seat whose library the running op shuffles; `None` when the op
    /// shuffles no library the engine can name, so any shuffle diverges.
    pub(super) asker: Option<u8>,
    /// While `control::game` deals or mulligans, the shuffled library is
    /// the record's seat (the deal shuffles in seat order, CR 103.3).
    pub(super) deal: bool,
    /// The `ShuffleSkipped` mutation: the deal reads no shuffle result.
    pub(super) skip_shuffles: bool,
    /// While the opening deal runs: the seat whose library the next
    /// shuffle is (the deal shuffles every seat's in seat order, CR 103.3;
    /// REVIEW-main F25). A mulligan's shuffle is its seat's (`asker`).
    pub(super) deal_next: Option<u8>,
}

impl ScenarioTape {
    pub(super) fn push(&mut self, r: Rec) {
        self.recs.push(r);
    }
    /// True when every queued result was read.
    pub fn is_empty(&self) -> bool {
        self.at >= self.recs.len()
    }
    fn next(&self, expected: Ask) -> Result<&Rec, ChanceError> {
        let draw = u32::try_from(self.at).unwrap_or(u32::MAX);
        self.recs
            .get(self.at)
            .ok_or(ChanceError::Exhausted { draw, expected })
    }
    fn diverged(&self, expected: Ask, got: &Rec) -> ChanceError {
        ChanceError::Divergence {
            draw: u32::try_from(self.at).unwrap_or(u32::MAX),
            expected,
            got: got.ask(),
        }
    }
}

impl ChanceSource for ScenarioTape {
    const FLAG: SourceFlag = SourceFlag::Tape;

    fn chance(&mut self, purpose: Purpose, bound: u32) -> Result<u32, ChanceError> {
        let expected = Ask::chance(purpose, bound);
        let r = self.next(expected)?;
        match r {
            Rec::Chance {
                purpose: p,
                bound: b,
                value,
            } if *p == purpose && *b == bound => {
                let v = *value;
                self.at += 1;
                Ok(v)
            }
            _ => Err(self.diverged(expected, r)),
        }
    }

    fn shuffle_for(&mut self, seat: u8, order: &mut [u16]) -> Result<(), ChanceError> {
        let before = self.asker.replace(seat);
        let r = self.shuffle(order);
        self.asker = before;
        r
    }

    fn shuffle(&mut self, order: &mut [u16]) -> Result<(), ChanceError> {
        // An empty library has one order: nothing random is read, and 16's
        // grammar has no empty `tape shuffle` (REVIEW-228 F12).
        let want = self.deal_next.or(self.asker);
        if let Some(s) = self.deal_next {
            self.deal_next = Some(s.saturating_add(1));
        }
        if order.is_empty() {
            return Ok(());
        }
        if self.skip_shuffles && self.deal {
            for (i, slot) in order.iter_mut().enumerate() {
                *slot = i as u16;
            }
            return Ok(());
        }
        let expected = Ask::shuffle(order.len());
        let r = self.next(expected)?;
        match r {
            Rec::Shuffle { seat, order: o } if o.len() == order.len() && want == Some(*seat) => {
                order.copy_from_slice(o);
                self.at += 1;
                Ok(())
            }
            _ => Err(self.diverged(expected, r)),
        }
    }
}
