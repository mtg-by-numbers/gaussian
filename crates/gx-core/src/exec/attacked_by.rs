//! `gx-core::exec::attacked_by`: the `GET` of `prop::ATTACKED` (CR 120.3,
//! 506.3, 508.1b), the player or planeswalker the object is attacking now.
//!
//! The combat table's attacker row holds the attack target its declaration
//! (or a later reselect, CR 508.7a) wrote: a seat below
//! [`SEAT_LIMIT`](super::SEAT_LIMIT), or the reference of a planeswalker or
//! battle. [`of`] reads that row at the time of the read, so a reselect is
//! followed and an object that is no longer an attacker (removed from combat,
//! CR 506.4) answers nothing. A battle is no player or planeswalker (CR
//! 608.2b: the recipient the words describe does not exist), so it answers
//! nothing too, as does a permanent that has left the battlefield. An
//! object that has left answers what it was attacking as it left
//! ([`departed`]; CR 608.2h), and nothing when its last known information does
//! not say. An
//! answer of nothing leaves the destination register dead, so a damage op
//! that reads it skips.
//!
//! Cost: one pass over the combat table's live rows; a game with no combat
//! pays a zero-row test.

use gx_state::event::EmitStore;
use gx_state::event::emit::{Regions, combat_role};
use gx_state::store::{ObjRef, resolve};
use gx_view::chars;
use gx_view::derive::View;

use crate::control::combat::declared::in_combat_phase;
use crate::control::combat::{rows, ty};

/// The attack target of the attacking creature in slot `si`: a seat, or the
/// reference of a planeswalker or battle, as the table holds it; `None` when
/// the slot is no attacker (CR 506.4).
pub fn target<B: ?Sized>(r: &Regions<'_, B>, si: usize) -> Option<u32> {
    let n = rows(r.combat).min(r.combatants.len());
    r.combatants
        .get(..n)?
        .iter()
        .find(|c| {
            c.obj != 0
                && c.flags & combat_role::MASK == combat_role::ATTACKER
                && (usize::from(ObjRef::from_u32(c.obj).slot) == si
                    || gx_state::mutant::on("attacked-is-first-attackers-target"))
        })
        .map(|c| c.target)
}

/// The `GET` of `prop::ATTACKED` for the object in slot `si` (CR 120.3,
/// 508.1b): the seat it attacks, or the planeswalker it attacks; nothing for
/// a battle, a departed planeswalker or an object that is no attacker.
pub fn of<G: EmitStore + ?Sized>(g: &mut G, v: &View<'_>, si: usize) -> Option<u32> {
    let r = g.regions();
    let t = target(&r, si)?;
    if t < super::SEAT_LIMIT {
        return Some(t);
    }
    if !crate::control::combat::defended::is_attacked(&r, t) {
        return None;
    }
    let slot = resolve(r.slots, ObjRef::from_u32(t))?;
    let e = chars::get(v, usize::from(slot))?;
    (chars::types(&e) & ty::BATTLE == 0).then_some(t)
}

/// The `GET` of `prop::ATTACKED` for the source `src` of the resolving ability, or an object of its
/// event (the event group at `group`), which has left
/// the battlefield (CR 113.7a, 608.2h): the player it was attacking as it left, during that
/// combat, or the permanent, if that is still there and still a planeswalker.
pub fn departed<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &View<'_>,
    group: Option<u16>,
    src: u32,
) -> Option<u32> {
    // Engine point (CR 608.2h): wrong, an object that has left attacked nothing.
    if !in_combat_phase(g.regions().turn_plan.cursor)
        || gx_state::mutant::on("departed-attacker-attacks-nothing")
    {
        return None;
    }
    let t = crate::act::lki::held_lki_attacked(g, src)
        .or_else(|| crate::act::lki::group_lki_attacked(g, group, src))?;
    if t < super::SEAT_LIMIT {
        return Some(t);
    }
    let slot = resolve(g.regions().slots, ObjRef::from_u32(t))?;
    let e = chars::get(v, usize::from(slot))?;
    (chars::types(&e) & ty::PLANESWALKER != 0).then_some(t)
}
