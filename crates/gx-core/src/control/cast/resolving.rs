//! `gx-core::control::cast::resolving`: a cast during a resolution (CR
//! 608.2g, 118.9).
//!
//! Design: [05-cast-resolve.md, "Cast during resolution"](../../../../../docs/hld/05-cast-resolve.md).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::{Ctx, GameStore, StepError};
use super::begin;

/// `Cast` frame `flags` bits (05-cast-frame.toml: no_stack, free, as_flash).
pub mod flag {
    /// Cast without paying its mana cost (CR 118.9).
    pub const FREE: u8 = 2;
    /// `CastCommitted` waits in a `Replace` frame (D4, REVIEW-main F8): the
    /// next entry at 601.2i only closes the mark.
    pub const COMMITTED: u8 = 8;
    /// `PushSpell` was proposed (601.2a): a re-entry after a `Replace`
    /// frame only reads where the card went (REVIEW-main-c078104 F24).
    pub const PUSHED: u8 = 16;
}

/// A cast during a resolution (CR 608.2g; 05 "Cast during resolution"):
/// the routine's `CAST` op has picked `card`, so no 601.3 timing test
/// applies. Opens the undo mark and pushes the `Cast` frame above the
/// `Resolve` frame; with `free` the mana cost is not paid (118.9). At
/// `CastCommitted` the frame pops back to `Resolve` with no priority.
pub fn begin_resolving<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    card: ObjRef,
    free: bool,
) -> Result<(), StepError> {
    if gx_state::store::resolve(cx.g.regions().slots, card).is_none() {
        return Ok(());
    }
    // 601.2c, 601.2d: a spell whose targets cannot be chosen is not cast;
    // the routine's `CAST` goes on to its next candidate (F24).
    let prog = cx.env.derive.prog;
    let Some(spell) = super::spell_of(cx.g, prog, card.slot) else {
        return Ok(());
    };
    if !super::candidates::targets_feasible(cx, &spell, card.slot, seat)? {
        return Ok(());
    }
    // The flags go into the frame with its push: no write after the mark
    // opens can fail and leave it open (F24).
    let mut r = begin::prepare(cx, seat, card.slot)?;
    if free {
        r.flags = flag::FREE;
    }
    begin::open(cx, r)
}
