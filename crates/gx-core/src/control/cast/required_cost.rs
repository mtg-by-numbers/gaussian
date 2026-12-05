//! `gx-core::control::cast::required_cost`: a required additional cost with a
//! discard or a sacrifice (CR 601.2b, 601.2h, 118.8, 118.3), or paid one way
//! of two (CR 601.2b, 118.8).
//!
//! The face's `ADDITIONAL` casting record holds the part as its `alt` leg
//! ([`gx_prog::spell::leg::DISCARD`] or `SACRIFICE`) beside the mana part in
//! `pips`, which `Spell.additional` already adds to the total. Stage `COSTS`
//! pays the leg (`cast::costs`: one `Choose` per card or permanent, answered
//! by its move at once); [`refuses`] keeps a spell whose caster cannot pay it
//! out of the listing (CR 601.2b: a cost that cannot be paid cannot be
//! chosen), the spell itself never counting as a card to discard. The answer
//! is not memoised in the listing: a copy's own hand differs.
//!
//! **A choice** ([`flag::CHOICE`], "sacrifice a creature or pay {3}{B}"): the
//! caster announces which way it pays (CR 601.2b) at stage `ANNOUNCE`, after
//! the alternative-cost question and before kickers ([`announce`], [`list`],
//! [`answer`]): `CHOOSE 0` the record's sacrifice leg, `CHOOSE 1` its mana.
//! Only a way the caster can pay is offered; with one, it is taken without a
//! question. The answer is two bits of the frame's `addl` word past the kick
//! flags ([`ASKED`], [`MANA`]): stage `TOTAL` adds the pips for the mana
//! ([`pips`]), stage `COSTS` pays the leg for the sacrifice ([`of_slot`]). The
//! listing ([`listed`]) offers the card when the sacrifice can be paid, else
//! prices it with the mana added.
//!
//! Cost: a program with no casting record never reaches this module; a face
//! with none pays one record scan.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::casting::{Casting, flag};
use gx_prog::spell::{Leg, Pips, Spell};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Program;

use super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::{ADDL_AT, abandon, ask, costs, kick};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// A bit of the frame's `addl` word past the kick flags (`kick::MASK`): the
/// cost choice was answered (CR 601.2b, 118.8).
pub(super) const ASKED: u16 = 1 << 14;
/// With [`ASKED`]: the caster pays the choice's mana, not its leg.
pub(super) const MANA: u16 = 1 << 15;

/// The leg of the required additional cost of face `face` of `card`, if any:
/// a choice's only when `addl` took its sacrifice.
fn of_face(prog: &dyn Program, card: u16, face: u8, addl: u16) -> Option<Leg> {
    let sac = addl & (ASKED | MANA) == ASKED;
    prog.casting(card, face)
        .iter()
        .find(|c| (c.flags & flag::ADDITIONAL != 0 || (sac && c.choice())) && c.alt.kind != 0)
        .map(|c| c.alt)
}

/// The leg of the required additional cost of the spell in `slot` (CR 601.2h),
/// which stage `COSTS` pays, for the frame's `addl` word.
pub(super) fn of_slot<G: EmitStore>(
    g: &mut G,
    prog: &dyn Program,
    slot: u16,
    addl: u16,
) -> Option<Leg> {
    let (card, face) = card_of(g, slot)?;
    of_face(prog, card, face, addl)
}

fn card_of<G: EmitStore>(g: &mut G, slot: u16) -> Option<(u16, u8)> {
    g.regions()
        .slots
        .get(usize::from(slot))
        .map(|s| (s.card, s.face))
}

/// The cost-choice record of the spell in `slot`, if any.
fn choice_of<G: EmitStore>(g: &mut G, prog: &dyn Program, slot: u16) -> Option<Casting> {
    let (card, face) = card_of(g, slot)?;
    prog.casting(card, face)
        .iter()
        .find(|c| c.choice())
        .copied()
}

/// The mana the cost choice in `addl` adds to the total of the spell in
/// `slot` (CR 601.2f, 118.8): the record's pips when the mana was chosen.
pub(super) fn pips<G: EmitStore>(g: &mut G, prog: &dyn Program, slot: u16, addl: u16) -> Pips {
    if addl & MANA == 0 || gx_state::mutant::on("cost-choice-mana-unpaid") {
        return [0; 8];
    }
    choice_of(g, prog, slot).map_or([0; 8], |c| c.pips)
}

/// Whether `seat` can pay each way of the cost choice `c` of spell `o`: its
/// sacrifice leg, and its mana on top of the total (CR 601.2b, 118.3).
fn options<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, seat): (ObjRef, u8),
    spell: &Spell<'_>,
    c: &Casting,
) -> Result<(bool, bool), StepError> {
    let sac = costs::count(cx, o, seat, &c.alt)? >= c.alt.n;
    let mana = kick::Pay::build(cx, f, seat, spell, o)?.is_some_and(|p| p.pays_extra(c.pips));
    Ok((sac, mana))
}

/// The cost choice of spell `o` still to be answered in frame `f`.
fn pending<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Option<Casting> {
    if !cx.env.has_casting || cx.read(f.at as usize + ADDL_AT, 2) as u16 & ASKED != 0 {
        return None;
    }
    choice_of(cx.g, cx.env.derive.prog, o.slot)
}

