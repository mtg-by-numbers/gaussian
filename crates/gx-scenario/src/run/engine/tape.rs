//! `gx-scenario::run::engine::tape`: [`ScenarioTape`], a scenario's random
//! results in file order, read by `exec` as a `ChanceSource` with `Tape`'s flag.
//!
//! Design: [03-events-journal.md](../../../../../docs/hld/03-events-journal.md)
//! ("Tape runs out": kind, bound and purpose must match) and
//! [16-scenarios.md](../../../../../docs/hld/16-scenarios.md) ("Failure modes":
//! the engine refuses the action; CR 705.1, 706.1).

use super::Refusal;
use crate::dsl::TapeEntry;
use gx_state::event::{EventKind, Purpose, SourceFlag};
use gx_state::rng::{Ask, ChanceError, ChanceSource, Rng, Xoshiro256};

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
    /// shuffle is (the deal shuffles every seat's in seat order, CR 103.3).
    /// A mulligan's shuffle is its seat's (`asker`).
    pub(super) deal_next: Option<u8>,
    /// Opt-in deterministic RNG consulted only after all queued records are
    /// read; `None` keeps strict exhaustion for scripted `.sc` scenarios.
    rng_fallback: Option<Rng>,
    /// Fallback draws taken: `chance` results of bound 2 or more, and
    /// shuffles of 2 or more cards (a result the corpus's own generator would
    /// give differently).
    fallback_draws: (u32, u32),
    /// What the engine asked for last that no line gives, and the next line's kind if there is one.
    unmet: Option<(Ask, Option<Ask>)>,
}

/// The `tape` line that answers `a`, and what the action does with it.
fn wants(a: Ask) -> (&'static str, String) {
    let n = a.bound;
    if a.kind != EventKind::Chance as u8 {
        return ("shuffle", format!("shuffles {n} cards"));
    }
    match Purpose::from_u8(a.purpose) {
        Some(Purpose::Coin) => ("coin", "flips a coin".into()),
        Some(Purpose::Die) => ("die", format!("rolls a die with {n} sides")),
        Some(Purpose::Pick) => ("pick", format!("picks 1 of {n} at random")),
        _ => ("...", format!("asks for 1 of {n} random results")),
    }
}

impl ScenarioTape {
    /// `(chances, shuffles)` the fallback has answered so far, counting only
    /// draws with more than one possible result.
    pub fn fallback_draws(&self) -> (u32, u32) {
        self.fallback_draws
    }

    /// Enables a deterministic RNG fallback once every queued record is read.
    pub fn enable_rng_fallback(&mut self, seed: u64) {
        self.rng_fallback = Some(Rng::new(Xoshiro256::from_seed(seed)));
    }

    /// A tape with an opt-in deterministic RNG fallback once empty.
    pub fn with_rng_fallback(seed: u64) -> Self {
        let mut tape = Self::default();
        tape.enable_rng_fallback(seed);
        tape
    }

    pub(super) fn push(&mut self, r: Rec) {
        self.recs.push(r);
    }
    /// True when every queued result was read.
    pub fn is_empty(&self) -> bool {
        self.at >= self.recs.len()
    }

