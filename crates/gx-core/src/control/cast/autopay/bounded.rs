//! `gx-core::control::cast::autopay::bounded`: the fallback of automatic
//! payment's canonical plan (CR 601.2g, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Automatic payment".

use super::*;

/// The flexible step and the greedy loop, the fallback of the canonical plan,
/// leaving out the source `reserved` and those in `out`.
pub(super) fn step<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    pips: &WidePips,
    mut cells: [u32; unit::CELLS],
    (reserved, out): (Option<u16>, Option<&[u32; SLOT_WORDS]>),
    admit: u128,
) -> Result<Auto, StepError> {
    // A program with no flexible source never builds the supply.
    let mut taken = [0u32; SLOT_WORDS];
    if cx.env.derive.prog.features().flex_mana {
        let (a, flex) = flex_step(cx, seat, pips, cells, (reserved, out), admit)?;
        if let Some(a) = a {
            return Ok(a);
        }
        taken = flex;
    }
    if let Some(r) = reserved
        && let Some(w) = taken.get_mut(usize::from(r) / 32)
    {
        *w |= 1 << (r % 32);
    }
    for (w, &o) in taken.iter_mut().zip(out.into_iter().flatten()) {
        *w |= o;
    }
    let prog = cx.env.derive.prog;
    let mine = act_::try_controlled(cx, seat, true)?;
    let mut low: Option<(u16, u8)> = None;
    let sources: u32 = mine.iter().map(|w| w.count_ones()).sum();
    for _ in 0..sources {
        let want = short_colour(&cells, pips, admit);
        let want_snow = want.is_none() && short_snow(&cells, pips, admit);
        let Some((slot, i)) = pick(cx, seat, &mine, &taken, want, want_snow, admit)? else {
            return Ok(Auto::Ask);
        };
        if let Some(w) = taken.get_mut(usize::from(slot) / 32) {
            *w |= 1 << (slot % 32);
        }
        if low.is_none_or(|(s, _)| slot < s) {
            low = Some((slot, i));
        }
        add_yield((cx.g, &*cx.d), prog, slot, i, &mut cells);
        if mana::plan(&cells, pips, admit).is_some() {
            return Ok(low.map_or(Auto::Ask, |(s, i)| Auto::Activate(s, i)));
        }
    }
    Ok(Auto::Ask)
}
