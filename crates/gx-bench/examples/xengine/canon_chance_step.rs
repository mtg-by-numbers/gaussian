//! Random results a step uses itself (`--shuffles`): a library shuffled and
//! then drawn from, a card discarded at random as a cost, or a coin flip
//! (CR 701.24a, 701.9b, 705.1, 705.2).
//!
//! The check after a step (`canon_adapter_chance.rs`) can re-order a library;
//! it cannot change which cards have been drawn or discarded by then. So where
//! the partner has a record, the step is run once to see what it draws, the
//! state is put back, and it is run again from [`Told`], a chance source that
//! holds the partner's results. A result the partner has no record of keeps
//! the first run's value. When anything does not fit, the first run stands and
//! the check after the step excludes the game as before.

use std::collections::VecDeque;

use gx_bench::transition::n4::St;
use gx_core::control::{Decision, Env, Outcome, StepError, apply};
use gx_oracle::canon::REF_NONE;
use gx_state::event::{EmitStore, Purpose, SourceFlag};
use gx_state::journal::{Full, FullLog, FullMark};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::zone;
use gx_view::ce::part::Program;

use super::CanonSession;
use crate::canon_chance::{ChanceLog, ShuffleRec, StepDraw, r_line};
use crate::canon_shuffle_follow::Supplied;
use crate::canon_state::CountingRng;
use crate::xe_ops::xe_engine_step;

/// One result to give.
#[derive(Debug, PartialEq, Eq)]
enum Give {
    Order(Vec<u16>),
    Value(u32),
}

/// A source that gives a list of results in order, and nothing past its end.
#[derive(Debug, Default)]
struct Told {
    give: VecDeque<Give>,
    /// Remaining partner coin flips before this decision, as `(seat, bit)`.
    flips: VecDeque<(u8, u8)>,
    /// Coin flips handed out during this run, checked against `ChanceLog`.
    flipped: Vec<(u8, u8)>,
    draw: u32,
}

impl ChanceSource for Told {
    const FLAG: SourceFlag = SourceFlag::Tape;

    fn chance(&mut self, purpose: Purpose, bound: u32) -> Result<u32, ChanceError> {
        self.draw += 1;
        if purpose == Purpose::Coin && bound == 2 {
            let Some((seat, bit)) = self.flips.pop_front() else {
                return Err(ChanceError::BadResult { draw: self.draw });
            };
            self.flipped.push((seat, bit));
            return Ok(u32::from(bit));
        }
        if !matches!(purpose, Purpose::Pick | Purpose::Order) {
            return Err(ChanceError::BadResult { draw: self.draw });
        }
        if bound == 1 {
            return Ok(0); // One card to pick from: the log keeps no result of it.
        }
        match self.give.pop_front() {
            Some(Give::Value(v)) if v < bound => Ok(v),
            _ => Err(ChanceError::BadResult { draw: self.draw }),
        }
    }

    fn shuffle(&mut self, order: &mut [u16]) -> Result<(), ChanceError> {
        self.draw += 1;
        match self.give.pop_front() {
            Some(Give::Order(o)) if o.len() == order.len() => {
                order.copy_from_slice(&o);
                Ok(())
            }
            _ => Err(ChanceError::BadResult { draw: self.draw }),
        }
    }
}

/// A shuffle given the partner's result: the library's slots as it found them,
/// the refs the slots then take, how many cards leave from the top.
struct Told1 {
    seat: u8,
    slots: Vec<u16>,
    named: Vec<u16>,
    left: usize,
    /// How many tokens lie at the bottom, until they cease to exist.
    tokens: usize,
    line: String,
}

