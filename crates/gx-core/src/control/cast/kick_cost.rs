//! `gx-core::control::cast::kick_cost`: a kicker whose cost sacrifices
//! permanents (CR 702.33a, 118.3, 601.2h).
//!
//! The kicker's record holds the sacrifice (or, for conspire, the tap of
//! untapped creatures, [`leg::TAP_UNTAPPED`], paid before the mana window) as
//! its `alt` leg ([`leg::SACRIFICE`]), beside the mana in `pips`. The kick is offered only
//! while the caster controls enough permanents that pass the leg's filter
//! ([`payable`], CR 601.2b: a cost that cannot be paid cannot be chosen); once
//! the kick is chosen, stage `COSTS` pays the sacrifice ([`leg`] routes it
//! there from `TOTAL`, `costs` pays it).
//!
//! Cost: a face with no kicker record never reaches this module (`kick`'s
//! `has_kicker` is false first); a mana-only kicker pays one compare in
//! [`payable`], and a cast with no kick bit set pays the `addl == 0` test in
//! `total`.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::casting::{self, Casting};
use gx_prog::spell::{Leg, leg};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Program;

use super::super::{Ctx, GameStore, StepError};
use super::{costs, kick};

/// The sacrifice leg of a kicker chosen in `addl` (CR 702.33a), if the face
/// has one.
pub(super) fn leg<G: EmitStore>(
    g: &mut G,
    prog: &dyn Program,
    slot: u16,
    addl: u16,
) -> Option<Leg> {
    (0..2).find_map(|i| {
        let r = kick::at(g, prog, slot, i)?;
        (addl & casting::kick::bit(i) != 0
            && matches!(r.alt.kind, leg::SACRIFICE | leg::TAP_UNTAPPED))
        .then_some(r.alt)
    })
}

/// Whether `seat` can pay the non-mana part of kicker `rec` for the spell `o`
/// (CR 601.2b, 118.3): it controls at least as many permanents passing the
/// sacrifice leg's filter as the leg asks. A kicker with no such leg is
/// payable here (its mana is `Pay`'s).
pub(super) fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    o: ObjRef,
    rec: &Casting,
) -> Result<bool, StepError> {
    if !matches!(rec.alt.kind, leg::SACRIFICE | leg::TAP_UNTAPPED)
        || gx_state::mutant::on("kick-sacrifice-unchecked")
    {
        return Ok(true);
    }
    let c = costs::count(cx, o, seat, &rec.alt)?;
    Ok(c >= rec.alt.n)
}
