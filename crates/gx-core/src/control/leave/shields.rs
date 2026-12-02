//! `gx-core::control::leave::shields`: the prevention shields a departure or a cleanup ends (13 "Leave").
//!
//! Design: [13-multiplayer.md](../../../../../docs/hld/13-multiplayer.md).

use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::{Rows, seat_in, word_used};
use crate::control::{Ctx, GameStore, StepError};

/// Calls `push` with one `ShieldEnd` per prevention shield in use (CR 514.2,
/// 615.1; 07 "Shield lifetime"): every one at cleanup (`leavers` none; a
/// shield made by a resolving effect lasts until end of turn, and nothing
/// makes a static one yet), or, for seats `leavers` leaving (800.4a), those
/// whose recipient is a leaver or is owned by one. A leaver owning only the
/// source ends nothing: its resolved effects last (800.4a). Cost: the free mask's words while the pool is empty (one compare each),
/// else one pass over the S/16 rows.
pub fn shield_ends<G: GameStore>(
    g: &G,
    leavers: Option<u8>,
    mut push: impl FnMut(Event) -> Result<(), StepError>,
) -> Result<(), StepError> {
    let f = g.facts();
    if crate::control::step::none_used(f.shields_free, f.shields.len()) {
        return Ok(());
    }
    let owner = |v: u32| {
        gx_state::store::resolve(f.slots, ObjRef::from_u32(v))
            .and_then(|si| f.slots.get(usize::from(si)))
            .map(|s| s.owner())
    };
    for (k, sh) in f.shields.iter().enumerate() {
        if !word_used(f.shields_free, k) {
            continue;
        }
        let ends = leavers.is_none_or(|m| {
            let seat = (sh.recipient < crate::exec::SEAT_LIMIT).then_some(sh.recipient as u8);
            [seat, owner(sh.recipient)]
                .into_iter()
                .flatten()
                .any(|s| seat_in(m, s))
        });
        if ends {
            push(Event::new(EventKind::ShieldEnd, 0).with_c(k as u32))?;
        }
    }
    Ok(())
}

/// [`shield_ends`] at cleanup (CR 514.2), staged into `env.staged` from row
/// `from`; returns the next free row.
pub fn stage_shield_ends<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    from: usize,
) -> Result<usize, StepError> {
    let mut rows = Rows {
        out: cx.env.staged.get_mut(from..).unwrap_or(&mut []),
        n: 0,
        count_only: false,
    };
    shield_ends(&*cx.g, None, |ev| rows.push(ev))?;
    Ok(from + rows.n)
}
