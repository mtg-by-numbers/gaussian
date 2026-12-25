//! `gx-core::control::cast::origin::retrace`: casting a card with retrace from
//! its owner's graveyard (CR 702.81a, 601.2b, 601.2h, 118.8).
//!
//! Retrace is a static ability functioning in its owner's graveyard: the owner
//! may cast the card from there by paying its printed cost (CR 118.6 applies to
//! no-cost cards) plus discarding a land card from hand as an additional cost.
//! The spell is not exiled when it leaves the stack (CR 608.2n).
//!
//! Listed as `operand(slot, FACE, YARD)`, rewritten by [`begin`] to face 0 and
//! cast-as mode [`RETRACE`] so stage `COSTS` pays [`DISCARD_LAND`] only for a
//! retrace cast (never a normal cast from hand).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::filter::{Clause, Filter, MAX_CLAUSES, patch};
use gx_prog::op::spec::chars_field;
use gx_prog::spell::{Leg, leg};
use gx_prog::subtype_kinds::ty;
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::chars;

use super::super::Way;
use super::super::costs;
use super::{Listing, RETRACE, YARD, printed_testable};
use crate::control::{Ctx, GameStore, StepError};

/// Face nibble marking a [`YARD`] cast operand as a retrace cast (plain yard
/// permissions use face nibble 0).
pub(super) const FACE: u8 = 1;

const LAND: u128 = ty::LAND as u128;
const EMPTY_CLAUSE: Clause = Clause {
    mask: 0,
    want: 0,
    patch: patch::NONE,
};

const LAND_FILTER: Filter = Filter {
    clauses: [
        Clause {
            mask: LAND,
            want: LAND,
            patch: patch::NONE,
        },
        EMPTY_CLAUSE,
        EMPTY_CLAUSE,
        EMPTY_CLAUSE,
    ],
    n: 1,
    chars_reads: chars_field::CHARS_TYPES,
    ..Filter::ANY
};

const _: () = assert!(MAX_CLAUSES == 4);

/// CR 702.81a: discard one land card from the caster's hand as a mandatory
/// additional cost.
pub(in crate::control::cast) const DISCARD_LAND: Leg = Leg {
    kind: leg::DISCARD,
    n: 1,
    filter: LAND_FILTER,
};

/// The discard leg: a land card; the engine point (CR 702.81a) discards any
/// card. Debug builds only.
pub(in crate::control::cast) fn land_leg() -> Leg {
    if gx_state::mutant::on("retrace-discards-any-card") {
        return Leg {
            filter: Filter::ANY,
            ..DISCARD_LAND
        };
    }
    DISCARD_LAND
}

/// Rewrites `(FACE, YARD)` into printed face `0` with cast-as mode [`RETRACE`];
/// leaves every other `(face, cast_as)` unchanged.
pub(in crate::control::cast) const fn begin(face: u8, cast_as: u8) -> (u8, u8) {
    if cast_as == YARD && face == FACE {
        (0, RETRACE)
    } else {
        (face, cast_as)
    }
}

/// The mandatory discard-a-land leg for `slot` when cast via retrace
/// (`cast_as == RETRACE`); `None` for every other cast.
pub(in crate::control::cast) fn leg<G: EmitStore>(g: &mut G, slot: u16) -> Option<Leg> {
    g.regions()
        .slots
        .get(usize::from(slot))
        .is_some_and(|s| s.cast_as == RETRACE)
        .then(land_leg)
}

/// Whether `seat` may cast the graveyard card `(slot, card)` with retrace now
/// (CR 702.81a, 118.6, 601.2b, 601.2f, 601.2g).
pub(super) fn castable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card): (u16, u16),
    memo: &mut Listing<MODS, FLEX>,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let Some(spell) = prog.spell(card, 0) else {
        return Ok(false);
    };
    if prog.face(card, 0).no_cost || !chars::casting_active(prog, card, 0).any(|c| c.retrace()) {
        return Ok(false);
    }
    let inc =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map_or(0, |s| s.incarnation);
    let o = ObjRef {
        slot,
        incarnation: inc,
    };
    if costs::count(cx, o, seat, &land_leg())? < 1 {
        return Ok(false);
    }
    // What the walk does not find is for the judge to say (CR 601.2g).
    memo.way = Some(Way::Yard(FACE, YARD));
    let ok = memo.with_leg(cx, (seat, slot, 0), &land_leg(), |cx, memo| {
        printed_testable(cx, seat, (slot, card), &spell, memo, true, 0)
    });
    memo.way = None;
    ok
}
