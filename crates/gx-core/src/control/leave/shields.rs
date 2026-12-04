//! `gx-core::control::leave::shields`: the prevention shields a departure or a cleanup ends (13 "Leave").
//!
//! Design: [13-multiplayer.md](../../../../../docs/hld/13-multiplayer.md).

use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::{Rows, seat_in};
use crate::control::{Ctx, GameStore, StepError};

/// Calls `push` with one `ShieldEnd` per prevention shield in use (CR 514.2,
/// 615.1; 07 "Shield lifetime"): every one at cleanup (`leavers` none; a
/// shield made by a resolving effect lasts until end of turn, and nothing
/// makes a static one yet), or, for seats `leavers` leaving (800.4a), those
/// whose recipient is a leaver or is owned by one. A leaver owning only the
/// source ends nothing: its resolved effects last (800.4a).
///
/// Cost: the free mask alone while the pool is empty (one compare a word,
/// [`super::super::step::none_used`]), and no [`gx_view::derive::Facts`] on
/// that path ([`gx_view::derive::Source::shields_live`]): cleanup runs it
/// every turn and almost never has a shield live. With a live row the walk
/// visits the set bits of the used words (`!free`, one `trailing_zeros` a
/// row) rather than testing every row bit by bit; the slot table is read
/// only when a departure asks whose a shield is.
pub fn shield_ends<G: GameStore>(
    g: &G,
    leavers: Option<u8>,
    mut push: impl FnMut(Event) -> Result<(), StepError>,
) -> Result<(), StepError> {
    let (free, shields) = g.shields_live();
    if crate::control::step::none_used(free, shields.len()) {
        return Ok(());
    }
    // Only a departure asks whose a shield is: cleanup ends them all, and the
    // slot table would be 22 fields of `Facts` for nothing.
    let slots = leavers.map(|_| g.facts().slots);
    let mut base = 0usize;
    for &word in free {
        let left = shields.len().saturating_sub(base);
        if left == 0 {
            break;
        }
        // The mask's padding bits past the pool's last row are never set, so
        // the part word is cut to the rows it holds (the whole words are not).
        let mut used = !word;
        if left < 32 {
            used &= (1u32 << left) - 1;
        }
        while used != 0 {
            let k = base + used.trailing_zeros() as usize;
            used &= used - 1;
            let Some(sh) = shields.get(k) else {
                continue;
            };
            let ends = leavers.is_none_or(|m| {
                let seat = (sh.recipient < crate::exec::SEAT_LIMIT).then_some(sh.recipient as u8);
                let owner = slots.and_then(|sl| {
                    gx_state::store::resolve(sl, ObjRef::from_u32(sh.recipient))
                        .and_then(|si| sl.get(usize::from(si)))
                        .map(|s| s.owner())
                });
                [seat, owner].into_iter().flatten().any(|s| seat_in(m, s))
            });
            if ends {
                push(Event::new(EventKind::ShieldEnd, 0).with_c(k as u32))?;
            }
        }
        base += 32;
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