/// The order that makes the library `have` (by ref, top first; a token has
/// [`REF_NONE`]) the partner's: the cards its record no longer holds on top, as
/// they left, then its library (`theirs`), then the tokens, which the partner's
/// library never holds: they cease to exist before anyone looks (CR 111.7,
/// 111.8, 704.5d). With the order, the refs the positions take: a card that left
/// keeps its own, the rest take the partner's. `None` when the cards differ or
/// not exactly `left` of them are missing.
fn told_order(have: &[u16], theirs: &Supplied, left: usize) -> Option<(Vec<u16>, Vec<u16>)> {
    let tokens = have.iter().filter(|&&r| r == REF_NONE).count();
    let end: Vec<u16> = theirs
        .perm
        .iter()
        .map(|&p| theirs.refs.get(usize::from(p)).copied())
        .collect::<Option<_>>()?;
    let gone = |r: &u16| *r != REF_NONE && !end.contains(r);
    let mut cards: Vec<u16> = have.iter().copied().filter(gone).collect();
    if cards.len() != left || cards.len() + end.len() + tokens != have.len() {
        return None;
    }
    cards.sort_unstable();
    let mut named = cards.clone();
    cards.extend_from_slice(&end);
    named.extend_from_slice(&theirs.refs);
    named.resize(have.len(), REF_NONE);
    let last = (0..have.len()).filter(|&i| have[i] == REF_NONE).map(Some);
    let order = cards
        .iter()
        .map(|c| have.iter().position(|h| h == c))
        .chain(last)
        .map(|i| i.and_then(|i| u16::try_from(i).ok()))
        .collect::<Option<_>>()?;
    Some((order, named))
}

