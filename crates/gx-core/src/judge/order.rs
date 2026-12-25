//! `gx-core::judge::order`: puts the uses the search chose into an order (CR 605.3a, 118.3).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md), "The judge".
//!
//! An object leaves only after everything else it is used for. An activation takes nothing another
//! one still needs but by making an object leave, and that waits, so any activation that can be
//! made next is a right one: when none can and some are left, they form a circle.

use super::search::{NONE, Search, bits, own, part, user};
use super::{How, OBJS, Plan, Step, TAKES, USES};

/// The objects `xs` as a set.
fn set(xs: impl Iterator<Item = usize>) -> u32 {
    xs.fold(0, |m, x| m | 1 << x)
}

/// What is still to be done.
#[derive(Clone, Copy)]
pub(super) struct Left {
    /// Activations of each ability.
    pub(super) reps: [u8; USES],
    /// Objects not tapped yet for the cost they were given to, and not gone yet.
    tap: u32,
    pub(super) here: u32,
    /// Cards a mana ability put into the graveyard that a later cost takes.
    fell: u32,
}

/// Writes the activations of `s` into `plan` in an order that works; `false` when there is none.
pub(super) fn steps(s: &Search<'_>, plan: &mut Plan) -> bool {
    let mut left = Left::of(s);
    // What is done as the total is paid comes after every mana ability (CR 601.2g, 601.2h).
    mana(s, plan, &mut left, false) && mana(s, plan, &mut left, true)
}

/// The activations left, those made as the total is paid or the others.
pub(super) fn mana(s: &Search<'_>, plan: &mut Plan, left: &mut Left, late: bool) -> bool {
    let turn = |u: usize| super::use_of(s.q, u as u8).late == late;
    make(s, plan, left, turn) && (0..s.q.uses.len()).all(|u| !turn(u) || left.reps(u) == 0)
}

/// Makes the activations left of the abilities `turn` picks, as far as they can go; `false` when
/// the plan is full.
pub(super) fn make(
    s: &Search<'_>,
    plan: &mut Plan,
    left: &mut Left,
    turn: impl Fn(usize) -> bool,
) -> bool {
    loop {
        let mut moved = false;
        for u in (0..s.q.uses.len()).filter(|&u| turn(u)) {
            while left.reps.get(u).is_some_and(|&r| r > 0)
                && let Some(step) = left.next(s, u)
            {
                if !plan.push(step) {
                    return false;
                }
                moved = true;
            }
        }
        if !moved {
            return true;
        }
    }
}

impl Left {
    /// Everything `s` settled on.
    pub(super) fn of(s: &Search<'_>) -> Self {
        let helper = |&x: &usize| {
            let p = s.tap_of(x);
            p != NONE && user(p).is_some_and(|u| p != own(u.into()))
        };
        Self {
            reps: s.reps,
            tap: (0..OBJS).filter(helper).fold(0, |m, x| m | 1 << x),
            here: u32::MAX,
            fell: 0,
        }
    }

    pub(super) fn reps(&self, u: usize) -> u8 {
        self.reps.get(u).copied().unwrap_or(0)
    }

    /// Makes one activation of `u` (all of them when it takes no object and costs no mana), if
    /// what it takes is free to go.
    pub(super) fn next(&mut self, s: &Search<'_>, u: usize) -> Option<Step> {
        let a = super::use_of(s.q, u as u8);
        let has_takes = (0..TAKES).any(|k| s.take(u, k).0 > 0);
        let times = if a.fee != 0 || has_takes {
            1
        } else {
            self.reps(u)
        };
        let (mut took, mut tapped, mut gone) = ([0u32; TAKES], 0u32, 0u32);
        if has_takes {
            for how in [How::Tap, How::Leave, How::Exile, How::Yard] {
                for (k, t) in took.iter_mut().enumerate() {
                    if s.take(u, k).0 == 0 || s.take(u, k).2 != how {
                        continue;
                    }
                    *t = self.taken(s, (u, times), k, tapped)?;
                    (tapped, gone) = if how == How::Tap {
                        (tapped | *t, gone)
                    } else {
                        (tapped, gone | *t)
                    };
                }
            }
        }
        if a.leaves {
            if !self.done(s, a.obj.into(), (u, times), tapped) {
                return None;
            }
            gone |= 1 << a.obj;
        }
        self.tap &= !tapped;
        if gone != 0 {
            self.leave(s, gone);
        }
        if let Some(r) = self.reps.get_mut(u) {
            *r -= times;
        }
        Some(Step {
            by: u as u8,
            times,
            took,
        })
    }

