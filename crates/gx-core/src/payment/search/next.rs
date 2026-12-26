//! `gx-core::payment::search::next`: whether a payment can still be finished once a step is taken, with
//! mana abilities under way (CR 601.2g, 602.2b, 605.3a).
//!
//! Every answer that a payment asks for is such a step: a mana ability to activate, an object that a cost
//! takes, the type of a unit. [`search_next`] looks only at the ways that begin with it.
//!
//! Who pays for a mana ability in the middle of a payment has announced it and not paid yet, and the
//! payment is finished only when that ability is too. Such an ability is a row that the way has to use,
//! the last announced before the one ahead of it (CR 605.3c), with anything else before and between. An
//! ability with a mana cost that is announced now is one of them, not the first step: what pays for it
//! may be made after that.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use super::deep::{Run, deep};
use super::unit::{at, bits};
use super::{Ahead, Answer, Ask, End, Pos, SEEN, Search, Told, Why, divide, hard, search, split};
use crate::payment::search::plan::Plan;
use crate::payment::step::{May, bit};
use crate::payment::table::{PLAIN, Real, Row, Seat, Set};

/// Abilities under way at once that a question takes.
pub const BEGUN: usize = 4;

/// What a way has to hold.
#[derive(Clone, Copy, Debug, Default)]
pub struct Next<'a> {
    /// Its first step.
    pub first: Option<First>,
    /// The abilities announced and not yet paid for, the outermost first; each by its rows, a bit each.
    pub begun: &'a [u64],
    /// For each of them the row that has its ability beside those of other types, a bit; 0 for none. Such a
    /// row is one ability that adds one of several types, or as many abilities, and does not say which: one
    /// ability is not begun again before it has resolved (CR 605.3c), another can be.
    pub beside: &'a [u64],
    /// The last of them is announced now: the game does not have it under way yet.
    pub fresh: bool,
    /// Rows among them that nobody uses again once they are paid for: a limit on their uses is reached.
    pub last: u64,
    /// The objects that left on the way here, while an ability of theirs could be begun and not yet paid
    /// for: such a one still can be ([`Seat::may`]). They are in [`Seat::field`] and not in
    /// [`State::field`](crate::payment::table::State::field).
    pub gone: Set,
}

/// The step that is taken now: one ability, its mana cost paid from the pool as it is. The tap of a plain
/// source needs none of this: it is another position to ask from.
#[derive(Clone, Copy, Debug)]
pub struct First {
    /// Its rows, a bit each: any of them.
    pub rows: u64,
    /// What it surely picks.
    pub with: Set,
}

impl<'a> Next<'a> {
    /// Any way will do.
    pub const NONE: Self = Self {
        first: None,
        begun: &[],
        beside: &[],
        fresh: false,
        last: 0,
        gone: 0,
    };

    /// Whether any way will do.
    pub(super) const fn none(&self) -> bool {
        self.first.is_none() && self.begun.is_empty()
    }

    /// The sources of what is under way.
    pub(super) fn sources(&self, seat: &Seat) -> Set {
        let rows = bits(self.begun.iter().fold(0, |a, b| a | b));
        rows.fold(0, |s, i| s | bit(at(&seat.row, i).obj))
    }

    /// The place of row `i` among the first `owe` abilities under way.
    pub(super) fn place(&self, owe: u8, i: usize) -> Option<usize> {
        let mine = |b: &u64| b >> i & 1 != 0;
        self.begun.iter().take(owe.into()).position(mine)
    }

    /// Whether nobody can tell if row `i` may be begun while the first `owe` abilities are under way
    /// ([`Self::beside`]).
    pub(super) fn unsure(&self, owe: u8, i: usize) -> bool {
        self.beside.iter().take(owe.into()).any(|b| b >> i & 1 != 0)
    }

    /// Whether the way has gone on with an ability that the rules code has under way.
    pub(super) fn under_way(&self, owe: u8) -> bool {
        usize::from(owe) < self.begun.len() - usize::from(self.fresh)
    }
}

