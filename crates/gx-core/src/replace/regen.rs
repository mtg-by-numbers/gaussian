//! Regeneration shield replacement (CR 614.8, 701.19; 07 "Shields"): replaces
//! destruction (`ZoneMove` cause `Destroy`) of the shield's recipient with
//! `Tap`, `ClearDamage`, `RemoveFromCombat` (when the object is an attacking
//! or blocking creature in combat), and `ShieldUse`.

use super::{Event, K, ReplEntry, ReplError, Rows, result, slot_of};
use gx_state::event::EmitStore;
use gx_state::event::emit::combat_role;
use gx_state::store::ObjRef;
use gx_view::derive::Source;

/// Whether `obj` is an attacking or blocking combatant in the combat table
/// (CR 701.19a; `RemoveFromCombat` rejects non-combatants).
fn in_combat<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> bool {
    let Some(si) = slot_of(g, obj) else {
        return false;
    };
    let r = g.regions();
    let n = crate::control::combat::rows(r.combat).min(r.combatants.len());
    r.combatants.get(..n).is_some_and(|rows| {
        rows.iter().any(|c| {
            c.obj != 0
                && ObjRef::from_u32(c.obj).slot as usize == si
                && matches!(
                    c.flags & combat_role::MASK,
                    combat_role::ATTACKER | combat_role::BLOCKER
                )
        })
    })
}

/// Applies regeneration shield entry `e` to destruction row `at` (CR 614.8,
/// 701.19a): replaces the `ZoneMove` in place with `Tap`, `ClearDamage`
/// (`b = 0`, all damage), `RemoveFromCombat` (if attacking or blocking), and
/// `ShieldUse` (`a` = the shield's source, `c` = the shield row, `b = 1`).
#[cold]
#[inline(never)]
pub(super) fn apply<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
) -> Result<u8, ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let obj = ev.a;
    let batch = ev.batch;
    let shield_src = g
        .facts()
        .shields
        .get(usize::from(e.shield))
        .map_or(0, |s| s.source);

    if let Some(r) = rows.ev.get_mut(at) {
        *r = Event::tap(batch, obj);
    }
    let mut pos = at;
    rows.insert_child(pos, Event::new(K::ClearDamage, batch).with_a(obj))?;
    pos += 1;
    if in_combat(g, obj) {
        rows.insert_child(pos, Event::new(K::RemoveFromCombat, batch).with_a(obj))?;
        pos += 1;
    }
    let shield_use = Event::new(K::ShieldUse, batch)
        .with_a(shield_src)
        .with_c(u32::from(e.shield))
        .with_b(1);
    rows.insert_child(pos, shield_use)?;
    Ok(result::INSTEAD)
}
