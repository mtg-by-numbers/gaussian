//! `gx-core::replace::alike`: candidates whose order can change nothing.
//!
//! CR 616.1 has the affected player choose one effect after another. When every
//! candidate is the same ability under the same controller, and none carries a
//! state of its own, each choice leads to the same game, so the first one
//! applies and nobody is asked (07 "Replace frame step").

use super::zone_redirect::{TAPPED, UNTAPPED};
use super::{Bits, EmitStore, NIL, ReplEntry, ReplIndex, View, controller_of, repl_index, slot_of};
use gx_state::event::Event;
use gx_state::event::emit::{enter_face, shield_flag};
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
/// sources have it from the same card under the same controller; mandatory, not for one
/// use, [`stateless`], and nothing is done to the source itself ([`super::body::on_source`]). Regeneration shields of one permanent also count:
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
    prog: &dyn gx_view::ce::part::Program,
    (idx, ch): (&ReplIndex<'_>, &View<'_>),
    sub: &Bits,
    first: (usize, &ReplEntry),
) -> bool {
    if never_ordered() {
        return true;
    }
    let mut m = *sub;
    repl_index::remove(&mut m, first.0);
    repl_index::first(&m).is_some_and(|j| idx.entry(j).routine == first.1.routine)
        && same(g, prog, (idx, ch), m, first.1)
}

