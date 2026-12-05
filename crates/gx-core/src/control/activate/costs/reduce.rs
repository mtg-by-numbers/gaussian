//! `gx-core::control::activate::costs::reduce`: "this ability costs {n}
//! less to activate for each ..." (`leg::REDUCE_EACH`, CR 601.2f, 118.7).
//!
//! The reduction is not a cost part paid: it lowers the ability's mana cost
//! after it is determined and locked (CR 601.2f, 602.2b), so the count is
//! taken once, when the total is locked and the listing tests it. Only the
//! generic part moves: a reduction of generic mana cannot take a coloured pip
//! (CR 118.7), and the surplus is lost, never negative. The count is
//! [`super::requires::count`]'s walk: the activator's phased-in permanents
//! that pass the leg's filter, the source counting when the filter says so.
//! An ability with no leg past mana and `{T}` returns its cost at once, so
//! every compiled card keeps today's path.

use gx_prog::spell::{Ability, GENERIC, Pips, leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::ViewId;

use super::super::super::{Ctx, GameStore, StepError};

/// `ab`'s mana cost with every `REDUCE_EACH` leg's reduction applied to the
/// generic part (CR 601.2f, 118.7).
pub(crate) fn cost<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> Pips {
    if ab.costs.is_empty() {
        return ab.cost;
    }
    let generic = usize::from(ab.cost.get(GENERIC).copied().unwrap_or(0));
    let mut cut = 0usize;
    for l in ab.costs.iter().filter(|l| l.kind == leg::REDUCE_EACH) {
        let n = usize::from(super::requires::count(cx, seat, slot, l));
        cut = cut.saturating_add(n.saturating_mul(usize::from(l.n)));
    }
    let mut out = ab.cost;
    if let Some(g) = out.get_mut(GENERIC) {
        *g = u8::try_from(generic.saturating_sub(cut)).unwrap_or(0);
    }
    out
}

/// The mana total `ab` locks when it is activated (CR 601.2f): its cost with
/// every reduction leg applied ([`cost`]), the `chars` view pulled once
/// before the count so a capacity stall is a counted stall (D5).
pub(in super::super) fn reduced_total<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> Result<Pips, StepError> {
    if ab.costs.iter().any(|l| l.kind == leg::REDUCE_EACH) {
        cx.pull(ViewId::Chars)?;
    }
    Ok(cost(cx, seat, slot, ab))
}
