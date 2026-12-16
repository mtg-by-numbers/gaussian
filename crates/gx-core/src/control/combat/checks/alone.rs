//! `gx-core::control::combat::checks::alone`: the attacker tests a check's game-state
//! condition reads at a declaration (CR 506.4, 506.6, 611.3a): the source is
//! attacking, or is attacking a player alone.
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md) ("Checks").

use gx_state::event::emit::combat_role;
use gx_state::store::ObjRef;

use crate::control::GameStore;

/// Whether the creature in `slot` is attacking a player alone (CR 506.6): its
/// attacker row names a seat, and no other attacker row names that seat.
pub(super) fn attacks_alone<G: GameStore>(g: &mut G, slot: u16) -> bool {
    let mut seat = None;
    for i in 0..crate::control::combat::n_rows(g) {
        let Some(c) = crate::control::combat::row(g, i) else {
            continue;
        };
        if ObjRef::from_u32(c.obj).slot == slot
            && crate::control::combat::is(g, &c, combat_role::ATTACKER)
        {
            seat = Some(c.target).filter(|&t| t < crate::exec::SEAT_LIMIT);
        }
    }
    let Some(seat) = seat else {
        return false;
    };
    if gx_state::mutant::on("alone-ignores-others") {
        return true;
    }
    let every = gx_state::mutant::on("alone-counts-every-defender");
    let mut n = 0;
    for i in 0..crate::control::combat::n_rows(g) {
        if let Some(c) = crate::control::combat::row(g, i)
            && (every || c.target == seat)
            && crate::control::combat::is(g, &c, combat_role::ATTACKER)
        {
            n += 1;
        }
    }
    n == 1
}

/// Whether the permanent in slot `source` is attached to a creature (slot
/// `attached`, `u16::MAX` for none) that is attacking a player alone (CR 506.6,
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
    for i in 0..crate::control::combat::n_rows(g) {
        let Some(c) = crate::control::combat::row(g, i) else {
            continue;
        };
        if ObjRef::from_u32(c.obj).slot == slot
            && crate::control::combat::is(g, &c, combat_role::ATTACKER)
        {
            return true;
        }
    }
    false
}
