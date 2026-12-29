//! `gx-core::control::combat::checks::alone`: the attacker tests a check's game-state
//! condition reads at a declaration (CR 506.4, 506.5, 611.3a): the source is
//! attacking, or is attacking alone.
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md) ("Checks").

use gx_state::event::emit::{Regions, combat_role};
use gx_state::store::ObjRef;
use gx_state::store::d10_combat::Combatant;

use crate::control::GameStore;

/// Whether the creature in `slot` is attacking alone (CR 506.5): it is attacking, and no other
/// creature is, whatever each attacks. That it is the only one to attack its player is another
/// phrase (CR 506.6), which nothing here reads.
pub(super) fn attacks_alone<G: GameStore>(g: &mut G, slot: u16) -> bool {
    attacker(g, slot) && is_alone(&g.regions(), usize::from(slot))
}

/// Whether no creature but the one in slot `si` does in combat what that one does, attack or block
/// (CR 506.5), whatever each attacks or blocks; no for a creature that does neither.
pub(in crate::control::combat) fn is_alone<B: ?Sized>(r: &Regions<'_, B>, si: usize) -> bool {
    let n = super::super::rows(r.combat).min(r.combatants.len());
    let rows = r.combatants.get(..n).unwrap_or(&[]);
    // An attacked permanent that blocks keeps its row as one that is attacked.
    let blocks = |c: &Combatant| {
        gx_state::store::resolve(r.slots, ObjRef::from_u32(c.obj))
            .and_then(|s| r.slots.get(usize::from(s)))
            .is_some_and(|s| s.status & gx_state::zone::status::BLOCKING != 0)
    };
    let role = |c: &Combatant| match c.flags & combat_role::MASK {
        _ if c.obj == 0 => None,
        combat_role::ATTACKER => Some(combat_role::ATTACKER),
        // Engine point (CR 506.5): wrong, a creature that blocks is never alone.
        _ if gx_state::mutant::on("alone-reads-attackers-only") => None,
        _ => blocks(c).then_some(combat_role::BLOCKER),
    };
    let mine =
        |c: &&Combatant| usize::from(ObjRef::from_u32(c.obj).slot) == si && role(c).is_some();
    let Some(me) = rows.iter().find(mine) else {
        return false;
    };
    // Engine point (CR 506.5): wrong, a creature that attacks a planeswalker or a battle is not alone.
    if gx_state::mutant::on("alone-only-at-a-player") && me.target >= crate::exec::SEAT_LIMIT {
        return false;
    }
    // Engine point (CR 506.5): wrong, a creature that attacks something else does not count.
    let one = gx_state::mutant::on("alone-counts-one-defender");
    let beside =
        |c: &Combatant| c.obj != me.obj && role(c) == role(me) && (!one || c.target == me.target);
    // Engine point (CR 506.5): wrong, a creature is alone beside any other.
    gx_state::mutant::on("alone-ignores-others") || !rows.iter().any(beside)
}

/// The first attacker's row that `of` picks (CR 506.4).
fn attacking<G: GameStore>(g: &mut G, of: impl Fn(&Combatant) -> bool) -> Option<Combatant> {
    (0..super::super::n_rows(g)).find_map(|i| {
        let c = super::super::row(g, i).filter(&of)?;
        super::super::is(g, &c, combat_role::ATTACKER).then_some(c)
    })
}

/// Whether the permanent in slot `source` is attached to a creature (slot
/// `attached`, `u16::MAX` for none) that is attacking alone (CR 506.5,
/// 303.4).
pub(super) fn host_attacks_alone<G: GameStore>(g: &mut G, source: u16, attached: u16) -> bool {
    if attached == u16::MAX {
        return false;
    }
    let slot = if gx_state::mutant::on("host-alone-reads-source") {
        source
    } else {
        attached
    };
    attacks_alone(g, slot)
}

/// Whether the creature in `slot` is attacking (CR 506.4): one of its combat
/// rows is an attacker and its object still resolves.
pub(super) fn attacker<G: GameStore>(g: &mut G, slot: u16) -> bool {
    attacking(g, |c| ObjRef::from_u32(c.obj).slot == slot).is_some()
}
