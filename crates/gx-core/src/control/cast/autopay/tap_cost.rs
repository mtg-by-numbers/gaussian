//! `gx-core::control::cast::autopay::tap_cost`: automatic payment of an
//! activation whose own cost still has to tap other permanents (CR 602.2b,
//! 601.2g, 601.2h, 118.3; #6735).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Automatic payment".
//!
//! The mana comes before the tap, so a plan that taps what the leg needs ends in
//! a rollback. The rule stays the same over fewer sets: the best of those that
//! leave the leg enough permanents ([`sparing::best`]). A step no plan stands
//! behind (the bounded fallback, a source with a cost of its own) is taken only
//! when the total and the leg can both be paid after it
//! ([`TapCost::leaves`](act_::TapCost::leaves)); else the window is posed.

use super::plan::sparing;
use super::*;

/// [`try_next_except`] for a frame with the tap leg `taps`.
pub(super) fn step<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    pips: &WidePips,
    (bar, admit): (Bar, u128),
    taps: &act_::TapCost,
) -> Result<Auto, StepError> {
    let cells = mana::pool(cx.g, seat);
    if mana::plan(&cells, pips, admit).is_some() {
        return Ok(Auto::Pay);
    }
    if let Some(p) = pips.as_pips()
        && let Some(a) = planned(cx, seat, &p, &cells, (bar, admit), (taps, None))?
    {
        return Ok(a);
    }
    let mut out = [0u32; SLOT_WORDS];
    // Each turn leaves one more source out, so the loop ends.
    while let Auto::Activate(slot, i) =
        bounded::step(cx, seat, pips, cells, (bar.reserved(), Some(&out)), admit)?
    {
        if taps.leaves(cx, seat, (slot, i), (pips, admit), &bar)? {
            return Ok(Auto::Activate(slot, i));
        }
        let Some(w) = out.get_mut(usize::from(slot) / 32) else {
            break;
        };
        *w |= 1 << (slot % 32);
    }
    Ok(
        match costly_step(cx, seat, pips, (bar, admit), Auto::Ask)? {
            Auto::Activate(slot, i)
                if !taps.leaves(cx, seat, (slot, i), (pips, admit), &bar)? =>
            {
                Auto::Ask
            }
            a => a,
        },
    )
}

/// The first source of the best plan that spares the leg (rule 2 of the module
/// doc of [`super`]); `None` when the bounded search finds none.
/// `own`, a source the leg's ability taps itself, is left out. The rest of
/// the plan is not kept: the next opening asks again, for this frame's leg.
pub(super) fn planned<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    pips: &Pips,
    cells: &[u32; unit::CELLS],
    (bar, admit): (Bar, u128),
    (taps, own): (&act_::TapCost, Option<u16>),
) -> Result<Option<Auto>, StepError> {
    cx.pull(gx_view::derive::ViewId::SbaCand)?;
    let mut cands = [plan::Cand::EMPTY; plan::MAX_CANDS];
    let Some((n, _)) = plan::collect_steady(cx, seat, bar.reserved(), admit, &mut cands) else {
        return Ok(None);
    };
    let cands = cands.get(..n).unwrap_or(&[]);
    let (mut wanted, mut less) = (0u32, 0u32);
    for (i, c) in cands.iter().enumerate() {
        wanted |= u32::from(taps.takes(c.key as u16)) << i;
        less |= u32::from(own == Some(c.key as u16)) << i;
    }
    let mut chosen = [false; plan::MAX_CANDS];
    let leg = (wanted, taps.spare(), less);
    Ok(sparing::best(cells, pips, cands, admit, leg, &mut chosen)
        .and_then(|_| first_of(cells, pips, (cands, &chosen), admit))
        .map(|(_, _, a)| a))
}
