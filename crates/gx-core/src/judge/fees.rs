//! `gx-core::judge::fees`: the order of the mana abilities where some cost mana (CR 601.2g,
//! 602.2b, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md), "The judge".
//!
//! What is made without mana comes first: it takes nothing another activation needs. Of those
//! that cost mana each that can be made is tried next, for as long as the mana made and still to
//! come could pay everything ([`super::flow`]).
//!
//! An ability nothing but its mana cost limits ([`super::endless`]) turns `c` units into one. In a
//! payment with as few activations as can be, none of its uses goes back to an earlier one through
//! such abilities alone: the earlier mana would have done. So the units each use goes back to,
//! made by other means, are its own, `c` of them or more, and `units / c` uses are enough.

use super::order::{Left, make, mana};
use super::search::{NONE, Search, bits, own, user};
use super::{How, OBJS, Plan, Question, Step, TAKES, Use, Why, endless, fee_of, flow, use_of};

/// What does not change while the order is searched.
struct Run {
    /// The generic pips paid without mana.
    generic: u32,
    /// The units made by abilities other than the endless ones, and the life left for these.
    units: u32,
    life: u32,
}

/// An ability [`settle`] can use as often as mana lets it.
pub(super) fn turns(q: &Question<'_>, u: &Use) -> bool {
    endless(q, u) && !q.shut(u) && u.add.units() == 1
}

/// Whether the payment `s` settled on uses an ability that costs mana, or could.
pub(super) fn asked(s: &Search<'_>) -> bool {
    let uses = s.q.uses.iter().zip(&s.reps);
    uses.into_iter()
        .any(|(u, &r)| (r > 0 && u.fee != 0) || turns(s.q, u))
}

/// Writes into `plan` an order of the activations `s` settled on in which every mana cost is paid
/// from mana made before and the total from what is left; `false` when there is none, or the
/// search stopped.
pub(super) fn settle(s: &mut Search<'_>, life: u32, plan: &mut Plan) -> bool {
    let q = s.q;
    let pool = q
        .pool
        .iter()
        .map(|&w| u32::from(gx_state::event::mana::count(w)));
    let mut run = Run {
        generic: s.dug(),
        units: pool.sum(),
        life,
    };
    for (u, &r) in q.uses.iter().zip(&s.reps) {
        run.generic += u32::from(u.add.generic) * u32::from(r);
        run.units += u.add.units() * u32::from(r);
    }
    plan.len = 0;
    if run.next(s, Left::of(s), plan) {
        return true;
    }
    // Which of two of them goes first for one cost is not tried both ways.
    let away = |x: usize| s.leave_of(x);
    let two = |x: usize| away(x) != NONE && bits(s.turners).any(|y| y < x && away(y) == away(x));
    // Nor which of two objects that leave later is tapped first.
    let leaver = |u: usize, x: usize| {
        let p = s.tap_of(x);
        user(p) == Some(u as u8) && p != own(u) && user(away(x)).is_some()
    };
    let several = |u: usize| (0..OBJS).filter(|&x| leaver(u, x)).count() > 1;
    let late = (0..s.reps.len()).any(|u| s.reps.get(u).is_some_and(|&r| r > 1) && several(u));
    s.doubt |= bits(s.turners).any(two) || late || paired(s);
    false
}

impl Run {
    /// Finds an order for what is `left` after the steps of `plan`.
    fn next(&self, s: &mut Search<'_>, mut left: Left, plan: &mut Plan) -> bool {
        let from = plan.len;
        if !free(s, &mut left, plan) {
            s.stop = Some(Why::Room);
        }
        let over = !(0..s.q.uses.len()).any(|u| open(s, &left, u));
        if over && self.pays(s, &left, plan, false) {
            // Nothing is in the way of what is done as the total is paid but room.
            let done = mana(s, plan, &mut left, true);
            s.stop = s.stop.or((!done).then_some(Why::Room));
            return done;
        }
        let ends = over && s.turners == 0;
        if !ends && self.pays(s, &left, plan, s.turners != 0) {
            let hit = self.costly(s, &left, plan) || self.turn(s, &left, plan);
            if hit {
                return true;
            }
        }
        plan.len = from;
        false
    }

    /// Tries each activation settled on that can be made next, and goes on.
    fn costly(&self, s: &mut Search<'_>, left: &Left, plan: &mut Plan) -> bool {
        (0..s.q.uses.len()).any(|u| {
            let mut then = *left;
            let met = (0..u).any(|v| open(s, left, v) && twins(s, v, u));
            if met || !open(s, left, u) {
                return false;
            }
            let step = then.next(s, u);
            step.is_some_and(|step| self.step(s, step, then, plan))
        })
    }