impl<P: Program> CanonSession<'_, P> {
    /// Every seat's hand slots, in zone order.
    fn hand_slots(&mut self) -> Vec<Vec<u16>> {
        let r = EmitStore::regions(self.g);
        (0..r.n)
            .map(|s| zone::segment(r.order, r.zones, r.index, zone::hand(s)).to_vec())
            .collect()
    }

    /// Applies one answer, with the partner's random results where it has them.
    pub(super) fn apply_followed(&mut self, d: &Decision, idx: u16) -> Result<Outcome, StepError> {
        let any = |f: &crate::canon_shuffle_follow::ShuffleFollow| f.any(self.k);
        if !self.out.chance.share || !self.out.chance.follow.as_ref().is_some_and(any) {
            return self.apply_own(d, idx);
        }
        let saved = crate::canon_state::Saved::take(self.g, self.d, self.x);
        let (rng, mark) = (self.rng.clone(), self.out.chance.mark());
        let hands = self.hand_slots();
        let first = self.apply_own(d, idx)?;
        let Some(draws) = self.out.chance.step_draws(mark, &hands) else {
            return Ok(first);
        };
        let picks = draws
            .iter()
            .any(|w| matches!(w, StepDraw::Pick { .. } | StepDraw::Flip { .. }));
        // Cards left the library after its shuffle, here or in the partner's
        // record: a revealed top card may stay in one and not in the other.
        let drawn = |w: &StepDraw| match w {
            StepDraw::Shuffle {
                seat, before, left, ..
            } => {
                let theirs = self.out.chance.follow.as_ref();
                let theirs = theirs.map_or(Vec::new(), |f| f.shuffles_left(*seat, self.k));
                !left.is_empty() || theirs.iter().any(|t| t.perm.len() != before.len())
            }
            StepDraw::Pick { .. } | StepDraw::Flip { .. } => false,
        };
        if !picks && !draws.iter().any(drawn) {
            return Ok(first);
        }
        let back = |s: &mut Self| {
            saved.restore(s.g, s.d, s.x);
            s.rng = rng.clone();
            s.out.chance.restore(mark).is_ok()
        };
        if !back(self) {
            return Ok(first);
        }
        if let Some((mut told, shuffled, gone)) = self.told(&draws) {
            let again = {
                let mut env = Env::new(&mut told, self.book, &mut *self.x);
                let (g, dv, log) = (&mut *self.g, &mut *self.d, &mut self.out.chance);
                xe_engine_step(|| {
                    apply::<Full, ChanceLog, St, Told>(g, dv, log, &mut env, d.tag, idx)
                })
            };
            if let Ok(o) = again
                && told.give.is_empty()
                && self.told_fits(mark, shuffled, &gone, &told.flipped)
            {
                return Ok(o);
            }
            if !back(self) {
                return Err(StepError::OutOfRange);
            }
        }
        self.apply_own(d, idx)
    }

    /// The partner's results for `draws`, on the state before the step: the
    /// source, the shuffles it answers, and the slots it discards.
    fn told(&mut self, draws: &[StepDraw]) -> Option<(Told, Vec<Told1>, Vec<u16>)> {
        let (mut told, mut shuffled, mut gone) = (Told::default(), Vec::new(), Vec::new());
        if draws.iter().any(|w| matches!(w, StepDraw::Flip { .. })) {
            let theirs = self.out.chance.follow.as_ref()?.flips(self.k);
            if theirs.is_empty() {
                return None;
            }
            told.flips.extend(theirs);
        }
        for w in draws {
            match w {
                StepDraw::Flip { .. } => {}
                StepDraw::Pick {
                    seat, bound, hand, ..
                } => {
                    let theirs = self.out.chance.follow.as_ref()?.discards(*seat, self.k);
                    let hand: Vec<u16> =
                        hand.iter().copied().filter(|s| !gone.contains(s)).collect();
                    // Only a pick from the whole hand: the cost's filter is not known here.
                    if hand.len() != *bound as usize {
                        return None;
                    }
                    let refs: Vec<Option<u16>> =
                        hand.iter().map(|&s| self.refs.ref_of(self.g, s)).collect();
                    let at = theirs
                        .iter()
                        .find_map(|r| refs.iter().position(|h| *h == Some(*r)))?;
                    gone.push(hand[at]);
                    told.give.push_back(Give::Value(u32::try_from(at).ok()?));
                }
                StepDraw::Shuffle {
                    seat,
                    order,
                    before,
                    left,
                } => {
                    let theirs = self
                        .out
                        .chance
                        .follow
                        .as_ref()?
                        .shuffles_left(*seat, self.k);
                    let own =
                        |w: &&StepDraw| matches!(w, StepDraw::Shuffle { seat: s, .. } if s == seat);
                    let have: Vec<u16> = before
                        .iter()
                        .map(|&s| self.refs.dealt_ref(s).unwrap_or(REF_NONE))
                        .collect();
                    let tokens = have.iter().filter(|&&r| r == REF_NONE).count();
                    let gone = theirs
                        .first()
                        .and_then(|t| (before.len() - tokens).checked_sub(t.perm.len()));
                    let Some(gone) = gone.filter(|&n| n > 0 || !left.is_empty()) else {
                        told.give.push_back(Give::Order(order.clone()));
                        continue;
                    };
                    // A second record is a later step's when cards left the library between the two.
                    let later = theirs
                        .get(1)
                        .is_none_or(|t| t.perm.len() < theirs[0].perm.len());
                    if !later || draws.iter().filter(own).count() != 1 {
                        return None;
                    }
                    let (order, named) = told_order(&have, &theirs[0], gone)?;
                    let rec = ShuffleRec {
                        seat: *seat,
                        order: order.clone(),
                        before: None,
                    };
                    shuffled.push(Told1 {
                        seat: *seat,
                        slots: before.clone(),
                        named,
                        left: gone,
                        tokens,
                        line: r_line(self.out.game_idx, self.k, &rec, Some(&have)),
                    });
                    told.give.push_back(Give::Order(order));
                }
            }
        }
        Some((told, shuffled, gone))
    }

    /// Whether the second run ended where the partner's records say: each
    /// library is what its shuffle left but for cards still to leave, the
    /// discarded cards are in no hand, and every coin flip matched the
    /// partner's seat and count. Then the positions take the partner's refs.
    fn told_fits(
        &mut self,
        mark: FullMark,
        shuffled: Vec<Told1>,
        gone: &[u16],
        flipped: &[(u8, u8)],
    ) -> bool {
        let logged = self.out.chance.flips_since(mark);
        if logged.len() != flipped.len()
            || !logged
                .iter()
                .zip(flipped)
                .all(|(&(s1, _), &(s2, _))| s1 == s2)
        {
            return false;
        }
        let libs = self.library_slots();
        // Cards may still be about to leave: a later step of the same window
        // puts a revealed card onto the battlefield.
        let fits = |t: &Told1| {
            let end = libs.get(usize::from(t.seat));
            let stands = |l: &Vec<u16>, m: usize| {
                let slots = &t.slots[..t.slots.len() - m];
                (0..=t.left).any(|n| *l == slots[n..])
            };
            end.is_some_and(|l| stands(l, 0) || stands(l, t.tokens))
        };
        let r = EmitStore::regions(self.g);
        let held = |s: &u16| {
            (0..r.n).any(|p| zone::segment(r.order, r.zones, r.index, zone::hand(p)).contains(s))
        };
        if !shuffled.iter().all(fits) || gone.iter().any(held) {
            return false;
        }
        for t in shuffled {
            if !self.refs.relabel(&t.slots, &t.named) {
                return false;
            }
            if let Some(f) = self.out.chance.follow.as_mut() {
                f.take(t.seat, self.k);
            }
            self.out.chance.settled.push((t.seat, t.line));
        }
        if let Some(f) = self.out.chance.follow.as_mut() {
            f.take_flips(self.k, flipped.len());
        }
        self.out.chance.share_draws(mark);
        true
    }

    /// Applies one answer with the game's own random results.
    fn apply_own(&mut self, d: &Decision, idx: u16) -> Result<Outcome, StepError> {
        let mut env = Env::new(&mut self.rng, self.book, &mut *self.x);
        let (g, dv, log) = (&mut *self.g, &mut *self.d, &mut self.out.chance);
        let out = xe_engine_step(|| {
            apply::<Full, ChanceLog, St, CountingRng>(g, dv, log, &mut env, d.tag, idx)
        });
        self.refs.note_made(self.out.chance.take_made());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two of five cards were drawn after the shuffle: they go on top and keep
    /// their refs, and the rest is the partner's library with its names.
    #[test]
    fn the_cards_missing_in_the_record_go_on_top() {
        let theirs = Supplied {
            perm: vec![2, 0, 1],
            refs: vec![16, 18, 20],
        };
        let have = [16, 17, 18, 19, 20];
        let (order, named) = told_order(&have, &theirs, 2).unwrap();
        assert_eq!(order, [1, 3, 4, 0, 2]);
        assert_eq!(named, [17, 19, 16, 18, 20]);
        assert_eq!(told_order(&have, &theirs, 1), None, "one card too many");
        assert_eq!(told_order(&[16, 17, 18, 19, 21], &theirs, 2), None);
        // A token shuffled in is under the partner's library (CR 111.7).
        let token = [16, REF_NONE, 18, 19, 20];
        let (order, named) = told_order(&token, &theirs, 1).unwrap();
        assert_eq!(order, [3, 4, 0, 2, 1]);
        assert_eq!(named, [19, 16, 18, 20, REF_NONE]);
        assert_eq!(told_order(&token, &theirs, 2), None);
    }

    #[test]
    fn the_source_gives_its_list_and_nothing_else() {
        let mut t = Told::default();
        t.give.push_back(Give::Value(2));
        t.give.push_back(Give::Order(vec![1, 0]));
        assert_eq!(t.chance(Purpose::Pick, 3), Ok(2));
        let mut two = [0, 0];
        assert_eq!(t.shuffle(&mut two), Ok(()));
        assert_eq!(two, [1, 0]);
        assert!(t.chance(Purpose::Pick, 3).is_err());
        assert_eq!(t.chance(Purpose::Pick, 1), Ok(0), "one card");
        t.give.push_back(Give::Value(3));
        assert!(t.chance(Purpose::Pick, 3).is_err(), "past the bound");
        // Coin flips draw only from `flips`, never from `give`, and die rolls are refused.
        t.give.push_back(Give::Value(0));
        t.flips.extend([(1, 0), (0, 1)]);
        assert!(t.chance(Purpose::Die, 6).is_err());
        assert_eq!(t.chance(Purpose::Coin, 2), Ok(0));
        assert_eq!(t.chance(Purpose::Coin, 2), Ok(1));
        assert!(t.chance(Purpose::Coin, 2).is_err());
        assert_eq!(t.flipped, [(1, 0), (0, 1)]);
    }
}
