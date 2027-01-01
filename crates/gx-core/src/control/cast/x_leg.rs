//! `gx-core::control::cast::x_leg`: a spell's additional cost that pays an X
//! no mana symbol shows: "pay X life", "discard X cards", "exile X cards from
//! your graveyard" (CR 107.3a, 601.2b, 119.4, 701.9a, 406.2).
//!
//! The face's `ADDITIONAL` casting record holds a [`spell_legs::LIFE_X`],
//! [`spell_legs::DISCARD_X`] or [`spell_legs::EXILE_GY_X`] leg. X is announced
//! with the other choices at stage `ANNOUNCE` (CR 601.2b), from 0 up to what
//! the caster can pay ([`most`]: the life they can lose, the cards in their
//! hand that pass the filter, the cards in their graveyard that do); a face
//! with an `{X}` of its own shares that one X, which the mana and the leg both
//! bound. The mana total counts only the `{X}` symbols, and the X of a [`spell_legs::HELPED_X`] leg ("waterbend
//! {X}", CR 701.67a), which is mana that permanents may pay ([`mana`]). Stage `COSTS` reads the
//! leg as the plain leg of the announced X ([`resolve`]), so the payment is the
//! one every life, discard or exile cost shares.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::casting::flag;
use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, ViewId};
use gx_view::sba_cand::ty::CREATURE;

use super::FrameRef;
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
    prog.casting(card, face).iter().any(|c| {
        c.flags & flag::ADDITIONAL != 0
            && (spell_legs::pays_x(c.alt.kind) || c.alt.filter.reads_x())
    })
}

/// [`announces`] when `alt` says whether the cast took the face's alternative
/// cost (CR 107.3a, 118.9, 601.2b).
pub(super) fn announces_for<G: EmitStore>(
    g: &mut G,
    prog: &dyn Program,
    slot: u16,
    alt: bool,
) -> bool {
    announces(g, prog, slot)
        || (alt && super::candidates::feasible::x::alt_leg(g, prog, slot).is_some())
}

/// [`announces_for`] reading `flag::ALT` from cast frame `f`.
pub(super) fn announces_frame<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    slot: u16,
) -> bool {
    let alt = cx.read(f.at as usize + super::FLAGS, 1) as u8 & super::flag::ALT != 0;
    announces_for(cx.g, cx.env.derive.prog, slot, alt)
}

/// Whether the additional cost of the spell in `slot` takes X life or X objects (CR 107.3a).
pub(super) fn takes<G: EmitStore>(g: &mut G, prog: &dyn Program, slot: u16) -> bool {
    leg_of(g, prog, slot).is_some()
}

/// How many generic mana each X of the additional cost of the spell in `slot` is ([`spell_legs::HELPED_X`], CR
/// 107.3a, 701.67a). It is no `{X}` of the mana cost: a cast without paying that cost pays it (CR 118.9d), and the
/// mana value has none of it (CR 202.3e).
pub(super) fn mana<G: EmitStore>(g: &mut G, prog: &dyn Program, slot: u16) -> u8 {
    let l = leg_of(g, prog, slot).filter(|l| l.kind == spell_legs::HELPED_X);
    // Engine point (CR 107.3a, 701.67a): wrong, nothing is paid for that X.
    if gx_state::mutant::on("helped-x-of-a-spell-costs-nothing") {
        return 0;
    }
    l.map_or(0, |l| l.n as u8)
}

/// The X leg of the spell in `slot`.
fn leg_of<G: EmitStore>(g: &mut G, prog: &dyn Program, slot: u16) -> Option<Leg> {
    let s = g
        .regions()
        .slots
        .get(usize::from(slot))
        .map(|s| (s.card, s.face))?;
    prog.casting(s.0, s.1)
        .iter()
        .find(|c| c.flags & flag::ADDITIONAL != 0 && spell_legs::pays_x(c.alt.kind))
        .map(|c| c.alt)
}

