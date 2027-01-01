//! `gx-core::replace::put_counters`: a replacement of the counters that would
//! be put on a permanent or a player (CR 122.6, 614.1a;
//! `gx_view::repl_index::put_counters`).
//!
//! One kind put on one thing is one `AddCounters` row, so an effect that adds or
//! multiplies changes that kind's number once (CR 614.5). Counters a permanent
//! enters with are rows after the move that makes it: such a permanent is
//! tested as it would exist on the battlefield (CR 614.12, 122.6).
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md).

use super::{Rows, amount, result, slot_of, with_amount};
use gx_prog::filter as pf;
use gx_state::event::emit::NOT_BY_EFFECT;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::d07_replacement::ReplEntry;
use gx_state::zone;
use gx_view::ce::part::Program;
use gx_view::derive::{Source, View};
use gx_view::repl_index::{put_counters as arg, qual, routine};

/// Whether `ev` puts one or more counters of the kind entry `e` names on a
/// permanent, on one about to enter, or on a player (CR 122.1, 122.6).
#[cold]
#[inline(never)]
pub(super) fn qual_ok<G: EmitStore + ?Sized>(g: &mut G, e: &ReplEntry, ev: &Event) -> bool {
    if ev.event_kind() != Some(K::AddCounters) || amount(ev) == 0 {
        return false;
    }
    let kind = arg::kind(routine::arg(e.routine));
    // Engine point (CR 614.1a): wrong, any kind of counter is changed.
    if kind != 0 && kind != (ev.c() & 0xff) as u8 && !gx_state::mutant::on("put-counters-any-kind")
    {
        return false;
    }
    // Engine point (CR 614.16): wrong, counters no effect puts are changed as well.
    let effect = ev.cause != NOT_BY_EFFECT || gx_state::mutant::on("put-by-effect-hears-any");
    if e.qualifier == qual::PUT_BY_EFFECT && !effect {
        return false;
    }
    if ev.a == 0 {
        return true;
    }
    let Some(si) = slot_of(g, ev.a) else {
        // Engine point (CR 122.6): wrong, counters a permanent enters with are
        // not put on it.
        return !gx_state::mutant::on("put-counters-not-on-entry");
    };
    let r = g.regions();
    r.slots
        .get(si)
        .is_some_and(|s| s.zone == zone::battlefield(r.n))
}

/// Whether the object row `ev` puts counters on, which a move of `staged` makes,
/// passes `f` as it would exist on the battlefield (CR 614.12); `None` when it
/// is there already.
#[cold]
#[inline(never)]
pub(super) fn entering_ok<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    (f, fx): (&pf::Filter, &pf::FilterCx),
    (ev, staged): (&Event, &[Event]),
) -> Option<bool> {
    if ev.event_kind() != Some(K::AddCounters) || ev.a == 0 || slot_of(g, ev.a).is_some() {
        return None;
    }
    let slot = gx_state::store::ObjRef::from_u32(ev.a).slot;
    let mv = staged.iter().rev().find(|m| {
        m.event_kind() == Some(K::ZoneMove) && gx_state::store::ObjRef::from_u32(m.a).slot == slot
    });
    Some(mv.is_some_and(|mv| {
        crate::act::entering::grant::entering_read(g, prog, ch, staged, mv).is_some_and(|info| {
            let entry = info.entry(prog);
            pf::test(
                f,
                &gx_view::chars::candidate(prog, &entry, ev.a, f, None),
                fx,
            )
        })
    }))
}

/// `ev` with the number of counters routine `id` puts instead (CR 614.1a).
#[cold]
#[inline(never)]
fn changed(ev: &Event, id: u16) -> Event {
    let (n, by) = (amount(ev), arg::number(routine::arg(id)));
    let out = match (routine::form(id), by) {
        (routine::ADD, arg::MINUS_ONE) => n.saturating_sub(1),
        (routine::ADD, by) => n.saturating_add(u32::from(by)),
        (_, arg::HALF) => n / 2,
        (_, by) => n.saturating_mul(u32::from(by)),
    };
    // Engine point (CR 614.5): wrong, the effect applies twice to one event.
    let out = if gx_state::mutant::on("put-counters-applied-twice") {
        out.saturating_add(out.saturating_sub(n))
    } else {
        out
    };
    let ev = with_amount(ev, out);
    // CR 614.16: an effect puts them now, whatever put them before. The row of a player keeps
    // whose damage gave them (`super::filters`).
    // Engine point (CR 614.16): wrong, they still count as put by no effect.
    if ev.a == 0 || gx_state::mutant::on("changed-counters-keep-no-effect") {
        return ev;
    }
    ev.with_cause(0)
}

/// Applies routine `id` to row `at`, which puts counters on something: the row
/// gets the other number, and goes when that is none. The `result` of the step.
#[cold]
#[inline(never)]
pub(super) fn apply(rows: &mut Rows<'_>, at: usize, id: u16) -> u8 {
    let to = rows.ev.get(at).map(|ev| changed(ev, id));
    match (to, rows.ev.get_mut(at)) {
        (Some(to), Some(ev)) if amount(&to) != 0 => {
            *ev = to;
            result::MODIFIED
        }
        _ => {
            rows.remove(at);
            result::SKIPPED
        }
    }
}
