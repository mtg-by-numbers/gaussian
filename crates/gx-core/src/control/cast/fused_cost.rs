//! `gx-core::control::cast::fused_cost`: the engine points of a fused split
//! spell's total cost (CR 702.102c). The real cost is face 0's, which holds
//! both halves' mana costs; each point prices the fused cast at the left
//! half's alone. Compiled out of a release build.

use gx_prog::spell::{Pips, Spell};
use gx_state::event::emit::cast_as;
use gx_view::ce::part::split;

/// The listing's test: under `fused-listing-left-cost-only` a fuse card's
/// face 0 is priced as its left half.
pub(super) fn listing<'p>(
    prog: &'p dyn gx_view::derive::Program,
    card: u16,
    face: u8,
    spell: &Spell<'p>,
) -> Option<Spell<'p>> {
    if face != 0
        || !gx_state::mutant::on("fused-listing-left-cost-only")
        || prog.split_flags(card) & split::FUSE == 0
    {
        return None;
    }
    let mut s = *spell;
    s.cost = prog.spell(card, 1)?.cost;
    Some(s)
}

/// The cost stage's price: under `fused-payment-left-cost-only` a fused
/// cast pays the left half's cost.
pub(super) fn paid(prog: &dyn gx_view::derive::Program, card: u16, as_: u8, cost: Pips) -> Pips {
    if as_ == cast_as::FUSED && gx_state::mutant::on("fused-payment-left-cost-only") {
        return prog.spell(card, 1).map_or(cost, |s| s.cost);
    }
    cost
}
