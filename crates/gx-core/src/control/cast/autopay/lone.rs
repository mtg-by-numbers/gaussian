//! `gx-core::control::cast::autopay::lone`: rule 6 of automatic payment, its
//! last look before it poses the mana window (CR 601.2g, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Automatic payment".
//!
//! Rules 2 to 5 can leave the rule with no step once a costly source is floated
//! (a life source, rule 3), or with one the seat decides (a discard, rule 5): the
//! free sources left no longer pay alone, so rule 2 takes none of them. The
//! window the payer would then pose can list one entry only, a source of rule 1's
//! shape, which the seat must take; the payer takes it itself, as the answer the
//! window forces, so it never poses a question with one option for a source its
//! own rule 1 takes. Run only under automatic payment, after the rule asked.

use super::*;
use crate::legal::{Sink, arg_of, class, class_of};

/// The window's one listed entry, when `list` (the window's listing, called with
/// a two-entry head sink) lists exactly one and it is a mana ability whose shape
/// is rule 1's (`{T}`, no other cost, `ADD_MANA` ops the board fixes, any
/// restriction class): its (slot, ability index); `None` otherwise.
pub(crate) fn take<J, L, G, C>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    list: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>, &mut Sink<'_>) -> Result<(), StepError>,
) -> Result<Option<(u16, u8)>, StepError>
where
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
{
    let mut head = [0u32; 2];
    let mut sink = Sink::head(&mut head);
    list(cx, &mut sink)?;
    let n = sink.count();
    let [code, _] = head;
    if n != 1 || class_of(code) != class::MANA {
        return Ok(None);
    }
    let (slot, i) = act_::split(arg_of(code));
    let Some(ab) = act_::ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, i) else {
        return Ok(None);
    };
    // Engine point (CR 601.2g, 605.3a): the payer poses the one-option window.
    let takes = mechanical_now(cx, &ab, seat, slot, u128::MAX) != 0
        && !gx_state::mutant::on("autopay-asks-lone-free-source");
    Ok(takes.then_some((slot, i)))
}
