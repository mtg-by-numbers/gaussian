//! `gx-core::control::activate::potential::coupled::spare`: the sources a
//! sacrifice leg of the walk takes last (CR 118.3, 601.2g, 601.2h, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! A permanent is sacrificed once (CR 118.3). A leg that sacrifices one of
//! several permanents (`legs::spared`) takes last a source whose own mana
//! ability sacrifices it, and a source whose coupled ability taps it: that
//! ability's mana abilities are activated before its costs are paid (CR
//! 601.2g, 601.2h), so mana from sacrificing the source cannot pay its own
//! cost: once sacrificed the source cannot pay its `{T}` (#6401). A leg that
//! still takes a source of the first kind trades its mana for the source's
//! ability; of the second, its mana pays anything but that ability's cost
//! (`coupled::live_yield`).

use gx_prog::spell::Ability;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::super::{costs, question::after};
use super::super::{Ctx, GameStore, StepError, ability_of, free};
use super::{pooled, shaped};

/// Which mana ability of `slot` sacrifices it (CR 118.3): `Some(1)` for a
/// cost-free one ([`free`]), else `Some(0)` for a coupled one ([`shaped`]),
/// `None` for neither. A leg that sacrifices another permanent takes such a
/// source last (`legs::spared`).
pub(in super::super) fn sacs_itself<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Result<Option<usize>, StepError> {
    kind(cx, slot, false)
}

/// The set a sacrifice leg spares `slot` in (`legs::spared`): [`sacs_itself`],
/// else `Some(0)` when a coupled ability of `slot` taps it ([`taps_for`]).
pub(in super::super) fn spare_kind<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Result<Option<usize>, StepError> {
    kind(cx, slot, true)
}

/// Whether `ab` is a coupled ability ([`shaped`] or [`pooled`]) that taps its
/// source: a leg of the walk that sacrificed the source feeds none of its cost
/// (CR 601.2g, 601.2h, 118.3; #6401).
pub(super) fn taps_for(ab: &Ability<'_>) -> bool {
    ab.tap && (shaped(ab) || pooled(ab)) && !gx_state::mutant::on("sac-leg-feeds-tap-filter")
}

fn kind<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    tapped: bool,
) -> Result<Option<usize>, StepError> {
    let (prog, mut want) = (
        cx.env.derive.prog,
        super::super::super::walk::mana_mask(cx, slot)?,
    );
    let mut out = None;
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        match ability_of(cx.g, &*cx.d, prog, slot, i) {
            Some(ab) if ab.mana && free(&ab) && after::uses_up(cx, slot, &ab) => {
                return Ok(Some(1));
            }
            Some(ab) if shaped(&ab) && costs::removes_self(&ab) => out = Some(0),
            Some(ab) if tapped && taps_for(&ab) => out = Some(0),
            _ => {}
        }
    }
    Ok(out)
}