    /// Why the engine stopped, when a random result it asked for is the cause: the board has no `tape`
    /// line for it. The engine's own error is a bare number there.
    pub(super) fn unmet(&mut self) -> Option<String> {
        let (want, next) = self.unmet.take()?;
        let (word, does) = wants(want);
        Some(match next {
            None => format!("no `tape {word}` is left: the action {does}"),
            Some(got) => {
                let (is, _) = wants(got);
                let of = got.bound;
                format!(
                    "the next result is a `tape {is}` of {of} or of another seat: the action {does}"
                )
            }
        })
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
        // A `tape pick` line answers a draw that orders hidden cards too.
        let purpose = match purpose {
            Purpose::Order => Purpose::Pick,
            p => p,
        };
        if self.at >= self.recs.len()
            && let Some(rng) = &mut self.rng_fallback
        {
            self.fallback_draws.0 += u32::from(bound > 1);
            return rng.chance(purpose, bound);
        }
        let expected = Ask::chance(purpose, bound);
        self.unmet = Some((expected, self.recs.get(self.at).map(Rec::ask)));
        let r = self.next(expected)?;
        match r {
            Rec::Chance {
                purpose: p,
                bound: b,
                value,
            } if *p == purpose && *b == bound => {
                let v = *value;
                self.at += 1;
                self.unmet = None;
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
        // grammar has no empty `tape shuffle`.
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
        if self.at >= self.recs.len()
            && let Some(rng) = &mut self.rng_fallback
        {
            self.fallback_draws.1 += u32::from(order.len() > 1);
            return rng.shuffle(order);
        }
        let expected = Ask::shuffle(order.len());
        self.unmet = Some((expected, self.recs.get(self.at).map(Rec::ask)));
        let r = self.next(expected)?;
        match r {
            Rec::Shuffle { seat, order: o } if o.len() == order.len() && want == Some(*seat) => {
                order.copy_from_slice(o);
                self.at += 1;
                self.unmet = None;
                Ok(())
            }
            _ => Err(self.diverged(expected, r)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_state::rng::is_permutation;

    #[test]
    fn default_tape_exhausts_without_fallback() {
        let mut tape = ScenarioTape::default();
        assert_eq!(
            tape.chance(Purpose::Coin, 2),
            Err(ChanceError::Exhausted {
                draw: 0,
                expected: Ask::chance(Purpose::Coin, 2),
            })
        );
        let mut order = [0u16; 4];
        assert_eq!(
            tape.shuffle_for(0, &mut order),
            Err(ChanceError::Exhausted {
                draw: 0,
                expected: Ask::shuffle(4),
            })
        );
    }

    #[test]
    fn fallback_chance_is_deterministic_in_range_and_rejects_zero_bound() {
        let mut a = ScenarioTape::with_rng_fallback(42);
        let mut b = ScenarioTape::with_rng_fallback(42);
        assert_eq!(
            a.chance(Purpose::Pick, 0),
            Err(ChanceError::BadAsk(Ask::chance(Purpose::Pick, 0)))
        );
        for bound in [1, 2, 3, 6, 20, 100] {
            let va = a.chance(Purpose::Pick, bound).expect("fallback chance");
            let vb = b.chance(Purpose::Pick, bound).expect("fallback chance");
            assert_eq!(va, vb);
            assert!(va < bound);
        }
    }

    #[test]
    fn fallback_shuffle_handles_zero_one_and_n_deterministically() {
        let mut a = ScenarioTape::with_rng_fallback(99);
        let mut b = ScenarioTape::with_rng_fallback(99);

        let mut empty: [u16; 0] = [];
        a.shuffle_for(0, &mut empty).expect("empty shuffle");

        let mut single = [9u16];
        a.shuffle_for(0, &mut single).expect("single shuffle");
        assert_eq!(single, [0]);

        let mut ord_a = [0u16; 12];
        let mut ord_b = [0u16; 12];
        a.shuffle_for(0, &mut ord_a).expect("n shuffle a");
        b.shuffle_for(0, &mut ord_b).expect("n shuffle b");
        assert_eq!(ord_a, ord_b);
        assert!(is_permutation(&ord_a));
    }

    #[test]
    fn fallback_reads_queued_records_before_falling_back() {
        let mut tape = ScenarioTape::with_rng_fallback(7);
        tape.push(Rec::Chance {
            purpose: Purpose::Coin,
            bound: 2,
            value: 1,
        });
        tape.push(Rec::Shuffle {
            seat: 0,
            order: vec![2, 0, 1],
        });
        assert!(!tape.is_empty());
        assert_eq!(tape.chance(Purpose::Coin, 2), Ok(1));
        let mut order = [0u16; 3];
        tape.shuffle_for(0, &mut order).expect("queued shuffle");
        assert_eq!(order, [2, 0, 1]);
        assert!(tape.is_empty());

        let v = tape.chance(Purpose::Die, 6).expect("fallback after tape");
        assert!(v < 6);
        let mut order2 = [0u16; 5];
        tape.shuffle_for(1, &mut order2)
            .expect("fallback shuffle after tape");
        assert!(is_permutation(&order2));
    }
}
