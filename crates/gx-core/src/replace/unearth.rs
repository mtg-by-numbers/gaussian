//! Unearth's always-on leave-the-battlefield exile redirect (CR 702.84a, 614.1a).
//!
//! Design: [07-replacement.md](../../../docs/hld/07-replacement.md) and
//! [702-a-zone-permissions.md](../../../docs/rules/702-a-zone-permissions.md).
//!
//! A staged `ZoneMove` whose object is a live battlefield permanent owning an
//! [`UNEARTHED_LINK`] record and whose destination is not exile (and not the
//! battlefield) gets its destination changed to exile (`zone::exile(n)`).
//! The link record is not cleared here: the next turn sweep reclaims any
//! [`OBJECT_MARKS`](crate::control::activate::OBJECT_MARKS) row whose owner
//! `ObjRef` no longer resolves (CR 400.7).
//!
//! Cost: one free-mask check when no link row is live; otherwise one scan of
//! the live link rows per staged battlefield departure.

use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Cause, Pos, pack_dest, unpack_dest};

use super::{Rows, result};
use crate::control::activate::UNEARTHED_LINK;

/// Fast path: whether any link row is currently live in the store.
#[inline]
pub(crate) fn has_live_links(links_free: &[u32], len: usize) -> bool {
    !crate::control::step::none_used(links_free, len)
}

/// Whether `owner` (an exact `ObjRef` with incarnation, CR 400.7) owns a live
/// [`UNEARTHED_LINK`] record in `links`.
#[cold]
#[inline(never)]
pub(crate) fn is_unearthed(links: &[LinkedAbilityRecord], links_free: &[u32], owner: u32) -> bool {
    let len = links.len();
    for (w_idx, &word) in links_free.iter().enumerate() {
        let base = w_idx * 32;
        if base >= len {
            break;
        }
        let mut live = !word;
        while live != 0 {
            let b = live.trailing_zeros() as usize;
            live &= live - 1;
            let i = base + b;
            if i >= len {
                break;
            }
            if links
                .get(i)
                .is_some_and(|rec| rec.owner == owner && rec.link == UNEARTHED_LINK)
            {
                return true;
            }
        }
    }
    false
}

/// Redirects staged row `at` (`ev`) to exile if it moves a live unearthed
/// permanent off the battlefield to any non-exile zone (CR 702.84a, 614.1a).
/// Returns `true` when the row was rewritten.
#[inline]
pub(crate) fn redirect<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    at: usize,
    ev: &Event,
) -> bool {
    if ev.event_kind() != Some(K::ZoneMove)
        || ev.cause == Cause::Create as u8
        || ev.cause == Cause::Cease as u8
    {
        return false;
    }
    let r = g.regions();
    if !has_live_links(r.links_free, r.links.len()) {
        return false;
    }
    redirect_slow(g, rows, at, ev)
}

#[cold]
#[inline(never)]
fn redirect_slow<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    at: usize,
    ev: &Event,
) -> bool {
    let r = g.regions();
    let bf = zone::battlefield(r.n);
    let exile = zone::exile(r.n);
    let dest = unpack_dest(ev.c()).0;
    if dest == exile || dest == bf {
        return false;
    }
    let on_bf = store::resolve(r.slots, ObjRef::from_u32(ev.a))
        .and_then(|si| r.slots.get(usize::from(si)))
        .is_some_and(|s| s.zone == bf);
    if !on_bf || !is_unearthed(r.links, r.links_free, ev.a) {
        return false;
    }
    if let Some(row) = rows.ev.get_mut(at) {
        *row = ev.with_c(pack_dest(exile, Pos::Top));
    }
    rows.result |= result::MODIFIED;
    true
}
