//! `gx-core::replace::entering`: rows of an entering batch that name the
//! object a `ZoneMove` makes (05 "Resolve"; CR 608.3c, 603.6a, 614.1c,
//! 122.6): an Aura spell's `Attach`, an entering
//! permanent's own `AddCounters` (`crate::act::entering`).

use gx_state::event::{EmitStore, Event};
use gx_state::zone;

use super::{Rows, controller_of, filter, slot_of};
use gx_state::event::EventKind as K;
use gx_view::ce::part::Program;
use gx_view::derive::{Source, View};
use gx_view::repl_index::{class, put_counters, routine};

/// Whether row `at` of `rows`, `ev`, can be emitted: what it names is there ([`attach_holds`]), and
/// it puts no counters on a permanent that can't have them ([`own_ban`]).
#[cold]
#[inline(never)]
pub(super) fn holds<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    (prog, ch): (&dyn Program, &View<'_>),
    rows: &Rows<'_>,
    at: usize,
    ev: &Event,
) -> bool {
    attach_holds(g, rows, at, ev) && !own_ban(g, (prog, ch), rows, at, ev)
}

/// Whether `ev` puts counters on the permanent that a move of `staged` makes, and a static ability of
/// that permanent itself says it can't have them put on it: it enters without them (CR 614.17d, 122.6).
/// Once it is on the battlefield its row of the index says so.
fn own_ban<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    (prog, ch): (&dyn Program, &View<'_>),
    rows: &Rows<'_>,
    at: usize,
    ev: &Event,
) -> bool {
    // Engine point (CR 614.17d): wrong, it enters with the counters.
    if !prog.has_cant_move()
        || rows.strips
        || ev.event_kind() != Some(K::AddCounters)
        || slot_of(g, ev.a).is_some()
        || gx_state::mutant::on("own-counter-ban-unread-as-it-enters")
    {
        return false;
    }
    let staged = rows.rows().get(..at).unwrap_or(&[]);
    let slot = gx_state::store::ObjRef::from_u32(ev.a).slot;
    let mv = staged.iter().rev().find(|m| {
        m.event_kind() == Some(K::ZoneMove) && gx_state::store::ObjRef::from_u32(m.a).slot == slot
    });
    // A card in exile has no static ability that says so (CR 113.6).
    let mv = mv.filter(|m| zone::unpack_dest(m.c()).0 == zone::battlefield(g.regions().n));
    let face = mv.and_then(|mv| crate::act::entering::grant::own_face(g, prog, ch, staged, mv));
    face.is_some_and(|(card, face)| {
        prog.repl_defs(card, face).iter().any(|d| {
            let kind = put_counters::kind(routine::arg(d.routine));
            d.class == class::CANT
                && d.kind == K::AddCounters
                && d.affected == filter::SELF
                && (kind == 0 || kind == (ev.c() & 0xff) as u8)
        })
    })
}

/// Whether `Attach` (or object `AddCounters`) row `at` can be emitted (CR
/// 608.3c, 614.1c): its object is live now, or it
/// is the one the nearest `ZoneMove` of its slot before it makes on the
/// battlefield (an Aura spell entering attached, a permanent entering with
/// counters) or, for counters, in exile. A move that was replaced elsewhere or dropped leaves nothing
/// to name: the row goes. Cost: a slot lookup per such row, nothing for
/// others.
fn attach_holds<G: EmitStore + ?Sized>(g: &mut G, rows: &Rows<'_>, at: usize, ev: &Event) -> bool {
    if crate::act::entering::meld::is_meld_cease(ev) {
        return crate::act::entering::made(g, rows.rows(), at, ev.b);
    }
    if slot_of(g, ev.a).is_some() {
        return true;
    }
    // The one definition of "the move before it makes the object" is
    // `Regions::made_in`, read from the nearest move of the slot
    // (`act::entering::made`; CR 608.3c).
    if ev.event_kind() == Some(K::AddCounters) {
        return crate::act::entering::made_with(g, rows.rows(), at, ev.a);
    }
    crate::act::entering::made(g, rows.rows(), at, ev.a)
}

/// The controller the object `v` will have when it is the one a `ZoneMove` of
/// the batch `staged` makes (an entering permanent's `AddCounters`; CR 614.1c,
/// 110.2a), `None` for any other object.
pub(super) fn made_seat<G: EmitStore + ?Sized>(g: &mut G, staged: &[Event], v: u32) -> Option<u8> {
    let at = staged.len();
    (at > 0 && crate::act::entering::made(g, staged, at, v))
        .then(|| crate::act::entering::chosen::chooser_in(g, staged, at, v))
        .flatten()
}

/// The seat an object `v` named by `ev` counts as for an entry whose affected
/// filter is `f`. "You" names the player, never a permanent they control (CR
/// 615.1, 120.3), so `YOU` reads no object's controller; only an entering
/// permanent's own `AddCounters` ("a permanent you control", CR 614.1c) does.
pub(super) fn obj_seat<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    staged: &[Event],
    ev: &Event,
    (v, f): (u32, u16),
) -> Option<u8> {
    if f == filter::YOU
        && ev.event_kind() != Some(K::AddCounters)
        && !gx_state::mutant::on("repl-you-reads-objects")
    {
        return None;
    }
    controller_of(g, ch, v).or_else(|| made_seat(g, staged, v))
}