/// Whether `ask` can be paid by a way that holds `next`, `real` making the steps that the records do not
/// hold; without it the answer is [`Why::Open`] where one is needed.
#[cold]
#[inline(never)]
pub fn search_next(ask: &Ask, next: &Next, real: Option<&mut dyn Real>) -> Told {
    if next.begun.len() > BEGUN {
        return Told {
            answer: Answer::Limit(Why::Size),
            positions: 0,
        };
    }
    let mut plan = Plan::EMPTY;
    let Some(real) = real else {
        return match next.none() {
            true => search(ask, None),
            false => divide::each(ask, |ask| known(next, |next| alone(ask, next, &mut plan))),
        };
    };
    divide::each(ask, |ask| {
        let (mut run, mut seen) = (Run::new(&mut *real), [0; SEEN]);
        known(next, |next| {
            let answer = deep(ask, next, &mut plan, &mut run, &mut seen);
            Told {
                answer,
                positions: run.positions,
            }
        })
    })
}

/// What `search` says of the ways with `next`: of those that are surely allowed, and where none of them pays
/// and one of the others does, that it is not known ([`Next::beside`]).
fn known(next: &Next, mut search: impl FnMut(Next) -> Told) -> Told {
    let told = search(*next);
    if told.answer != Answer::No || next.beside.iter().all(|b| *b == 0) {
        return told;
    }
    let mut told = search(Next {
        beside: &[],
        ..*next
    });
    if told.answer == Answer::Yes {
        told.answer = Answer::Limit(Why::Open);
    }
    told
}

/// The end of `ask` and what can still come, and what it means when nothing pays. `gone`: [`Next::gone`].
pub(super) fn ends<'a>(ask: &'a Ask<'a>, gone: Set) -> ((End<'a>, Ahead), Answer) {
    let (rows, help, none) = split(ask);
    let end = End::new(ask, help, gone);
    ((end, Ahead::new(&end, rows)), none)
}

/// The question from the records alone.
pub(super) fn alone(ask: &Ask, next: Next, plan: &mut Plan) -> Told {
    if ask.play.own.len() > super::OWN || ask.play.plain.len() > PLAIN {
        return Told {
            answer: Answer::Limit(Why::Size),
            positions: 0,
        };
    }
    let (on, none) = ends(ask, next.gone);
    hard(ask, next, on, none, (&mut [0; SEEN], Some(plan)), None)
}

impl Search<'_, '_> {
    /// Whether row `i`, which is `r`, is worth a use in `p` and can have one, as far as the abilities under
    /// way go. Of those only the last one is, whatever it adds, and it is neither begun again nor paid for
    /// before that. Any other whose source has left was begun before it did, inside the last one under way.
    pub(super) fn can_be_next(&self, p: &Pos, i: usize, r: &Row) -> bool {
        match self.next.place(p.owe, i) {
            Some(k) => k + 1 == usize::from(p.owe),
            None => {
                self.useful(r)
                    && p.left & bit(r.obj) == 0
                    && self.next.last >> i & 1 == 0
                    && !self.next.unsure(p.owe, i)
            }
        }
    }

    /// What a use of row `i` makes of the abilities under way: `q` is the position after it.
    pub(super) fn follow(&self, q: &mut Pos, i: usize, depth: u8) {
        let ends = self.next.place(q.owe, i).is_some();
        q.owe -= u8::from(ends);
        // What was begun inside it is paid for before it (CR 605.3c), and nothing was begun before the
        // first step.
        if ends || depth == 0 && self.next.first.is_some() {
            q.left = self.seat.field & !q.s.field;
        }
    }

    /// [`Self::go`] for a way that begins with one of `rows`, which picks `with`.
    pub(super) fn first(&mut self, p: &Pos, rows: u64, with: Set) -> bool {
        let n = with.count_ones() as u8;
        // What plain sources can add is not in the pool yet.
        let (mut bare, mut held) = (*p, self.held);
        for (i, m) in self.ask.play.plain.iter().enumerate() {
            let k = usize::from(self.kinds.of(self.bills.reach(m.key, m.mask)));
            let n = m.n.saturating_sub(at(&self.ask.state.spent, i));
            if let (Some(u), Some(h)) = (bare.units.get_mut(k), held.get_mut(k)) {
                *u = u.saturating_sub(n.into());
                *h += u16::from(n);
            }
        }
        self.held = held;
        let p = &bare;
        for i in bits(rows) {
            let r = at(&self.seat.row, i);
            let set = self.seat.can_pick(&r, &p.s);
            if self.seat.may(&r, &p.s, self.end.first) != May::No
                && with & !set == 0
                && n <= r.n
                && self.pick(p, i, (set & !with, r.n - n), with, 0)
            {
                return true;
            }
            if self.halt {
                return false;
            }
        }
        false
    }
}
