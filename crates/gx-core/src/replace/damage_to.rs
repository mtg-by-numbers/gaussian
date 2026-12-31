//! A damage redirect (CR 614.9): the entry gives a `DamageDealt` row a new
//! recipient, its source permanent or its controller (routine form
//! `UMBRA_ARMOR`, sub-codes of `repl_index::permanent`). The amount, the
//! damage source and the combat and can't-be-prevented flags stay, so the
//! loop's next probe of the row sees the new recipient (CR 616.1f) and the
//! staging after phase 1 (life loss, marking, lifelink) reads the final row.
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md).

use super::shield::{shield_used, use_shield_as};
use super::source::lki_controller;
use super::{
    Event, ReplEntry, Rows, amount, controller_of, result, slot_of, source, with_amount, you_of,
};
use crate::control::combat::ty;
use gx_state::event::emit::maker;
use gx_state::event::{EmitStore, EventKind as K};
use gx_state::store::d07_replacement::Shield;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Source, View};
use gx_view::repl_index::{self, permanent};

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

/// The legal destination (object or seat) of damage redirect entry `e` for
/// `DamageDealt` row `ev`, or `None` when the destination cannot take damage or
/// has left the game (CR 614.9). Shared by [`entry_ok`] and [`apply`].
fn dest_of<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    e: &ReplEntry,
    ev: &Event,
) -> Option<u32> {
    if !seat_in_game(g, ev.b) {
        return None;
    }
    match gx_view::repl_index::routine::arg(e.routine) {
        permanent::DAMAGE_TO_HOST => {
            // CR 614.9, 303.4: the permanent the source is attached to, if it still takes damage.
            let host = slot_of(g, e.source)
                .and_then(|si| g.regions().slots.get(si).map(|s| s.attached))
                .filter(|h| *h != gx_state::store::ObjRef::NONE.to_u32())?;
            takes_damage(g, ch, host).then_some(host)
        }
        permanent::DAMAGE_TO_HOST_CONTROLLER => {
            // CR 614.9: the player who controls the permanent the source is attached to.
            let host = slot_of(g, e.source)
                .and_then(|si| g.regions().slots.get(si).map(|s| s.attached))
                .filter(|h| *h != gx_state::store::ObjRef::NONE.to_u32())?;
            let seat = controller_of(g, ch, host)?;
            seat_in_game(g, u32::from(seat)).then_some(u32::from(seat))
        }
        permanent::DAMAGE_TO_SOURCE => {
            // CR 614.9: a source that left or stopped being a creature, planeswalker or battle
            // is not a recipient any more; a shield row names the permanent that made it.
            let this = shield_row(g, e).map_or(e.source, |s| maker(g.facts().lki, &s));
            (takes_damage(g, ch, this) || gx_state::mutant::on("redirect-to-departed-lost"))
                .then_some(this)
        }
        permanent::DAMAGE_TO_KEPT => {
            // CR 614.9: the one the row keeps. Damage it is dealt anyway stays as it is, and one
            // that left the game, or takes no damage any more, gets none.
            let to = e.source;
            let ok = to < crate::exec::SEAT_LIMIT || takes_damage(g, ch, to);
            (ok && ev.b != to && seat_in_game(g, to)).then_some(to)
        }
        permanent::DAMAGE_TO_DEALER => dealer(g, ch, ev).map(u32::from),
        permanent::DAMAGE_TO_DEST => {
            let to = shield_row(g, e)?.source;
            let ok = if to >= crate::exec::SEAT_LIMIT {
                takes_damage(g, ch, to)
            } else {
                seat_in_game(g, to)
            };
            ok.then_some(to)
        }
        _ => {
            // Engine point (CR 614.9; wrong): "you" is read as the controller of the
            // recipient the shield protects, the entry's source.
            let row = shield_row(g, e)
                .filter(|_| !gx_state::mutant::on("redirect-to-recipients-controller"));
            let seat = row
                .map(|s| Some(s.controller()))
                .unwrap_or_else(|| you_of(g, ch, e))?;
            seat_in_game(g, u32::from(seat)).then_some(u32::from(seat))
        }
    }
}

/// Whether candidate `e` can apply to `ev` (CR 614.9): non-damage events always pass
/// immediately; redirects require a legal destination, and a body the damage it is for.
#[inline(always)]
pub(super) fn entry_ok<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::ce::part::Program,
    ch: &View<'_>,
    e: &ReplEntry,
    ev: &Event,
) -> bool {
    if ev.kind != K::DamageDealt as u8 && ev.kind != K::Act as u8 {
        return true;
    }
    if permanent::is_damage_to(e.routine) {
        return dest_of(g, ch, e, ev).is_some();
    }
    !super::body::is_body(e.routine) || super::body::hears(g, prog, ch, e, ev)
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
    chosen: u8,
) -> u8 {
    let Some(ev) = rows.ev.get(at).copied() else {
        return 0;
    };
    if ev.event_kind() != Some(K::DamageDealt) || gx_state::mutant::on("redirect-dropped") {
        return 0;
    }
    let Some(to) = dest_of(g, ch, e, &ev) else {
        return 0;
    };
    if e.shield == repl_index::NIL {
        if let Some(r) = rows.ev.get_mut(at) {
            *r = ev.with_b(to);
        }
        return result::MODIFIED;
    }
    shield_apply(g, rows, at, e, ev.with_b(to), chosen)
}

/// The controller of the source of damage `ev`, a player still in the game: of a
/// source that is gone, the one it last had (CR 113.7a, 608.2h, 614.9).
pub(super) fn dealer<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    ev: &Event,
) -> Option<u8> {
    let src = source(ev)?;
    let seat = if slot_of(g, src).is_some() {
        controller_of(g, ch, src)
    } else {
        lki_controller(g, src)
    }?;
    // Engine point (CR 614.9): wrong, the player the damage was for keeps it.
    if gx_state::mutant::on("redirect-back-to-recipient") {
        return None;
    }
    (!crate::exec::each::left(g, seat)).then_some(seat)
}

/// The shield row of entry `e`, if it is one.
fn shield_row<G: EmitStore + Source + ?Sized>(g: &G, e: &ReplEntry) -> Option<Shield> {
    (e.shield != repl_index::NIL)
        .then(|| g.facts().shields.get(e.shield as usize).copied())
        .flatten()
}

/// A redirect shield's use (CR 614.9, 615.7): the part it covers, all of the
/// row or the next N, goes to the new recipient as a row of its own and the
/// rest is dealt as before; the `ShieldUse` ends or lowers the shield.
fn shield_apply<G: Source + ?Sized>(
    g: &G,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
    moved: Event,
    chosen: u8,
) -> u8 {
    let used = shield_used(g, rows, at, e, chosen, true);
    let n = amount(&moved);
    let whole = if gx_state::mutant::on("redirect-next-n-whole") {
        n
    } else {
        used
    };
    let part = with_amount(&moved, whole.min(n));
    let ok = rows.insert_child(at, part).is_ok();
    if !ok || use_shield_as(g, rows, at, e, chosen, true).is_err() {
        return 0;
    }
    result::MODIFIED
}

/// Whether `v`, a seat or an object, is not a seat that has left the game.
fn seat_in_game<G: EmitStore + ?Sized>(g: &mut G, v: u32) -> bool {
    v >= crate::exec::SEAT_LIMIT || u8::try_from(v).is_ok_and(|s| !crate::exec::each::left(g, s))
}
