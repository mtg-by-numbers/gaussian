//! `gx-core::control::pay::before`: what a payment window lists by the count and the judge, for the
//! payments that the packed search does not know ([`super::finish`]).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Who asks the judge".

use super::*;

/// Whether the window of frame `f` lists mana ability `i` of the permanent in `slot`.
pub(super) fn lists<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    (slot, i): (u16, u8),
) -> Result<bool, StepError> {
    let bar = bar(cx, f)?;
    // What `bar` keeps, `try_lists` refuses.
    if !activate::try_activatable(cx, seat, slot, i, true)? {
        return Ok(false);
    }
    // An ability that gives its source up and leaves the total unpayable is not an answer (601.2g).
    let t = cx.read_plan(f.at as usize);
    let admit = super::super::admit::admit(cx, f)?;
    let tap_pay = super::super::cast::convoke::tap_pay_face(cx, f)?;
    let due = due(cx, f, seat)?;
    let how = (admit, tap_pay);
    let Some(loose) =
        activate::try_lists(cx, seat, bar, &t, how, (due.as_ref(), Some(f)), (slot, i))?
    else {
        return Ok(false);
    };
    // Nor one after which the payment is surely lost, where another may do.
    let of = Some((slot, i, loose, &bar));
    Ok(!losing::refused(cx, f, seat, of, |l| l.loses(slot, i))?)
}

/// Whether it lists the permanents that help to pay, or with `delve` the cards that do.
pub(super) fn helps<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    delve: bool,
) -> Result<bool, StepError> {
    let loses = if delve { After::delve } else { After::convoke };
    Ok(!losing::refused(cx, f, seat, None, loses)?)
}
