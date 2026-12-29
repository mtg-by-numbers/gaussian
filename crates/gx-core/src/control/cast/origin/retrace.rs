//! `gx-core::control::cast::origin::retrace`: casting a card with retrace from
//! its owner's graveyard (CR 702.81a, 601.2b, 601.2h, 118.8).
//!
//! Retrace is a static ability functioning in its owner's graveyard: the owner
//! may cast the card from there by paying its printed cost (CR 118.6 applies to
//! no-cost cards) plus discarding a land card from hand as an additional cost.
//! The spell is not exiled when it leaves the stack (CR 608.2n).
//!
//! Listed by [`super::given`] as `operand(slot, FACE, YARD)`, or [`OTHER`] for another
//! face of the card, rewritten by [`begin`]: the cast frame says that a land card is
//! discarded (`price::RETRACED`), which stage `COSTS` pays ([`DISCARD_LAND`]).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::filter::{Clause, Filter, MAX_CLAUSES, patch};
use gx_prog::op::spec::chars_field;
use gx_prog::spell::{Leg, leg};
use gx_prog::subtype_kinds::ty;
use gx_state::event::EmitStore;
use gx_state::event::emit::cast_as;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Program;

use super::super::price;
use super::top_permit::faces::option;
use super::{RETRACE, YARD};
use crate::control::{Ctx, GameStore};

/// Face nibble marking a [`YARD`] cast operand as a retrace cast (plain yard
/// permissions use face nibble 0).
pub(super) const FACE: u8 = 1;
/// The same for the card's face 1; its face 2 is the next.
pub(super) const OTHER: u8 = 7;
/// The face nibble of a face-down cast with retrace (CR 702.37c, 118.8), past those of the rules
/// (`top_permit::down`).
pub(super) const DOWN: u8 = 14;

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

/// The face and the mode [`RETRACE`] for the operand of such a cast: [`FACE`] is the printed face,
/// [`OTHER`] and one more the faces 1 and 2. Every other `(face, cast_as)` is unchanged.
pub(in crate::control::cast) const fn named(face: u8, cast_as: u8) -> (u8, u8) {
    match face {
        FACE if cast_as == YARD => (0, RETRACE),
        7 | 8 if cast_as == YARD => (face - OTHER + 1, RETRACE),
        _ => (face, cast_as),
    }
}

/// [`named`] for the cast that begins, with what its frame says of it ([`price::RETRACED`]): a half, an
/// inset or a prototyped card has its own cast-as mode on the stack (CR 709.3, 716.3, 719.3).
pub(in crate::control::cast) fn begin<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    (slot, face, cast_as): (u16, u8, u8),
) -> (u8, u8, u16) {
    if (face, cast_as) == (DOWN, cast_as::FACE_DOWN) {
        return (0, cast_as, price::RETRACED);
    }
    let (face, as_) = named(face, cast_as);
    if as_ != RETRACE {
        return (face, as_, price::OWN);
    }
    let card = g.regions().slots.get(usize::from(slot)).map(|s| s.card);
    let own = card
        .filter(|_| face != 0)
        .and_then(|c| (0..3).find_map(|i| option(prog, (c, true), i).filter(|&(f, _)| f == face)))
        .map(|(_, own)| own)
        .filter(|&own| own != cast_as::NORMAL);
    (face, own.unwrap_or(RETRACE), price::RETRACED)
}

/// The mandatory discard-a-land leg of the cast in the frame at `at` when it is a retrace cast.
pub(in crate::control::cast) fn leg<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Option<Leg> {
    price::retraced(cx, at).then(land_leg)
}
