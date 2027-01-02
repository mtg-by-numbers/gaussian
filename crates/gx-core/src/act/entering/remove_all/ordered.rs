//! `gx_core::act::entering::remove_all::ordered`: layer 4 for an entering permanent that changes its own
//! types (CR 613.8, 614.12).
//!
//! What others do to it may turn on what its own effects make of it, which are the newest. The order is
//! that of the layer walk: [`chars::depends`] says which effect waits for which, here asked of the one
//! object that enters, and [`chars::pick`] which comes next.

use gx_state::event::{EmitStore, Event};
use gx_view::ce;
use gx_view::ce::part::{Program, layer};
use gx_view::chars::{self, MAX_GROUPS};
use gx_view::derive::Source;

use super::project_own::{Own, entry, flush_own, meets_own, own_part, statics};
use super::{Cx, Made, Met, Prospective, apply_met, conditional, meets, stands};
use crate::act::entering::{changed, when};

/// One effect, all its parts of the layer.
#[derive(Clone, Copy)]
enum Effect {
    /// The `ce` entries from the first index up to the second.
    There(usize, usize),
    /// A static of its own, by index, and the number of its parts.
    Own(u8, u8),
    /// A row of [`Cx::added`].
    Given(usize),
}

/// The effects that the batch gives the permanent, one a row ([`changed::parts_in`]).
fn given<'a>(prog: &'a dyn Program, added: &'a [Event]) -> impl Iterator<Item = Effect> + use<'a> {
    let rows = added.iter().take_while(|r| !when::is(r)).count();
    (0..rows).filter_map(move |k| {
        changed::parts_in(prog, added.get(k..=k)?)
            .any(|p| p.layer == layer::L4)
            .then_some(Effect::Given(k))
    })
}

/// The own statics with a part of layer 4, those that define a characteristic or the others.
fn own<'a>(
    prog: &'a dyn Program,
    ent: &Prospective,
    cda: bool,
) -> impl Iterator<Item = Effect> + use<'a> {
    statics(prog, ent).filter_map(move |(idx, st)| {
        (0..st.parts)
            .filter_map(|i| own_part(prog, st, i))
            .any(|p| p.layer == layer::L4 && p.cda == cda)
            .then_some(Effect::Own(idx, st.parts))
    })
}

impl Effect {
    /// How its part `k` of the layer meets `to`; the answer to the first is kept in `to` (CR 613.6).
    fn part<G: EmitStore + Source + ?Sized>(
        self,
        g: &mut G,
        cx: &Cx<'_>,
        to: &mut Made,
        k: usize,
    ) -> Option<Met> {
        match self {
            Self::There(from, _) => {
                let e = ce::entry(cx.ch, from + k)?;
                if conditional(&e) && !stands(g, cx, &e) {
                    return None;
                }
                meets(&g.regions(), cx, to, &e)
            }
            Self::Own(idx, _) => {
                let st = cx
                    .prog
                    .statics(to.ent.card, to.ent.face)
                    .get(usize::from(idx))?;
                let part = own_part(cx.prog, st, k as u8).filter(|p| p.layer == layer::L4)?;
                meets_own(g, cx, to, (idx, &part))
            }
            Self::Given(row) => changed::parts_in(cx.prog, cx.added.get(row..=row)?)
                .nth(k)
                .filter(|p| p.layer == layer::L4)
                .map(|p| (p, true, to.ent.ctl, None)),
        }
    }

    /// How many parts [`Self::part`] is asked for.
    fn parts(self) -> usize {
        match self {
            Self::There(from, to) => to - from,
            Self::Own(_, parts) => usize::from(parts),
            Self::Given(_) => usize::from(ce::RECORD_PARTS),
        }
    }

    /// Whether what it applies to was settled in an earlier layer (CR 613.6).
    fn fixed(self, cx: &Cx<'_>, to: &Made) -> bool {
        match self {
            Self::There(from, _) => ce::entry(cx.ch, from).is_some_and(|e| {
                e.flags & ce::flag::MULTI != 0 && to.multi.lookup(e.effect).is_some()
            }),
            Self::Own(idx, _) => to.own.asked & Own::bit(idx) != 0,
            Self::Given(_) => true,
        }
    }