/// Whether the cast of `o` in frame `f` has a cost choice to announce.
pub(super) fn wants<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> bool {
    pending(cx, f, o).is_some()
}

/// Stage `ANNOUNCE`'s cost choice (CR 601.2b, 118.8): asks it when both ways
/// can be paid, takes the one that can without a question, and abandons the
/// cast when neither can (CR 118.6).
pub(super) fn announce<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, seat): (ObjRef, u8),
    spell: &Spell<'_>,
) -> Result<Option<Flow>, StepError> {
    let Some(c) = pending(cx, f, o) else {
        return Ok(None);
    };
    let bits = match options(cx, f, (o, seat), spell, &c)? {
        (true, true) => return Ok(Some(ask(seat))),
        (true, false) => ASKED,
        (false, true) => ASKED | MANA,
        (false, false) => return abandon(cx, f).map(Some),
    };
    let addl = cx.read(f.at as usize + ADDL_AT, 2) as u16;
    cx.set(f.at as usize + ADDL_AT, 2, u64::from(addl | bits))?;
    Ok(None)
}

/// Lists the ways to pay a pending cost choice: `CHOOSE 0` the sacrifice,
/// `CHOOSE 1` the mana. `false` when none is pending.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, seat): (ObjRef, u8),
    spell: &Spell<'_>,
    sink: &mut Sink,
) -> Result<bool, StepError> {
    let Some(c) = pending(cx, f, o) else {
        return Ok(false);
    };
    let (sac, mana) = options(cx, f, (o, seat), spell, &c)?;
    let _ =
        (!sac || sink.push(code(class::CHOOSE, 0))) && (!mana || sink.push(code(class::CHOOSE, 1)));
    Ok(true)
}

/// Answers a pending cost choice (CR 601.2b): 0 the sacrifice, 1 the mana,
/// each only when it can be paid. `false` when none is pending.
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, seat): (ObjRef, u8),
    spell: &Spell<'_>,
    action: u32,
) -> Result<bool, StepError> {
    let Some(c) = pending(cx, f, o) else {
        return Ok(false);
    };
    let (sac, mana) = options(cx, f, (o, seat), spell, &c)?;
    let bits = match (class_of(action) == class::CHOOSE, arg_of(action)) {
        (true, 0) if sac => ASKED,
        (true, 1) if mana => ASKED | MANA,
        _ => return Err(StepError::OutOfRange),
    };
    let addl = cx.read(f.at as usize + ADDL_AT, 2) as u16;
    cx.set(f.at as usize + ADDL_AT, 2, u64::from(addl | bits))?;
    Ok(true)
}

/// The listing's required additional cost for the card in `slot` cast as
/// `face` (CR 601.2b, 118.3, 118.8): `false` when `seat` cannot pay it; for a
/// cost choice whose sacrifice it cannot pay, `own` takes `spell` with the
/// choice's mana added, the cast's only way.
pub(super) fn listed<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, face): (u8, u16, u8),
    spell: &Spell<'p>,
    own: &mut Option<Spell<'p>>,
) -> Result<bool, StepError> {
    let Some((card, _)) = card_of(cx.g, slot) else {
        return Ok(true);
    };
    if refuses(cx, seat, slot, (card, face))? {
        return Ok(false);
    }
    let Some(c) = cx
        .env
        .derive
        .prog
        .casting(card, face)
        .iter()
        .find(|c| c.choice())
        .copied()
    else {
        return Ok(true);
    };
    let o = slot_obj(cx, slot);
    if costs::count(cx, o, seat, &c.alt)? < c.alt.n {
        let mut s = *spell;
        for (a, p) in s.additional.iter_mut().zip(c.pips) {
            *a = a.saturating_add(p);
        }
        *own = Some(s);
    }
    Ok(true)
}

fn slot_obj<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> ObjRef {
    let incarnation =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map_or(0, |s| s.incarnation);
    ObjRef { slot, incarnation }
}

/// Whether the card in `slot`, listed for `seat`, has a required additional cost
/// the seat cannot pay: fewer cards in its hand (the spell excepted) or
/// permanents it controls than the leg asks (CR 601.2b, 118.3).
fn refuses<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (card, face): (u16, u8),
) -> Result<bool, StepError> {
    let Some(l) = of_face(cx.env.derive.prog, card, face, 0) else {
        return Ok(false);
    };
    if gx_state::mutant::on("additional-cost-unchecked") {
        return Ok(false);
    }
    let o = slot_obj(cx, slot);
    Ok(costs::count(cx, o, seat, &l)? < l.n)
}

/// The card or permanent the caster picked for the leg, or under the
/// `additional-cost-wrong-card` engine point the first candidate instead
/// (CR 601.2h: the caster chooses what pays the cost).
pub(super) fn first_instead<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
    l: &Leg,
    picked: (u16, ObjRef),
) -> Result<(u16, ObjRef), StepError> {
    if !gx_state::mutant::on("additional-cost-wrong-card") {
        return Ok(picked);
    }
    let mut first = picked;
    let mut found = false;
    costs::each(cx, o, seat, l, |c| {
        if !found {
            first = (c.slot, c);
            found = true;
        }
        !found
    })?;
    Ok(first)
}