/// [`all`] once the routines of `e` and the lowest of the others, `rest`, are
/// equal: first the entries, and the sources only when no entry differs.
#[cold]
#[inline(never)]
fn same<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::ce::part::Program,
    (idx, ch): (&ReplIndex<'_>, &View<'_>),
    rest: Bits,
    e: &ReplEntry,
) -> bool {
    if let Some(done) = same_all_or_drops(g, idx, rest, e) {
        return done;
    }
    // Counters are added, whoever adds them first (CR 614.1c, 616.1f).
    if routine::more_counters(e.routine).is_some() && all_of(idx, rest, e.routine) {
        return true;
    }
    let regen = routine::form(e.routine) == routine::REGENERATE
        && !gx_state::mutant::on("regeneration-shields-always-asked");
    if (e.shield != NIL && !regen)
        || e.flags() & (flags::OPTIONAL | flags::ONCE) != 0
        || !(regen || stateless(e.routine))
        || super::body::on_source(prog, e.routine)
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

/// Whether every candidate in `m` has the routine `id`.
fn all_of(idx: &ReplIndex<'_>, mut m: Bits, id: u16) -> bool {
    while let Some(j) = repl_index::first(&m) {
        repl_index::remove(&mut m, j);
        if idx.entry(j).routine != id {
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

/// Whether `a` and `b` are one ability twice (CR 616.1): equal but for their
/// sources, one card under one controller, mandatory, not for one use and
/// [`stateless`]. Whichever applies first, the same is left, also beside other
/// effects, so a client may name both as one option. Both may be one entry.
pub fn repeated<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    a: &ReplEntry,
    b: &ReplEntry,
) -> bool {
    let as_b = ReplEntry {
        source: b.source,
        ..*a
    };
    if as_b != *b
        || a.shield != NIL
        || a.flags() & (flags::OPTIONAL | flags::ONCE) != 0
        || !stateless(a.routine)
        || super::body::is_body(a.routine)
    {
        return false;
    }
    let whose = origin(g, ch, a.source);
    whose.is_some() && whose == origin(g, ch, b.source)
}

/// Whether `e` only says "enters tapped" about an object that already enters
/// tapped, and none of the applicable effects `all` says "enters untapped"
/// (CR 614.1d, 616.1f): it changes nothing whatever the order, so a client may
/// leave it out of the order.
pub fn tapped_already<E: core::borrow::Borrow<ReplEntry>>(
    ev: &Event,
    e: &ReplEntry,
    mut all: impl Iterator<Item = E>,
) -> bool {
    let is = |e: &ReplEntry, arg| {
        routine::form(e.routine) == routine::ZONE_REPL && routine::arg(e.routine) == arg
    };
    // Engine point (CR 616.1f, wrong): an effect that says "enters untapped" is passed over.
    is(e, TAPPED)
        && enters_tapped(ev)
        && (gx_state::mutant::on("tapped-already-ignores-untapped")
            || !all.any(|o| is(o.borrow(), UNTAPPED)))
}

/// Whether the move `ev` has its object enter tapped as it stands.
const fn enters_tapped(ev: &Event) -> bool {
    if ev.cause == gx_state::zone::Cause::Create as u8 {
        ev.flags() & enter_face::CREATE_TAPPED != 0
    } else {
        ev.b & enter_face::TAPPED != 0
    }
}

/// The candidates `cand` of the move `ev` that can still change it: without those that make tapped
/// what enters tapped already ([`tapped_already`]). They are left out of the order and not applied;
/// one that can matter again, after an "enters untapped", is found again then (CR 616.1f).
#[inline(always)]
pub(super) fn still(idx: &ReplIndex<'_>, ev: &Event, cand: Bits) -> Bits {
    if ev.kind != gx_state::event::EventKind::ZoneMove as u8 || !enters_tapped(ev) {
        return cand;
    }
    still_slow(idx, ev, cand)
}

#[cold]
#[inline(never)]
fn still_slow(idx: &ReplIndex<'_>, ev: &Event, cand: Bits) -> Bits {
    // Engine point (CR 616.1f, wrong): a second "enters tapped" is ordered too.
    if gx_state::mutant::on("tapped-already-is-ordered") {
        return cand;
    }
    let each = || {
        let mut m = cand;
        core::iter::from_fn(move || {
            let i = repl_index::first(&m)?;
            repl_index::remove(&mut m, i);
            Some((i, idx.entry(i)))
        })
    };
    let mut out = cand;
    for (i, e) in each() {
        if tapped_already(ev, &e, each().map(|(_, o)| o)) {
            repl_index::remove(&mut out, i);
        }
    }
    out
}

/// The card the object at `source` has its abilities from, the copied card of a copy (CR 707.2), and its
/// controller.
pub(super) fn origin<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    source: u32,
) -> Option<(u16, u8)> {
    let si = slot_of(g, source)?;
    let own = g.regions().slots.get(si)?.card;
    // Engine point (CR 707.2, wrong): two copies with one card of their own are one ability twice.
    let card = if gx_state::mutant::on("copies-alike-by-own-card") {
        own
    } else {
        crate::exec::faces::door::card_of(ch, si, own)
    };
    Some((card, controller_of(g, ch, source)?))
}

/// Early check for candidates that each prevent all damage ([`prevents_all`])
/// or each spend an identical `DROP` shield row ([`same_drop_shields`]).
fn same_all_or_drops<G: EmitStore + ?Sized>(
    g: &mut G,
    idx: &ReplIndex<'_>,
    rest: Bits,
    e: &ReplEntry,
) -> Option<bool> {
    if prevents_all(g, e) {
        let mut m = rest;
        while let Some(j) = repl_index::first(&m) {
            repl_index::remove(&mut m, j);
            if !prevents_all(g, &idx.entry(j)) {
                return Some(false);
            }
        }
        return Some(!gx_state::mutant::on("prevent-all-always-asked"));
    }
    same_drop_shields(g, idx, rest, e).then_some(true)
}

/// Whether `e` and every candidate in `rest` are identical `DROP` shield rows
/// (same entry except shield row, same expiration, flags and rider): choosing
/// any one drops the event and frees one identical row (CR 616.1, 614.10).
fn same_drop_shields<G: EmitStore + ?Sized>(
    g: &mut G,
    idx: &ReplIndex<'_>,
    rest: Bits,
    e: &ReplEntry,
) -> bool {
    if e.shield == NIL
        || routine::form(e.routine) != routine::DROP
        || e.flags() & (flags::OPTIONAL | flags::ONCE) != 0
    {
        return false;
    }
    let shields = g.regions().shields;
    let Some(sa) = shields.get(usize::from(e.shield)) else {
        return false;
    };
    let mut m = rest;
    while let Some(j) = repl_index::first(&m) {
        repl_index::remove(&mut m, j);
        let mut o = idx.entry(j);
        let Some(sb) = shields.get(usize::from(o.shield)) else {
            return false;
        };
        if o.shield == NIL
            || sb.expires() != sa.expires()
            || sb.flags != sa.flags
            || sb.rider != sa.rider
        {
            return false;
        }
        o.shield = e.shield;
        if o != *e {
            return false;
        }
    }
    true
}