    /// The objects cost part `k` of ability `u` takes now, `tapped` being taken already; `None` when
    /// too few are free to go.
    fn taken(&self, s: &Search<'_>, u: (usize, u8), k: usize, tapped: u32) -> Option<u32> {
        let ((n, from, how), p) = (s.take(u.0, k), part(u.0, k));
        let fell = if how == How::Yard { self.fell } else { 0 };
        let given = |&x: &usize| match how {
            How::Tap => s.tap_of(x) == p && self.tap >> x & 1 != 0,
            _ if fell >> x & 1 != 0 => s.yard_of(x) == p,
            _ => s.leave_of(x) == p && self.done(s, x, u, tapped),
        };
        let [first, then, rest] = self.turns(s, u, how, from & (self.here | fell));
        let turns = bits(first).chain(bits(then)).chain(bits(rest));
        let t = set(turns.filter(given).take(n.into()));
        (t.count_ones() >= n.into()).then_some(t)
    }

    /// The objects `gone` leave; those a later graveyard cost takes are there for it.
    fn leave(&mut self, s: &Search<'_>, gone: u32) {
        let later = |&x: &usize| (gone & self.here) >> x & 1 != 0 && s.yard_of(x) != NONE;
        self.fell = (self.fell & !gone) | set((0..OBJS).filter(later));
        self.here &= !gone;
    }

    /// The objects `from` that ability `u` may take, in the order it takes them: first what stands
    /// in the way of the least. Tapped: what then leaves for this same cost, then what leaves at
    /// all, then the rest. Moved: what turns no mana any more, then the rest.
    fn turns(&self, s: &Search<'_>, u: (usize, u8), how: How, from: u32) -> [u32; 3] {
        if how != How::Tap {
            return [from & !s.turners, 0, from & s.turners];
        }
        let away = |x: &usize| user(s.leave_of(*x));
        let soon = |x: &usize| away(x) == Some(u.0 as u8) && self.done(s, *x, u, 1 << x);
        let first = set(bits(from).filter(soon));
        let leaves = set(bits(from).filter(|x| away(x).is_some()));
        [first, leaves & !first, from & !leaves & !first]
    }

    /// Whether `x` is used for nothing more once `now` (an ability and how often) is activated,
    /// tapping `tapped`; an ability it gives another object is a use of it (CR 611.3b).
    fn done(&self, s: &Search<'_>, x: usize, (u, times): (usize, u8), tapped: u32) -> bool {
        if (self.tap & !tapped) >> (x & 31) & 1 != 0 {
            return false;
        }
        let (first, n) = s.block(x);
        !(first..first + n).any(|v| self.reps(v) > if v == u { times } else { 0 })
            && !(s.q.given && self.wanted(s, x, (u, times)))
    }

    /// Whether an ability that `x` gives another object is used once `now` is activated.
    #[cold]
    #[inline(never)]
    fn wanted(&self, s: &Search<'_>, x: usize, (u, times): (usize, u8)) -> bool {
        let mut uses = s.q.uses.iter().enumerate();
        uses.any(|(v, a)| {
            a.giver() >> (x & 31) & 1 != 0 && self.reps(v) > if v == u { times } else { 0 }
        })
    }
}
