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
/// never the spell itself (CR 115.5), for a spell controlled by `by`.
pub(crate) fn candidates<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &gx_prog::spell::Target,
    me: u16,
    by: u8,
    mut each: impl FnMut(u32) -> bool,
) -> Result<(), StepError> {
    // `target::legal`'s seat test, with the live mask read once: a seat in
    // the game (CR 800.4a) when the spec takes players.
    if spec.players {
        let (n, live) = (cx.seats().min(8), cx.live_mask());
        for s in 0..n as u32 {
            if live & (1 << s) != 0 && !each(s) {
                return Ok(());
            }
        }
    }
    // A player-only target names no zone: no slot can be legal (CR 115.1).
    if spec.zones == 0 {
        return Ok(());
    }
    let (slots, layout) = (cx.g.regions().slots.len(), cx.layout_seats());
    // The spell's colours, once, for protection (CR 702.16b).
    let src = cx.g.regions().slots.get(usize::from(me)).map(|s| ObjRef {
        slot: me,
        incarnation: s.incarnation,
    });
    let colours = match src {
        Some(o) => target::source_colours(cx, o.to_u32())?,
        None => 0,
    };
    for i in 0..slots {
        let Some(s) = cx.g.regions().slots.get(i).copied() else {
            break;
        };
        // `target::legal`'s zone test, first and without its lookups: a
        // free slot or one in a zone the spec does not name is skipped.
        let named = target::code_of(s.zone, layout).is_some_and(|c| spec.zones & (1 << c) != 0);
        if !named {
            continue;
        }
        let r = ObjRef {
            slot: i as u16,
            incarnation: s.incarnation,
        };
        if i as u16 != me
            && target::legal(cx, spec, r.to_u32(), by, colours)?
            && !each(SLOT_BASE + i as u32)
        {
            return Ok(());
        }
    }
    Ok(())
}

pub(crate) fn first_candidate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &gx_prog::spell::Target,
    me: u16,
    by: u8,
) -> Result<Option<u32>, StepError> {
    let mut found = None;
    candidates(cx, spec, me, by, |c| {
        found = Some(c);
        false
    })?;
    Ok(found)
}
