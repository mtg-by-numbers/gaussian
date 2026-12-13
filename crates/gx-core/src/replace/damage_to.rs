//! A damage redirect (CR 614.9): the entry gives a `DamageDealt` row a new
//! recipient, its source permanent or its controller (routine form
//! `UMBRA_ARMOR`, sub-codes of `repl_index::permanent`). The amount, the
//! damage source and the combat and can't-be-prevented flags stay, so the
//! loop's next probe of the row sees the new recipient (CR 616.1f) and the
//! staging after phase 1 (life loss, marking, lifelink) reads the final row.
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md).

use super::{ReplEntry, Rows, result, slot_of, you_of};
use crate::control::combat::ty;
use gx_state::event::{EmitStore, EventKind as K};
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Source, View};
use gx_view::repl_index::permanent;

/// Whether `obj` is a live, phased-in battle, creature or planeswalker on the
/// battlefield (CR 120.3).
fn takes_damage<G: EmitStore + ?Sized>(g: &mut G, ch: &View<'_>, obj: u32) -> bool {
    let Some(si) = slot_of(g, obj) else {
        return false;
    };
    let r = g.regions();
    let live = r
        .slots
        .get(si)
        .is_some_and(|s| s.zone == zone::battlefield(r.n) && s.status & status::PHASED_OUT == 0);
    live && chars::get(ch, si)
        .is_some_and(|e| chars::types(&e) & (ty::CREATURE | ty::PLANESWALKER | ty::BATTLE) != 0)
}

/// Applies entry `e` to damage row `at`. Returns [`result::MODIFIED`] when the
/// recipient changed, else `0` (the destination is no longer legal, or the
/// row is not damage: the entry does nothing, CR 614.9).
pub(super) fn apply<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
) -> u8 {
    let Some(ev) = rows.ev.get(at).copied() else {
        return 0;
    };
    if ev.event_kind() != Some(K::DamageDealt) || gx_state::mutant::on("redirect-dropped") {
        return 0;
    }
    let sub = gx_view::repl_index::routine::arg(e.routine);
    let to = if sub == permanent::DAMAGE_TO_HOST {
        // CR 614.9, 303.4: the permanent the source is attached to, if it still takes damage.
        let host = slot_of(g, e.source)
            .and_then(|si| g.regions().slots.get(si).map(|s| s.attached))
            .filter(|h| *h != gx_state::store::ObjRef::NONE.to_u32());
        match host {
            Some(h) if takes_damage(g, ch, h) => h,
            _ => return 0,
        }
    } else if sub == permanent::DAMAGE_TO_SOURCE {
        // CR 614.9: a source that left, or stopped being a creature,
        // planeswalker or battle, is not a recipient any more.
        if !takes_damage(g, ch, e.source) && !gx_state::mutant::on("redirect-to-departed-lost") {
            return 0;
        }
        e.source
    } else {
        let Some(seat) = you_of(g, ch, e) else {
            return 0;
        };
        if !seat_in_game(g, u32::from(seat)) {
            return 0;
        }
        u32::from(seat)
    };
    if !seat_in_game(g, ev.b) {
        return 0;
    }
    if let Some(r) = rows.ev.get_mut(at) {
        *r = ev.with_b(to);
    }
    result::MODIFIED
}

/// Whether `v`, a seat or an object, is not a seat that has left the game.
fn seat_in_game<G: EmitStore + ?Sized>(g: &mut G, v: u32) -> bool {
    v >= crate::exec::SEAT_LIMIT || u8::try_from(v).is_ok_and(|s| !crate::exec::each::left(g, s))
}