    /// Applies it whole.
    fn apply<G: EmitStore + Source + ?Sized>(self, g: &mut G, cx: &Cx<'_>, to: &mut Made) {
        for k in 0..self.parts() {
            let met = self.part(g, cx, to, k);
            let gone = apply_met(cx, to, met);
            to.lost |= gone && !matches!(self, Self::Own(..));
        }
    }

    /// Whether it depends on what makes `after` of `now` (CR 613.8a).
    fn waits<G: EmitStore + Source + ?Sized>(
        self,
        g: &mut G,
        cx: &Cx<'_>,
        (now, after): (&Made, &Made),
    ) -> bool {
        // CR 305.7, 613.8a: an effect that takes the ability changes whether a static of it exists.
        if matches!(self, Self::Own(..)) && after.lost && !now.lost && !self.fixed(cx, now) {
            return true;
        }
        let pair = (entry(cx.prog, &now.ent), entry(cx.prog, &after.ent));
        if pair.0 == pair.1 {
            return false;
        }
        let fixed = self.fixed(cx, now);
        let (mut now, mut after) = (now.clone(), after.clone());
        let parts = (0..self.parts()).filter_map(|k| {
            let was = self.part(g, cx, &mut now, k);
            let is = self.part(g, cx, &mut after, k);
            let part = was.or(is)?.0;
            Some((part, (was.is_some_and(|m| m.1), is.is_some_and(|m| m.1))))
        });
        chars::depends(cx.prog, (&pair.0, &pair.1), (fixed, true), parts)
    }
}

/// Applies all of layer 4 to `to`, whose first `ce` entry is `at`; returns the index after the last.
/// `None`, and nothing is done, where the permanent changes
/// no type of its own: the order is then that of the entries.
pub(super) fn layer<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    cx: &Cx<'_>,
    to: &mut Made,
    at: usize,
) -> Option<usize> {
    let changes =
        own(cx.prog, &to.ent, false).next().is_some() || given(cx.prog, cx.added).next().is_some();
    // Engine point (CR 613.8a, 614.12, wrong): its own effects come last, whatever waits for them.
    if !changes || gx_state::mutant::on("entering-own-types-come-last") {
        return None;
    }
    run(g, cx, to, at)
}

#[cold]
#[inline(never)]
fn run<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    cx: &Cx<'_>,
    to: &mut Made,
    at: usize,
) -> Option<usize> {
    let mut all = [Effect::Given(0); MAX_GROUPS];
    let (mut n, mut next) = (0, at);
    while let Some(e) = ce::entry(cx.ch, next).filter(|e| e.layer == layer::L4) {
        let from = next;
        next += 1;
        while ce::entry(cx.ch, next).is_some_and(|o| o.layer == layer::L4 && o.effect == e.effect) {
            next += 1;
        }
        // One that cannot reach what enters takes no place.
        let it = Effect::There(from, next);
        let probe = &mut to.clone();
        if (0..it.parts()).any(|k| it.part(g, cx, probe, k).is_some()) {
            *all.get_mut(n)? = it;
            n += 1;
        }
    }
    for e in own(cx.prog, &to.ent, false).chain(given(cx.prog, cx.added)) {
        *all.get_mut(n)? = e;
        n += 1;
    }
    let all = all.get(..n)?;
    // All have a place: from here on `to` changes.
    flush_own(g, cx, to, layer::L3);
    // A characteristic-defining ability is first and nothing waits for it (CR 613.3, 613.8a).
    for e in own(cx.prog, &to.ent, true) {
        e.apply(g, cx, to);
    }
    let mut applied = 0u64;
    for _ in 0..n {
        let mut waits = [0u64; MAX_GROUPS];
        for (y, by) in all
            .iter()
            .enumerate()
            .filter(|(y, _)| applied & 1 << y == 0)
        {
            let after = &mut to.clone();
            by.apply(g, cx, after);
            for (x, e) in all.iter().enumerate() {
                if x != y && applied & 1 << x == 0 && e.waits(g, cx, (to, after)) {
                    *waits.get_mut(x)? |= 1 << y;
                }
            }
        }
        let k = chars::pick(&waits, 0, applied, n)?;
        all.get(k)?.apply(g, cx, to);
        applied |= 1 << k;
    }
    to.own.upto = layer::L4;
    Some(next)
}
