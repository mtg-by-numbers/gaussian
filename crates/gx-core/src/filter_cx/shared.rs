//! `gx-core::filter_cx::shared`: whether a candidate has something in common with some object of the
//! filter's set (CR 109.3, 201.2a, 205.3): the answer depends on the candidate, so each site that
//! compiles such a filter asks here for each one it looks at.

use gx_prog::filter::{Candidate, Filter, FilterCx, Operand, atom};
use gx_state::store::d06_layers::ChEntry;
use gx_view::ce::part::Program;
use gx_view::chars::{self, shared};
use gx_view::derive::{Source, View};

/// Sets [`atom::worn::SHARES_SET`] of candidate `c`, the object in slot `si`, by [`bit`].
#[inline]
pub(crate) fn fill<G: Source + ?Sized>(
    c: &mut Candidate,
    f: &Filter,
    g: &G,
    view: (&View<'_>, &dyn Program),
    of: (usize, &FilterCx),
) {
    c.worn |= bit(f, g, view, of);
}

/// [`fill`] of an object that is gone, by the entry `e` it had as it left (CR 608.2h).
#[inline]
pub(crate) fn fill_departed<G: Source + ?Sized>(
    c: &mut Candidate,
    f: &Filter,
    g: &G,
    view: (&View<'_>, &dyn Program),
    (e, fx): (&ChEntry, &FilterCx),
) {
    c.worn |= f
        .shared_set()
        .map_or(0, |o| ask(o, g, view, (None, Some(*e), fx)));
}

/// [`atom::worn::SHARES_SET`] when `f` compares the object in slot `si` with a set
/// ([`Filter::shared_set`]) and they have it in common, else 0: one test for a filter that does not.
#[inline]
pub(crate) fn bit<G: Source + ?Sized>(
    f: &Filter,
    g: &G,
    view: (&View<'_>, &dyn Program),
    (si, fx): (usize, &FilterCx),
) -> u8 {
    f.shared_set().map_or(0, |o| {
        ask(o, g, view, (Some(si), chars::get(view.0, si), fx))
    })
}

#[cold]
#[inline(never)]
fn ask<G: Source + ?Sized>(
    o: &Operand,
    g: &G,
    (v, prog): (&View<'_>, &dyn Program),
    (own, e, fx): (Option<usize>, Option<ChEntry>, &FilterCx),
) -> u8 {
    // Engine point (CR 109.3): wrong, the set is not read.
    if gx_state::mutant::on("shared-set-unread") {
        return 0;
    }
    let Some(e) = e else {
        return 0;
    };
    let facts = g.facts();
    // Engine point (CR 201.2a): wrong, "another" of the set is the object itself too.
    let own = own.filter(|_| !gx_state::mutant::on("shared-set-counts-itself"));
    let who = super::read::whose(facts.slots, fx);
    if shared::with_set(prog, &facts, v, (own, &e), (o, who)) {
        atom::worn::SHARES_SET
    } else {
        0
    }
}
