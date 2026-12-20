//! `gx-core::replace::alike`: candidates whose order can change nothing.
//!
//! CR 616.1 has the affected player choose one effect after another. When every
//! candidate is the same ability under the same controller, and none carries a
//! state of its own, each choice leads to the same game, so the first one
//! applies and nobody is asked (07 "Replace frame step").

use super::{Bits, EmitStore, NIL, ReplEntry, ReplIndex, View, controller_of, repl_index, slot_of};
use gx_state::event::emit::shield_flag;
use gx_view::repl_index::{flags, routine};

/// Whether a routine's result is a function of the event, the source's card
/// and the source's controller alone. The others spend something of their
/// source: a shield row, a counter, the source itself.
fn stateless(id: u16) -> bool {
    matches!(
        routine::form(id),
        routine::DROP
            | routine::PREVENT
            | routine::MULTIPLY
            | routine::ADD
            | routine::REDIRECT
            | routine::REPEAT
            | routine::GAIN_INSTEAD
            | routine::EXILE_RIDER
            | routine::ZONE_REPL
                if !repl_index::everywhere::is_dredge(id)
    )
}

/// Whether the candidates `sub` (two or more, `first` the lowest of them) are
/// one ability several times over: equal entries but for their source, whose
/// sources are the same card under the same controller; mandatory, not for one
/// use, and [`stateless`]. Regeneration shields of one permanent also count:
/// equal but for the row each one spends (CR 701.19a). So do effects that each
/// prevent all of the damage, whoever made them ([`prevents_all`]).
///
/// Most choices are between two different effects, so the second entry's
/// routine is compared before anything else is read.
/// Engine point (CR 616.1): the wrong engine orders no two effects.
#[inline]
pub(super) fn never_ordered() -> bool {
    gx_state::mutant::on("replacements-never-ordered")
}

#[inline]
pub(super) fn all<G: EmitStore + ?Sized>(
    g: &mut G,
    idx: &ReplIndex<'_>,
    ch: &View<'_>,
    sub: &Bits,
    first: (usize, &ReplEntry),
) -> bool {
    if never_ordered() {
        return true;
    }
    let mut m = *sub;
    repl_index::remove(&mut m, first.0);
    repl_index::first(&m).is_some_and(|j| idx.entry(j).routine == first.1.routine)
        && same(g, idx, ch, m, first.1)
}

/// [`all`] once the routines of `e` and the lowest of the others, `rest`, are
/// equal: first the entries, and the sources only when no entry differs.
#[cold]
#[inline(never)]
fn same<G: EmitStore + ?Sized>(
    g: &mut G,
    idx: &ReplIndex<'_>,
    ch: &View<'_>,
    rest: Bits,
    e: &ReplEntry,
) -> bool {
    if prevents_all(g, e) {
        let mut m = rest;
        while let Some(j) = repl_index::first(&m) {
            repl_index::remove(&mut m, j);
            if !prevents_all(g, &idx.entry(j)) {
                return false;
            }
        }
        return !gx_state::mutant::on("prevent-all-always-asked");
    }
    let regen = routine::form(e.routine) == routine::REGENERATE
        && !gx_state::mutant::on("regeneration-shields-always-asked");
    if (e.shield != NIL && !regen)
        || e.flags() & (flags::OPTIONAL | flags::ONCE) != 0
        || !(regen || stateless(e.routine))
    {
        return false;
    }
    let mut m = rest;
    while let Some(j) = repl_index::first(&m) {
        repl_index::remove(&mut m, j);
        let mut o = idx.entry(j);
        if regen {
            // Shields of one permanent (the source is the recipient) are exact
            // copies; each spends a row of its own, a static one spends none.
            if o.source != e.source || (o.shield == NIL) != (e.shield == NIL) {
                return false;
            }
            o.shield = e.shield;
        }
        o.source = e.source;
        if o != *e {
            return false;
        }
    }
    let Some(whose) = origin(g, ch, e.source) else {
        return false;
    };
    let mut m = rest;
    while let Some(j) = repl_index::first(&m) {
        repl_index::remove(&mut m, j);
        if origin(g, ch, idx.entry(j).source) != Some(whose) {
            return false;
        }
    }
    true
}

/// Whether `e` prevents all of the event's damage and nothing else: no amount is
/// spent, nothing rides on it and it is not for one use. The event is gone
/// whichever of several such effects applies (CR 615.1, 615.6, 616.1f).
fn prevents_all<G: EmitStore + ?Sized>(g: &mut G, e: &ReplEntry) -> bool {
    let row = g.regions().shields.get(usize::from(e.shield)).copied();
    let all = match routine::form(e.routine) {
        routine::PREVENT => routine::arg(e.routine) == routine::ALL,
        routine::SHIELD => row.is_some_and(|s| s.remaining == u16::MAX),
        _ => false,
    };
    all && e.flags() & (flags::OPTIONAL | flags::ONCE) == 0
        && row.is_none_or(|s| s.flags & shield_flag::ONCE == 0)
}

/// The card and the controller of the object at `source`.
fn origin<G: EmitStore + ?Sized>(g: &mut G, ch: &View<'_>, source: u32) -> Option<(u16, u8)> {
    let si = slot_of(g, source)?;
    let card = g.regions().slots.get(si)?.card;
    Some((card, controller_of(g, ch, source)?))
}
