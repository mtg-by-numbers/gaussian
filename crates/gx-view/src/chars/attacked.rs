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
use gx_prog::filter::{Filter, atom, blocked_by, defender};
use gx_state::event::emit::unpaid;
use gx_state::event::emit::{combat_at, combat_blocked_by, combat_role};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d10_combat::{BlockPair, Combatant};
use gx_state::store::d15_everything_in::Sticker;
use gx_state::zone::status;

/// Combatant targets below this are seats; above it, an object ref
/// (`gx_core::exec::SEAT_LIMIT`).
const SEAT_LIMIT: u32 = 0x1_0000;

/// The [`defender`] code of the attacker in slot `si` for the static's
/// controller `you` (CR 508.1b): [`defender::NONE`] for a slot that is not an
/// attacker, whose attack is still being paid for (CR 508.1k) or that attacks a planeswalker or
/// battle.
pub(super) fn code(f: &Facts<'_>, si: usize, you: u8) -> u8 {
    let (combat, combatants, _) = f.fight.rows();
    let n = match (
        combat.get(combat_at::N_COMBATANTS),
        combat.get(combat_at::N_COMBATANTS + 1),
    ) {
        (Some(&l), Some(&h)) => usize::from(u16::from_le_bytes([l, h])),
        _ => 0,
    };
    combatants
        .get(..n.min(combatants.len()))
        .and_then(|rows| {
            rows.iter().find(|c| {
                c.obj != 0
                    && c.flags & combat_role::MASK == combat_role::ATTACKER
                    && usize::from(ObjRef::from_u32(c.obj).slot) == si
            })
        })
        .filter(|c| c.target < SEAT_LIMIT && in_combat(f, si, status::ATTACKING))
        .and_then(|c| u8::try_from(c.target).ok())
        .map_or(defender::NONE, |s| defender::code(s, you))
}

impl Facts<'_> {
    /// `slot`'s status as the rules see it: a creature whose attack or block is still being paid
    /// for is not attacking or blocking (CR 508.1k, 509.1g).
    #[inline]
    pub fn status(&self, slot: &Slot) -> u16 {
        if slot.status & (status::ATTACKING | status::BLOCKING) == 0 {
            return slot.status;
        }
        counted(slot, self.fight)
    }
}

impl<'a> Facts<'a> {
    /// The stickers on objects and the free mask of their rows, set = free (15, CR 123.3).
    #[inline]
    pub fn stickers(&self) -> (&'a [Sticker], &'a [u32]) {
        self.fight.stickers()
    }
}

/// The combat of a store (10), the declaration it is paying for (04), and its stickers (15): what few refreshes read.
pub trait Fight {
    /// The combat header, whose row count bounds the combatants; the combatant rows (CR 508.1b);
    /// and the block pairs (CR 509.1h).
    fn rows(&self) -> (&[u8], &[Combatant], &[BlockPair]);
    /// The status bits that do not count yet, and the seat whose creatures they do not count for.
    fn unpaid(&self) -> Option<unpaid::Unpaid>;
    /// The sticker rows and their free mask (CR 123.3).
    fn stickers(&self) -> (&[Sticker], &[u32]);
}

#[inline(never)]
fn counted(slot: &Slot, store: &dyn Fight) -> u16 {
    match store.unpaid() {
        Some((bit, seat)) if seat == slot.controller() => slot.status & !bit,
        _ => slot.status,
    }
}

/// Whether slot `si` has the combat status `bit` as the rules see it ([`Facts::status`]).
fn in_combat(f: &Facts<'_>, si: usize, bit: u16) -> bool {
    f.slots.get(si).is_some_and(|s| f.status(s) & bit != 0)
}

/// [`blocked_by::SOURCE`] when `fl` reads it and slot `si` is blocked by, or blocks, `src`.
#[inline]
pub(super) fn blocked_by_source(f: &Facts<'_>, fl: &Filter, si: usize, src: u32) -> u8 {
    if fl.reads_blocked_by() {
        pair_with_source(f, fl, si, src)
    } else {
        0
    }
}

/// [`blocked_by_source`] of a filter that reads a pair: the sides its atoms name.
#[inline(never)]
fn pair_with_source(f: &Facts<'_>, fl: &Filter, si: usize, src: u32) -> u8 {
    let obj = f
        .slots
        .get(si)
        .map_or(0, |s| si as u32 | u32::from(s.incarnation) << 16);
    let (combat, combatants, pairs) = f.fight.rows();
    let blocks = |atk: u32, blk: u32| {
        combat_blocked_by(combat, combatants, pairs, atk, Some(blk))
            // CR 509.1g: not while the block is still being paid for.
            && in_combat(f, usize::from(ObjRef::from_u32(blk).slot), status::BLOCKING)
    };
    // CR 508.1b, 607.2d: "you" of the code is the player the source chose.
    let chosen = || {
        // Engine point: wrong, whichever player it attacks.
        let any = || gx_state::mutant::on("attacked-chosen-player-is-any");
        let c = super::chosen::seat_of(f, src).map(|s| code(f, si, s));
        c.is_some_and(|c| c == defender::YOU || c != defender::NONE && any())
    };
    let hit = (fl.holds(atom::ATTACKING_CHOSEN_PLAYER) && chosen())
        || (fl.holds(atom::BLOCKED_BY_SOURCE) && blocks(obj, src))
        || (fl.holds(atom::BLOCKING_SOURCE)
            && blocks(src, obj)
            // Engine point (CR 509.1g, 611.3a): a static ability does not see the blockers.
            && !gx_state::mutant::on("blocking-unread-in-statics"));
    if hit { blocked_by::SOURCE } else { 0 }
}
