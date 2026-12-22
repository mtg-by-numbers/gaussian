//! `gx-core::control::cast::autopay::tap_last`: rule 5's last step of automatic
//! payment, a mana ability that taps other permanents (CR 605.1a, 601.2g, 118.10).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Automatic payment".

use super::*;

/// Rule 5's last step: a mana ability that taps other permanents
/// (`activate::tapping`), after the mechanical sources the rest of the total
/// needs, which are tapped first so they are no candidates of its cost
/// (CR 118.10). The ability's own cost decision is the player's.
pub(super) fn step<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    pips: &WidePips,
    bar: Bar,
    admit: u128,
) -> Result<Auto, StepError> {
    let Some((slot, i)) = act_::try_first_tapping(cx, seat, bar, pips, admit)? else {
        return Ok(Auto::Ask);
    };
    let Some(narrow) = pips.as_pips() else {
        return Ok(Auto::Activate(slot, i));
    };
    // What the total still owes once the ability's mana is in hand.
    let mut cells = [0u32; unit::CELLS];
    add_yield((cx.g, &*cx.d), cx.env.derive.prog, slot, i, &mut cells);
    let owed = mana::owed(&cells, &narrow, admit);
    let cells = mana::pool(cx.g, seat);
    if mana::plan(&cells, &owed, admit).is_some() {
        return Ok(Auto::Activate(slot, i));
    }
    // The rest of the total is planned beside the ability: not from its own
    // source, nor from what its tap needs (CR 601.2g, 118.10).
    let taps = act_::TapCost::of_mana(cx, seat, (slot, i))?;
    // Engine point (CR 601.2g, 118.10): wrong, the plan may tap either for mana.
    let Some(taps) =
        taps.filter(|_| !gx_state::mutant::on("autopay-plans-from-the-tapping-source"))
    else {
        return mechanical_step(cx, seat, &owed.wide(), bar.reserved(), admit);
    };
    let prog = cx.env.derive.prog;
    let own = act_::ability_of(cx.g, &*cx.d, prog, slot, i)
        .is_some_and(|ab| ab.tap)
        .then_some(slot);
    if let Some(a) = tap_cost::planned(cx, seat, &owed, &cells, (bar, admit), (&taps, own))? {
        return Ok(a);
    }
    mechanical_step(cx, seat, &owed.wide(), bar.reserved(), admit)
}
