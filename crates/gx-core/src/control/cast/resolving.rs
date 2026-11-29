//! `gx-core::control::cast::resolving`: a cast during a resolution (CR
//! 608.2g, 118.9).
//!
//! Design: [05-cast-resolve.md, "Cast during resolution"](../../../../../docs/hld/05-cast-resolve.md).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::{Ctx, GameStore, StepError};
use super::{FLAGS, begin};

/// `Cast` frame `flags` bits (05-cast-frame.toml: no_stack, free, as_flash).
pub mod flag {
    /// Cast without paying its mana cost (CR 118.9).
    pub const FREE: u8 = 2;
    /// `CastCommitted` waits in a `Replace` frame (D4, REVIEW-main F8): the
    /// next entry at 601.2i only closes the mark.
    pub const COMMITTED: u8 = 8;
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
    begin(cx, seat, card.slot)?;
    if free {
        let top = cx.top().ok_or(StepError::NoGame)?;
        cx.set(top.at as usize + FLAGS, 1, u64::from(flag::FREE))?;
    }
    Ok(())
}
