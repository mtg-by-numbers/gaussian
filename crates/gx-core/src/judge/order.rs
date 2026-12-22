//! `gx-core::judge::order`: puts the uses the search chose into an order (CR 605.3a, 118.3).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md), "The judge".
//!
//! An object leaves only after everything else it is used for. An activation takes nothing another
//! one still needs but by making an object leave, and that waits, so any activation that can be
//! made next is a right one: when none can and some are left, they form a circle.

use super::search::{NONE, Search, bits, own, part, user};
use super::{How, OBJS, Plan, Step, TAKES, USES};

/// What is still to be done.
struct Left {
    /// Activations of each ability.
    reps: [u8; USES],
    /// Objects not tapped yet for the cost they were given to, and not gone yet.
    tap: u32,
    here: u32,
}

/// Writes the activations of `s` into `plan` in an order that works; `false` when there is none.
pub(super) fn steps(s: &Search<'_>, plan: &mut Plan) -> bool {
    let helper = |&x: &usize| {
        let p = s.tap_of(x);
        p != NONE && user(p).is_some_and(|u| p != own(u.into()))
    };
    let mut left = Left {
        reps: s.reps,
        tap: (0..OBJS).filter(helper).fold(0, |m, x| m | 1 << x),
        here: u32::MAX,
    };
    // What is done as the total is paid comes after every mana ability (CR 601.2g, 601.2h).
    mana(s, plan, &mut left, false) && mana(s, plan, &mut left, true)
}

/// The activations left, those made as the total is paid or the others.
fn mana(s: &Search<'_>, plan: &mut Plan, left: &mut Left, late: bool) -> bool {
    let turn = |u: &usize| super::use_of(s.q, *u as u8).late == late;
    loop {
        let mut moved = false;
        for u in (0..s.q.uses.len()).filter(turn) {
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
            return (0..s.q.uses.len()).filter(turn).all(|u| left.reps(u) == 0);
        }
    }
}

impl Left {
    fn reps(&self, u: usize) -> u8 {
        self.reps.get(u).copied().unwrap_or(0)
    }

    /// Makes one activation of `u` (all of them when it takes no object), if what it takes is
    /// free to go.
    fn next(&mut self, s: &Search<'_>, u: usize) -> Option<Step> {
        let a = super::use_of(s.q, u as u8);
        let takes = (0..TAKES).any(|k| s.take(u, k).0 > 0);
        let times = if takes { 1 } else { self.reps(u) };
        let (mut took, mut tapped, mut gone) = ([0u32; TAKES], 0u32, 0u32);
        for how in [How::Tap, How::Leave, How::Exile, How::Yard] {
            for (k, t) in took.iter_mut().enumerate() {
                let (n, from, h) = s.take(u, k);
                if n == 0 || h != how {
                    continue;
                }
                let p = part(u, k);
                let given = |&x: &usize| match how {
                    How::Tap => s.tap_of(x) == p && self.tap >> x & 1 != 0,
                    _ => s.leave_of(x) == p && self.done(s, x, (u, times), tapped),
                };
                *t = bits(from & self.here)
                    .filter(given)
                    .take(n.into())
                    .fold(0, |m, x| m | 1 << x);
                if t.count_ones() < n.into() {
                    return None;
                }
                (tapped, gone) = if how == How::Tap {
                    (tapped | *t, gone)
                } else {
                    (tapped, gone | *t)
                };
            }
        }
        if a.leaves {
            if !self.done(s, a.obj.into(), (u, times), tapped) {
                return None;
            }
            gone |= 1 << a.obj;
        }
        self.tap &= !tapped;
        self.here &= !gone;
        if let Some(r) = self.reps.get_mut(u) {
            *r -= times;
        }
        Some(Step {
            by: u as u8,
            times,
            took,
        })
    }

    /// Whether `x` is used for nothing more once `now` (an ability and how often) is activated,
    /// tapping `tapped`.
    fn done(&self, s: &Search<'_>, x: usize, (u, times): (usize, u8), tapped: u32) -> bool {
        let more = |(v, a): (usize, &super::Use)| {
            usize::from(a.obj) == x && self.reps(v) > if v == u { times } else { 0 }
        };
        (self.tap & !tapped) >> x & 1 == 0 && !s.q.uses.iter().enumerate().any(more)
    }
}
