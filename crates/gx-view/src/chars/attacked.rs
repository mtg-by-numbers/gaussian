//! Whom an attacker attacks, for a static's program filter in the layer walk
//! (CR 508.1b, 611.3a).
//!
//! A creature attacks one player, planeswalker or battle (CR 508.1b), so
//! only a combatant row whose target is a seat answers a player. The walk's
//! [`Facts`] carry the combat table, so a filter that tests the attacked
//! seat ([`pf::Filter::reads_defender`]) sees it, as the choice and target
//! callers do through their own store read.
//!
//! Cost: a filter with no such atom never reaches this module; one that does
//! pays one pass over the live combatant rows per candidate tested.

use crate::derive::Facts;
use gx_prog::filter::{Filter, blocked_by, defender};
use gx_state::event::emit::{combat_at, combat_blocked_by, combat_role};
use gx_state::store::ObjRef;

/// Combatant targets below this are seats; above it, an object ref
/// (`gx_core::exec::SEAT_LIMIT`).
const SEAT_LIMIT: u32 = 0x1_0000;

/// The [`defender`] code of the attacker in slot `si` for the static's
/// controller `you` (CR 508.1b): [`defender::NONE`] for a slot that is not an
/// attacker or that attacks a planeswalker or battle.
pub(super) fn code(f: &Facts<'_>, si: usize, you: u8) -> u8 {
    let n = match (
        f.combat.get(combat_at::N_COMBATANTS),
        f.combat.get(combat_at::N_COMBATANTS + 1),
    ) {
        (Some(&l), Some(&h)) => usize::from(u16::from_le_bytes([l, h])),
        _ => 0,
    };
    f.combatants
        .get(..n.min(f.combatants.len()))
        .and_then(|rows| {
            rows.iter().find(|c| {
                c.obj != 0
                    && c.flags & combat_role::MASK == combat_role::ATTACKER
                    && usize::from(ObjRef::from_u32(c.obj).slot) == si
            })
        })
        .filter(|c| c.target < SEAT_LIMIT)
        .and_then(|c| u8::try_from(c.target).ok())
        .map_or(defender::NONE, |s| defender::code(s, you))
}

/// [`blocked_by::SOURCE`] when `fl` reads it and slot `si` is blocked by `src`.
#[inline]
pub(super) fn blocked_by_source(f: &Facts<'_>, fl: &Filter, si: usize, src: u32) -> u8 {
    let atk = f
        .slots
        .get(si)
        .map_or(0, |s| si as u32 | u32::from(s.incarnation) << 16);
    if fl.reads_blocked_by()
        && combat_blocked_by(f.combat, f.combatants, f.block_pairs, atk, Some(src))
    {
        blocked_by::SOURCE
    } else {
        0
    }
}
