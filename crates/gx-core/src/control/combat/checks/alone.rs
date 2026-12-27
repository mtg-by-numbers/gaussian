//! `gx-core::control::combat::checks::alone`: the attacker tests a check's game-state
//! condition reads at a declaration (CR 506.4, 506.5, 611.3a): the source is
//! attacking, or is attacking alone.
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md) ("Checks").

use gx_state::event::emit::combat_role;
use gx_state::store::ObjRef;
use gx_state::store::d10_combat::Combatant;

use crate::control::GameStore;

/// Whether the creature in `slot` is attacking alone (CR 506.5): it is attacking, and no other
/// creature is, whatever each attacks. That it is the only one to attack its player is another
/// phrase (CR 506.6), which nothing here reads.
pub(super) fn attacks_alone<G: GameStore>(g: &mut G, slot: u16) -> bool {
    let Some(me) = attacking(g, |c| ObjRef::from_u32(c.obj).slot == slot) else {
        return false;
    };
    // Engine point (CR 506.5): wrong, a creature that attacks a planeswalker or a battle is not alone.
    if gx_state::mutant::on("alone-only-at-a-player") && me.target >= crate::exec::SEAT_LIMIT {
        return false;
    }
    // Engine point (CR 506.5): wrong, a creature is alone beside any other.
    let beside = gx_state::mutant::on("alone-ignores-others");
    // Engine point (CR 506.5): wrong, a creature that attacks something else does not count.
    let one = gx_state::mutant::on("alone-counts-one-defender");
    beside || attacking(g, |c| c.obj != me.obj && (!one || c.target == me.target)).is_none()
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
