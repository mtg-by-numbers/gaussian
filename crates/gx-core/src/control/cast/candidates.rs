//! `gx-core::control::cast::candidates`: target candidates (CR 115.1,
//! 115.5, 601.2c), seats then slots, never the spell itself.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::{Ctx, GameStore, StepError};
use super::SLOT_BASE;
use crate::target;

/// Candidate target codes for `spec` in ascending order (seats, then slots),
/// never the spell itself (CR 115.5).
pub(super) fn candidates<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &gx_prog::spell::Target,
    me: u16,
    mut each: impl FnMut(u32) -> bool,
) -> Result<(), StepError> {
    let n = cx.seats();
    for s in 0..n as u32 {
        if target::legal(cx, spec, s)? && !each(s) {
            return Ok(());
        }
    }
    let slots = cx.g.regions().slots.len();
    for i in 0..slots {
        let Some(s) = cx.g.regions().slots.get(i).copied() else {
            break;
        };
        let r = ObjRef {
            slot: i as u16,
            incarnation: s.incarnation,
        };
        if i as u16 != me && target::legal(cx, spec, r.to_u32())? && !each(SLOT_BASE + i as u32) {
            return Ok(());
        }
    }
    Ok(())
}

pub(super) fn first_candidate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &gx_prog::spell::Target,
    me: u16,
) -> Result<Option<u32>, StepError> {
    let mut found = None;
    candidates(cx, spec, me, |c| {
        found = Some(c);
        false
    })?;
    Ok(found)
}
