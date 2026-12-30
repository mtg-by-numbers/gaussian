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

/// Whether `slot` is a sticker sheet, which is no card and no emblem and does nothing itself (CR 123.2).
#[inline]
pub fn is_sheet(slot: &Slot, prog: &dyn Program) -> bool {
    prog.has_stickers() && prog.sticker_sheet(slot.card).is_some()
}

/// Whether `slot` is an emblem: in the command zone, no commander mark and a
/// face with no card types (CR 114.3).
#[inline]
pub fn is_emblem(slot: &Slot, prog: &dyn Program, n: usize) -> bool {
    slot.zone == zone::command(n)
        && slot.cmdr & 3 == 0
        && prog.face(slot.card, slot.face).types == 0
        && !is_sheet(slot, prog)
}

/// Whether `slot` is a dungeon card in the command zone (CR 309.2b): not an
/// emblem, whose face has the Dungeon type.
#[inline]
pub fn is_dungeon(slot: &Slot, prog: &dyn Program, n: usize) -> bool {
    slot.zone == zone::command(n)
        && prog.face(slot.card, slot.face).types & crate::sba_cand::ty::DUNGEON != 0
}

/// Whether the abilities of `slot`, which name no zone, function in the command zone (CR
/// 113.6p): an emblem's (CR 114.4), and those of a conspiracy card that lies there face up (CR
/// 315.5). A commander there is neither, and its face is not read.
#[inline]
pub fn commands(slot: &Slot, prog: &dyn Program, n: usize) -> bool {
    if slot.zone != zone::command(n) || slot.cmdr & 3 != 0 {
        return false;
    }
    let types = prog.face(slot.card, slot.face).types;
    (types == 0 && !is_sheet(slot, prog))
        || (types & crate::sba_cand::ty::CONSPIRACY != 0
            && slot.status & status::FACE_DOWN == 0
            // Engine point (CR 315.5): a conspiracy does nothing in the command zone.
            && !gx_state::mutant::on("conspiracy-inert"))
}

/// Whether the abilities of `slot` function where it is: a permanent's on the
/// battlefield, an emblem's or a conspiracy's in the command zone ([`commands`]),
/// a dungeon's room abilities there too (CR 309.4).
#[inline]
pub fn functions(slot: &Slot, prog: &dyn Program, n: usize) -> bool {
    slot.zone == zone::battlefield(n)
        || commands(slot, prog, n)
        // Engine point (CR 309.4): a dungeon's abilities do not function.
        || (slot.zone == zone::command(n)
            && is_dungeon(slot, prog, n)
            && !gx_state::mutant::on("dungeon-inert"))
}

/// Whether a command-zone object of `zone_b` with a face of `types` and the
/// commander mark `cmdr` is an emblem (the slot-free form of [`is_emblem`]).
pub(crate) const fn has_none(zone_b: u8, types: u16, cmdr: u8) -> bool {
    zone_b == zone_bit::COMMAND && types == 0 && cmdr & 3 == 0
}

/// The zones a static ability of `slot` works in: its own when it names
/// some, else the battlefield, or the command zone for an emblem's or a conspiracy's (CR 113.6p, [`commands`]).
pub fn static_zones(zones: u8, slot: &Slot, prog: &dyn Program, n: usize) -> u8 {
    match zones {
        // Engine point (CR 113.6p): an emblem's static ability works on the
        // battlefield only, where an emblem never is.
        0 if is_emblem(slot, prog, n) && gx_state::mutant::on("emblem-static-battlefield-only") => {
            zone_bit::BATTLEFIELD
        }
        0 if commands(slot, prog, n) => zone_bit::COMMAND,
        0 => zone_bit::BATTLEFIELD,
        z => z,
    }
}

/// Bit position inside `02-signature`'s 16-bit `status` field (signature bit
/// `64 + 15 = 79`, pre-approved reserve bit): snapshots whether the object is
/// a commander ([`of`](gx_state::event::emit::commander::of); CR 903.3, 903.3a,
/// 903.3c, 707.2) so every LKI capture preserves commander-ness across `Shuffle` and
/// `SeatLeaves` (CR 608.2h, 800.4a).
pub(crate) const STATUS_COMMANDER: u32 = 15;

/// Signature status bits from the store's slot (02-signature `status`): an
/// ability on the stack is an ability, not a spell or card (CR 113.1, 112.1);
/// a copy of a spell is no card (CR 707.10a, 108.2b); an emblem, a face with
/// no card types (`types`) in the command zone, is no card (CR 114.5); bit 15
/// records commander-ness for LKI snapshots (CR 903.3, 903.3a, 707.2).
pub(crate) fn status_bits(slot: &Slot, st: u16, zone_b: u8, types: u16) -> u64 {
    const COMBAT_BITS: u16 = status::TRANSFORMED | status::ATTACKING | status::BLOCKING;
    const _: () = assert!(
        status::TRANSFORMED == 1 << 7
            && status::ATTACKING == 1 << 8
            && status::BLOCKING == 1 << 9
            && status::SICK << 4 == 1 << gx_prog::filter::status::SICK
            // The filter's status atoms: slot bit 2 lands at signature bit 2;
            // slot bit 7 lands at signature bit 6.
            && status::FACE_DOWN == 1 << gx_prog::filter::status::FACE_DOWN
            && gx_prog::filter::status::TRANSFORMED == 6
            && status::TRANSFORMED >> 1 == 1 << gx_prog::filter::status::TRANSFORMED
    );
    // Engine point (CR 110.5, 708.2): wrong, the view does not see a tapped or face-down status.
    let st = if gx_state::mutant::LIVE && gx_state::mutant::on("tapped-status-unseen") {
        st & !status::TAPPED
    } else if gx_state::mutant::LIVE && gx_state::mutant::on("face-down-status-unseen") {
        st & !status::FACE_DOWN
    } else {
        st
    };
    let mut b =
        (st & 0x3f) as u64 | ((st & COMBAT_BITS) >> 1) as u64 | ((st & status::SICK) as u64) << 4;
    let ability = zone_b == zone_bit::STACK && slot.stack_source != 0;
    let emblem = has_none(zone_b, types, slot.cmdr);
    if ability {
        use gx_prog::filter::status::{ABILITY, ACTIVATED};
        b |= 1 << ABILITY;
        // CR 113.3b: which of the two sorts it is.
        // Engine point: wrong, a triggered ability reads as an activated one and the reverse.
        if (slot.cast_flags & gx_state::event::push_ability::ACTIVATED != 0)
            != gx_state::mutant::on("ability-sorts-swapped")
        {
            b |= 1 << ACTIVATED;
        }
    } else if zone_b == zone_bit::STACK {
        b |= 1 << 11;
    }
    // Engine points (CR 108.2b, 111.6, 707.10a): a token or a spell copy counts as a card.
    let carried = status::CARRIED
        & !(u16::from(gx_state::mutant::on("token-counts-as-card")) * status::TOKEN)
        & !(u16::from(gx_state::mutant::on("copy-counts-as-card")) * status::COPY);
    if st & carried == 0 && !ability && !emblem {
        b |= 1 << 13;
    }
    if zone_b == zone_bit::BATTLEFIELD {
        b |= 1 << 14;
    }
    if gx_state::event::emit::commander::of(slot).is_some() {
        b |= 1 << STATUS_COMMANDER;
    }
    b
}