/// The most `seat` can pay as the X of the spell `o`: life (CR 119.4, 119.8),
/// its life total, or 0 when it cannot lose life; cards (CR 701.9a, 406.2), the
/// ones in its hand or graveyard that pass the leg's filter, the spell itself
/// never one (it is on the stack, CR 601.2a).
pub(super) fn most<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
) -> u16 {
    let prog = cx.env.derive.prog;
    let l = leg_of(cx.g, prog, o.slot);
    // Mana bounds it, and what helps to pay that.
    if l.is_some_and(|l| l.kind == spell_legs::HELPED_X) {
        return u16::MAX - 2;
    }
    if l.is_some_and(|l| l.kind == spell_legs::BLIGHT_X) {
        return toughest(cx, seat);
    }
    if let Some(l) = l.filter(|l| l.kind != spell_legs::LIFE_X) {
        return cards(cx, o, seat, l);
    }
    // CR 107.3a: a leg that compares with X names no amount: the objects bound it.
    if super::candidates::feasible::x::leg(cx.g, prog, o.slot).is_some() {
        return u16::from(u8::MAX);
    }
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

/// The X of window `w` (64 values) that `seat` can pay with the X leg of the spell in
/// `slot` ([`most`]); all of them for a spell without one.
pub(super) fn window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, seat): (u16, u8),
    w: u16,
) -> u64 {
    if leg_of(cx.g, cx.env.derive.prog, slot).is_none() {
        return !0;
    }
    let incarnation = match cx.g.regions().slots.get(usize::from(slot)) {
        Some(s) => s.incarnation,
        None => return 0,
    };
    let hi = most(cx, ObjRef { slot, incarnation }, seat);
    match (hi + 1).saturating_sub(w * 64) {
        n @ 0..64 => (1 << n) - 1,
        _ => !0,
    }
}

/// `l` as it is paid for the least X: a blight takes a creature for 0 too (CR 701.68a, 701.68b); any other part
/// is returned as it is.
#[inline(always)]
pub(super) fn least(mut l: Leg) -> Leg {
    if l.kind == spell_legs::BLIGHT_X {
        (l.kind, l.n) = (spell_legs::BLIGHT, 1);
    }
    l
}

/// The greatest toughness among creatures `seat` controls, 0 for none: the most that the X of a
/// [`spell_legs::BLIGHT_X`] leg can be (CR 601.2b).
fn toughest<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> u16 {
    // Engine point (CR 601.2b): wrong, X is as large as the mana lets it be.
    if gx_state::mutant::on("x-blight-unbounded") {
        return u16::from(u8::MAX);
    }
    if cx.pull(ViewId::Chars).is_err() {
        return 0;
    }
    let v = cx.d.view();
    let r = cx.g.regions_ref();
    let field = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
    let of = |&si: &u16| {
        let there = r.slots.get(usize::from(si))?.status & zone::status::PHASED_OUT == 0;
        let e = chars::get(&v, usize::from(si))?;
        let creature = chars::types(&e) & CREATURE != 0;
        (there && creature && e.controller() == seat).then_some(e.toughness)
    };
    let most = field.iter().filter_map(of).max().unwrap_or(0);
    u16::try_from(most).unwrap_or(0).min(u16::from(u8::MAX))
}

/// The cards `seat` can pay for the X leg `l` (a discard or a graveyard exile).
fn cards<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
    l: Leg,
) -> u16 {
    let kind = match l.kind {
        spell_legs::DISCARD_X => leg::DISCARD,
        spell_legs::SACRIFICE_X => leg::SACRIFICE,
        _ => spell_legs::EXILE_FROM_GRAVEYARD,
    };
    // `n` of `u16::MAX` leaves the count unbounded by the leg's own size.
    let l = Leg {
        kind,
        n: u16::MAX,
        ..l
    };
    let have = super::costs::count(cx, o, seat, &l).unwrap_or(0);
    // The wrong engines (scoped points `XDiscardUnbounded`, `XExileUnbounded`)
    // let X pass the cards by one.
    let over = if kind == leg::DISCARD {
        gx_state::mutant::on("x-discard-unbounded")
    } else if kind == leg::SACRIFICE {
        gx_state::mutant::on("x-sacrifice-unbounded")
    } else {
        gx_state::mutant::on("x-exile-unbounded")
    };
    have.saturating_add(u16::from(over))
}

/// `l` as it is paid: an X leg becomes the plain leg of the frame's announced X
/// (CR 107.3a): [`leg::LIFE`], [`leg::DISCARD`] or
/// [`spell_legs::EXILE_FROM_GRAVEYARD`]; any other leg is returned as it is.
pub(super) fn resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    l: Leg,
) -> Leg {
    let kind = match l.kind {
        spell_legs::LIFE_X => leg::LIFE,
        spell_legs::DISCARD_X => leg::DISCARD,
        spell_legs::SACRIFICE_X => leg::SACRIFICE,
        spell_legs::EXILE_GY_X => spell_legs::EXILE_FROM_GRAVEYARD,
        spell_legs::HELPED_X => spell_legs::HELPED,
        spell_legs::BLIGHT_X => spell_legs::BLIGHT,
        _ => return l,
    };
    let x = cx.x_of(f);
    // The wrong engine (scoped point `XLifePaysNothing`) pays no life.
    let n = if l.kind == spell_legs::LIFE_X && gx_state::mutant::on("x-life-pays-nothing") {
        0
    } else {
        x
    };
    Leg { kind, n, ..l }
}
