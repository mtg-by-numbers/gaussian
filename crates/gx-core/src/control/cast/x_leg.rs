//! `gx-core::control::cast::x_leg`: a spell's additional cost that pays an X
//! no mana symbol shows, "pay X life" (CR 107.3a, 601.2b, 119.4).
//!
//! The face's `ADDITIONAL` casting record holds a [`spell_legs::LIFE_X`] leg.
//! X is announced with the other choices at stage `ANNOUNCE` (CR 601.2b), from
//! 0 up to the life the caster can lose ([`most`]); a face with an `{X}` of its
//! own shares that one X, which the mana and the life both bound. The mana
//! total counts only the `{X}` symbols. Stage `COSTS` reads the leg as a plain
//! [`leg::LIFE`] of the announced X ([`resolve`]), so the payment is the one
//! every life cost shares.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::casting::flag;
use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Program;

use super::{FrameRef, X_AT};
use crate::control::{Ctx, GameStore};

/// Whether the spell in `slot` pays an X in its additional cost.
pub(super) fn announces<G: EmitStore>(g: &mut G, prog: &dyn Program, slot: u16) -> bool {
    let Some((card, face)) = g
        .regions()
        .slots
        .get(usize::from(slot))
        .map(|s| (s.card, s.face))
    else {
        return false;
    };
    prog.casting(card, face)
        .iter()
        .any(|c| c.flags & flag::ADDITIONAL != 0 && c.alt.kind == spell_legs::LIFE_X)
}

/// The most life `seat` can pay as X (CR 119.4, 119.8): its life total, or 0
/// when it cannot lose life.
pub(super) fn most<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> u16 {
    let cap = i32::from(u16::MAX - 2);
    let have =
        cx.g.regions()
            .seats
            .get(usize::from(seat))
            .map_or(0, |s| s.life)
            .clamp(0, cap);
    if have > 0 && !super::super::pay::can_pay_life(cx, seat, have) {
        // A prohibition is checked at the whole amount: pay nothing then.
        return 0;
    }
    // The wrong engine (scoped point `XLifeUnbounded`) lets X pass the life by one.
    let over = i32::from(gx_state::mutant::on("x-life-unbounded"));
    (have + over).min(cap) as u16
}

/// `l` as it is paid: a [`spell_legs::LIFE_X`] becomes a [`leg::LIFE`] of the
/// frame's announced X (CR 107.3a); any other leg is returned as it is.
pub(super) fn resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    l: Leg,
) -> Leg {
    if l.kind != spell_legs::LIFE_X {
        return l;
    }
    let x = cx.read(f.at as usize + X_AT, 2) as u16;
    // The wrong engine (scoped point `XLifePaysNothing`) pays no life.
    let n = if gx_state::mutant::on("x-life-pays-nothing") {
        0
    } else {
        x
    };
    Leg {
        kind: leg::LIFE,
        n,
        ..l
    }
}
