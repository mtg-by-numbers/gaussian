//! Targets of the `heuristic` baseline (CR 601.2c).
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); the rules
//! are tabled in [`super`].
//!
//! The seat view does not say what a spell does, so the kind of effect is
//! read from what the legal list holds: a list with an opponent among its
//! seats is damage or drain; a list of objects with an opponent's among them
//! is removal; a list of objects of the seat's own only is a benefit.

use gx_encode::view::{Named, Object};
use gx_encode::{Pending, SeatView};

use super::{object, tie};
use crate::Ctx;

/// What a target choice names: `Some(own)` for a seat or object whose
/// controller is not the opponents'.
fn who(v: &SeatView<'_>, n: Named) -> Option<(Option<Object>, u8)> {
    match n {
        Named::Seat(r) => Some((None, r)),
        Named::Object(_) => object(v, n).map(|o| (Some(o), o.controller)),
        _ => None,
    }
}

/// The choice by one rule: the highest `key` among the listed choices that
/// `want` accepts; a tie goes to `draw`. Two passes over the list: the best
/// key with its count, then the `draw`-th match.
fn best(
    v: &SeatView<'_>,
    p: &Pending<'_>,
    cx: &Ctx,
    want: impl Fn(Option<Object>, u8) -> bool,
    key: impl Fn(Option<Object>, u8) -> i64,
) -> Option<usize> {
    let pending: Pending<'_> = *p;
    let o = v.options(&pending).ok()?;
    let k = |a: &gx_encode::view::Act| {
        who(v, a.target)
            .filter(|&(ob, r)| want(ob, r))
            .map(|(ob, r)| key(ob, r))
    };
    let mut top: Option<i64> = None;
    let mut n = 0usize;
    for a in o.iter() {
        match k(&a) {
            Some(x) if top.is_none_or(|t| x > t) => {
                top = Some(x);
                n = 1;
            }
            Some(x) if Some(x) == top => n += 1,
            _ => {}
        }
    }
    let top = top?;
    let k_at = tie(cx, n);
    let mut seen = 0usize;
    for (i, a) in o.iter().enumerate() {
        if k(&a) == Some(top) {
            if seen == k_at {
                return Some(i);
            }
            seen += 1;
        }
    }
    None
}

/// A target: damage to the opponent with the lowest life; else removal at the
/// opponents' object with the highest power; else a benefit at the seat's own
/// object with the highest power; else the first listed.
pub(super) fn pick(v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> Option<usize> {
    let power = |o: Option<Object>| o.map_or(0, |o| i64::from(o.power));
    best(
        v,
        p,
        cx,
        |ob, r| ob.is_none() && r != 0 && !v.seat_facts(r).left,
        |_, r| -i64::from(v.seat_facts(r).life),
    )
    .or_else(|| best(v, p, cx, |ob, r| ob.is_some() && r != 0, |ob, _| power(ob)))
    .or_else(|| best(v, p, cx, |ob, r| ob.is_some() && r == 0, |ob, _| power(ob)))
}
