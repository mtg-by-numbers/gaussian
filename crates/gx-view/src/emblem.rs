//! `gx-view::emblem`: what an emblem is to the views (CR 114).
//!
//! An emblem is a command-zone object with no card types and no commander
//! mark: a commander has a `cmdr` mark and every card has a type, so the test
//! needs no store bit. It has no characteristics but its abilities (CR
//! 114.3), is neither a card nor a permanent (CR 114.5), and its abilities
//! function in the command zone (CR 114.4).

use crate::ce::part::{Program, zone_bit};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, status};

/// Whether `slot` is an emblem: in the command zone, no commander mark and a
/// face with no card types (CR 114.3).
pub fn is_emblem(slot: &Slot, prog: &dyn Program, n: usize) -> bool {
    slot.zone == zone::command(n)
        && slot.cmdr & 3 == 0
        && prog.face(slot.card, slot.face).types == 0
}

/// Whether the abilities of `slot` function where it is: a permanent's on the
/// battlefield, an emblem's in the command zone (CR 114.4).
pub fn functions(slot: &Slot, prog: &dyn Program, n: usize) -> bool {
    slot.zone == zone::battlefield(n) || is_emblem(slot, prog, n)
}

/// Whether a command-zone object of `zone_b` with a face of `types` and the
/// commander mark `cmdr` is an emblem (the slot-free form of [`is_emblem`]).
pub(crate) const fn has_none(zone_b: u8, types: u16, cmdr: u8) -> bool {
    zone_b == zone_bit::COMMAND && types == 0 && cmdr & 3 == 0
}

/// The zones a static ability of `slot` works in: its own when it names
/// some, else the battlefield, or the command zone for an emblem's (CR 114.4).
pub fn static_zones(zones: u8, slot: &Slot, prog: &dyn Program, n: usize) -> u8 {
    match zones {
        0 if is_emblem(slot, prog, n) => zone_bit::COMMAND,
        0 => zone_bit::BATTLEFIELD,
        z => z,
    }
}

/// Signature status bits from the store's slot (02-signature `status`): an
/// ability on the stack is an ability, not a spell or card (CR 113.1, 112.1);
/// a copy of a spell is no card (CR 707.10a, 108.2b); an emblem, a face with
/// no card types (`types`) in the command zone, is no card (CR 114.5).
pub(crate) fn status_bits(slot: &Slot, zone_b: u8, types: u16) -> u64 {
    let st = slot.status;
    let mut b = (st & 0x3f) as u64; // tapped, flipped, face-down, phased out, token, copy
    let map = [
        (status::TRANSFORMED, 6),
        (status::ATTACKING, 7),
        (status::BLOCKING, 8),
        (status::SICK, 10),
    ];
    for (bit, at) in map {
        if st & bit != 0 {
            b |= 1 << at;
        }
    }
    let ability = zone_b == zone_bit::STACK && slot.stack_source != 0;
    let token = st & status::TOKEN != 0;
    let copy = st & status::COPY != 0;
    let emblem = has_none(zone_b, types, slot.cmdr);
    if ability {
        b |= 1 << 12;
    } else if zone_b == zone_bit::STACK {
        b |= 1 << 11;
    }
    if !token && !copy && !ability && !emblem {
        b |= 1 << 13;
    }
    if zone_b == zone_bit::BATTLEFIELD {
        b |= 1 << 14;
    }
    b
}