    /// Tries one more use of each endless ability, and goes on.
    fn turn(&self, s: &mut Search<'_>, left: &Left, plan: &mut Plan) -> bool {
        let q = s.q;
        q.uses.iter().enumerate().any(|(u, a)| {
            let here = left.here >> (a.obj & 31) & 1 != 0;
            let step = Step {
                by: u as u8,
                times: 1,
                took: [0; TAKES],
            };
            here && turns(q, a) && self.room(s, u, plan) && self.step(s, step, *left, plan)
        })
    }

    /// Takes `step`, and goes on with what is `left` after it.
    fn step(&self, s: &mut Search<'_>, step: Step, left: Left, plan: &mut Plan) -> bool {
        let len = plan.len;
        if s.stop.is_none() && !plan.push(step) {
            s.stop = Some(Why::Room);
        }
        if s.stop.is_none() && self.next(s, left, plan) {
            return true;
        }
        plan.len = len;
        false
    }

    /// Whether the endless ability `u` is worth one more use after `plan`, and its life is there.
    fn room(&self, s: &Search<'_>, u: usize, plan: &Plan) -> bool {
        let a = use_of(s.q, u as u8);
        let each = fee_of(s.q, &a).map_or(1, |f| f.units());
        let used = plan.steps().iter().filter(|t| usize::from(t.by) == u);
        let life = |t: &Step| {
            let a = use_of(s.q, t.by);
            if turns(s.q, &a) { u32::from(a.life) } else { 0 }
        };
        let spent: u32 = plan.steps().iter().map(life).sum();
        (used.count() as u32) < self.units / each && spent + u32::from(a.life) <= self.life
    }

    /// Whether what is made and still to come could pay every cost and the total.
    fn pays(&self, s: &mut Search<'_>, left: &Left, plan: &Plan, turns: bool) -> bool {
        if s.stop.is_some() || !s.ask() {
            return false;
        }
        let ok = flow::fits(s.q, plan.steps(), &left.reps, turns, self.generic);
        if ok.is_none() {
            s.stop = Some(Why::Room);
        }
        ok == Some(true)
    }
}

/// Whether `u` is still to be activated before the total is paid.
fn open(s: &Search<'_>, left: &Left, u: usize) -> bool {
    left.reps(u) > 0 && !use_of(s.q, u as u8).late
}

/// Makes every activation that costs no mana, as far as it can go; `false` when the plan is full.
/// What moves an object with an endless ability away waits its turn with those that cost mana.
fn free(s: &Search<'_>, left: &mut Left, plan: &mut Plan) -> bool {
    make(s, plan, left, |u| {
        let a = use_of(s.q, u as u8);
        let ends = bits(s.turners).any(|x| user(s.leave_of(x)) == Some(u as u8));
        a.fee == 0 && !a.late && !ends
    })
}

/// Whether abilities `v` and `u` are the same but for their objects, and neither object is used
/// for anything after.
fn twins(s: &Search<'_>, v: usize, u: usize) -> bool {
    let (a, b) = (use_of(s.q, v as u8), use_of(s.q, u as u8));
    let alone = |a: &Use| {
        let takes = a.takes.iter().any(|t| t.n > 0);
        !a.leaves && !takes && s.leave_of(a.obj.into()) == NONE
    };
    let named = Use {
        obj: a.obj,
        tag: a.tag,
        ..b
    };
    a == named && alone(&a) && alone(&b)
}

/// Whether which objects of a cost go together was tried one way only: an ability made more than
/// once taps and gives up objects for one cost, or a card one use puts into the graveyard pays
/// another, and one of the two is made more than once or they are one.
pub(super) fn paired(s: &Search<'_>) -> bool {
    let part = |u: usize, how: fn(How) -> bool| {
        let mut parts = (0..TAKES).map(|k| s.take(u, k));
        parts.any(|(n, _, h)| n > 0 && how(h))
    };
    let often = |u: usize| s.reps.get(u).is_some_and(|&r| r > 1);
    let both = |u| part(u, |h| h == How::Tap) && part(u, |h| h != How::Tap);
    let fed = |x: usize| {
        let by = user(s.leave_of(x)).map(usize::from);
        let to = user(s.yard_of(x)).map(usize::from);
        let more = to.is_some_and(|u| often(u) && part(u, |h| h != How::Yard));
        s.yard_of(x) != NONE && (by == to || by.is_some_and(often) || more)
    };
    (0..s.reps.len()).any(|u| often(u) && both(u)) || (0..OBJS).any(fed)
}
