//! `gx-core::control::cast::convoke::forage`: a delve or convoke cast from a
//! hand beside a mana ability with a forage cost (CR 701.61a, 702.66a,
//! 702.51a, 601.2g-h, 118.3).
//!
//! The potential counts a forage leg's mana and holds its three graveyard
//! cards from delve (`activate::claimed_pools`). Delve pays one generic per
//! card, so the same source tapped for other mana while delve takes those
//! cards may pay where the forage does not. When the test with the forage
//! counted fails and some forage leg took cards (`Env::forage_took`), the cast
//! is tested once more with every forage leg counting nothing
//! (`Env::forage_off`): each test alone counts no card twice.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_prog::spell::{GENERIC, Pips};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;

use super::super::super::{Ctx, GameStore, StepError, activate};
use super::{TapPay, kept, units_slow};
use crate::mana;

/// The test of `pays_slow_granted`, again with forage legs counting nothing,
/// for a cast from `seat`'s hand (`skip` is the card); false for a cast from
/// anywhere else, whose listing holds cards this walk does not know.
#[cold]
#[inline(never)]
pub(super) fn pays_without<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, skip): (u8, Option<u16>),
    tp: TapPay,
    total: &Pips,
    admit: u128,
) -> Result<bool, StepError> {
    let hand = zone::hand(usize::from(seat));
    let at = skip.and_then(|c| cx.g.regions().slots.get(usize::from(c)).map(|s| s.zone));
    if at.is_some_and(|z| z != hand) {
        return Ok(false);
    }
    cx.env.forage_off = true;
    let r = test(cx, (seat, skip), tp, total, admit);
    cx.env.forage_off = false;
    r
}

fn test<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, skip): (u8, Option<u16>),
    tp: TapPay,
    total: &Pips,
    admit: u128,
) -> Result<bool, StepError> {
    let mut s = mana::Supply::of([0; gx_state::event::mana::CELLS]);
    let walk = ([skip, None], None, None);
    activate::try_potential_into_without_life(cx, seat, walk, (0, 0), (&mut s, None, None))?;
    let want = kept::Want::Total(crate::cost::PipCost::wide(total));
    let gen_only = units_slow(
        cx,
        tp,
        ((seat, admit), want),
        (skip, None, &activate::Bar::NONE),
        &mut s,
    )?;
    let mut t = *total;
    if let Some(g) = t.get_mut(GENERIC) {
        *g = g.saturating_sub(gen_only);
    }
    Ok(mana::pays(&s, &t, admit))
}
