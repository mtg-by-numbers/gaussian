//! `gx-core::control::cast::question`: a cast's own cost and what helps to pay it, read into a
//! question for the payment judge (CR 601.2b, 601.2h, 118.8, 702.51a, 702.66a).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::part::{Does, Takes};
use gx_prog::spell::{Leg, Pips, leg};
use gx_prog::spell_legs;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};

mod listed;
mod modes;
pub(in crate::control) use listed::{beside, listed, prices, spell};
pub(in crate::control) use modes::{alternative, named, other, symbols};

use super::super::question::{Asked, Skip, Without, how, keyed, measures, mixed, passive};
use super::super::resolve::splice;
use super::super::{Ctx, FrameRef, GameStore, commander};
use super::{convoke, costs, flex};
use crate::judge::{How, Take, Use, Yield};

/// Whether `seat` casts the card in `slot` from its hand, from its graveyard, or as its commander from the
/// command zone: where the card is, or was before it went on the stack ([`Asked::from`], CR 601.2a, 903.8).
fn cast_from<G: GameStore>(g: &mut G, seat: u8, slot: u16, a: &Asked) -> (bool, bool, bool) {
    let command = commander::from_command(g, seat, slot);
    let (r, n) = (g.regions(), usize::from(seat));
    let here = r.slots.get(usize::from(slot)).map(|s| s.zone);
    let from = a.from.or(here);
    let was = a.from == Some(zone::command(r.n));
    (
        from == Some(zone::hand(n)),
        from == Some(zone::graveyard(n)),
        command || was,
    )
}

/// Engine point (CR 601.2a, 601.2g, wrong): a card that is cast from elsewhere than a hand is asked about only for a cost
/// that a permission or an effect names.
fn elsewhere_unasked() -> bool {
    gx_state::mutant::on("cast-from-elsewhere-unasked")
}

/// The cast in frame `f`, at its mana window: what its cost still takes, and what still helps.
pub(in crate::control) fn window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    f: FrameRef,
    a: &mut Asked,
) -> Result<(), Skip> {
    let o = super::obj(cx, f);
    if a.without == Without::Nothing && splice::count(cx.g, o) != 0 {
        return Err(Skip::Spliced);
    }
    // CR 107.4f, 119.4: the life for its symbols is paid last, so no mana ability takes it. Engine
    // point (wrong): it is there for one.
    if !gx_state::mutant::on("judge-symbol-life-forgotten") {
        a.owes_life(flex::owed_life(cx, f));
    }
    for l in costs::own_legs(cx, f, o).iter().flatten() {
        own(cx, seat, o, l, a)?;
    }
    match convoke::tap_pay_face(cx, f)? {
        Some(tp) => help(cx, seat, (o.slot, tp), a),
        None => Ok(()),
    }
}

/// The cast in frame `f` as it is announced, at the total `total`: its own cost as the frame has it
/// (CR 601.2b, 601.2f).
pub(in crate::control) fn announced<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, seat): (FrameRef, u8),
    (total, admit): (Pips, u128),
    a: &mut Asked,
) -> Result<(), Skip> {
    let o = super::obj(cx, f);
    if !flex::slice(cx, f, o).is_empty() {
        return Err(Skip::Hybrid);
    }
    a.set_total(total, admit);
    window(cx, seat, f, a)
}

/// Whether `l` shows what the caster picks, or puts counters on it: it stays where it is, tapped or not (CR
/// 701.4a, 701.68a).
fn stays(l: &Leg) -> bool {
    let p = l.part();
    p.picked() && matches!(p.does, Does::Show | Does::Put)
}

/// What fits part `l` of the cost of `o`, as objects of the question.
fn fitting<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    o: ObjRef,
    l: &Leg,
    a: &mut Asked,
) -> Result<u32, Skip> {
    let (mut from, mut room) = (0u32, Ok(()));
    costs::each(cx, o, seat, l, |c| {
        match a.obj(c.slot) {
            Ok(i) => from |= 1 << i,
            Err(e) => room = Err(e),
        }
        room.is_ok()
    })?;
    room.map(|()| from)
}

/// What the part `l` of the cast's own cost takes.
fn own<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    o: ObjRef,
    l: &Leg,
    a: &mut Asked,
) -> Result<(), Skip> {
    if l.kind == leg::LIFE {
        a.owes_life(l.n);
        return Ok(());
    }
    if l.part().does == Does::Energy && a.packed {
        a.energy = a.energy.saturating_add(l.n);
        return Ok(());
    }
    if passive(l) || a.without == Without::Others {
        return Ok(());
    }
    if l.part().takes == Takes::Sum && (a.packed || a.without != Without::Unknown) {
        let fits = costs::fitting(cx, (o, seat), l)?;
        return a.add_sum(cx, (o.slot, l), &fits);
    }
    if a.packed && stays(l) {
        // One such part has room.
        if a.near.is_some() {
            return Err(Skip::Leg(l.kind));
        }
        let from = fitting(cx, seat, o, l, a)?;
        a.measured |= measures(l);
        a.keyed |= keyed(l);
        a.near = Some((from, u8::try_from(l.picks()).map_err(|_| Skip::Room)?));
        return Ok(());
    }
    let how = match how(l.kind) {
        // What a cost paid from two zones does to the permanent (CR 701.61a).
        None => match mixed::field(l.kind) {
            None if a.without == Without::Unknown => return Ok(()),
            how => how.ok_or(Skip::Leg(l.kind))?,
        },
        Some(how) => how,
    };
    let from = fitting(cx, seat, o, l, a)?;
    let n = u8::try_from(l.n).map_err(|_| Skip::Room)?;
    if how == How::Yard {
        a.picks(&l.filter, true);
    }
    a.measured |= measures(l);
    a.keyed |= keyed(l);
    let t = Take { from, n, how };
    if mixed::field(l.kind).is_none() {
        return a.add_own(t);
    }
    let yard = zone::graveyard(usize::from(seat));
    let slots = cx.g.regions().slots;
    let there = |s: u16| slots.get(usize::from(s)).is_some_and(|s| s.zone == yard);
    a.add_mixed(l.kind, t, a.bits(there))
}

/// The permanents that help to pay for `tp` with a tap, and the cards delve exiles (CR 701.67a, 702.51a,
/// 702.66a, 702.126a), never the card in `slot` itself.
pub(in crate::control) fn help<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, tp): (u16, convoke::TapPay),
    a: &mut Asked,
) -> Result<(), Skip> {
    // CR 701.67b: the search alone holds that some pay only a part of the generic mana.
    if tp.most() != 0 {
        if !a.packed && tp.capped(a.generic()) {
            return Err(Skip::Leg(spell_legs::HELPED));
        }
        a.capped.1 = tp.most();
    }
    let mut room = Ok(());
    convoke::each_help(cx, tp, seat, |s, pips, limited| {
        let add = match pips & 0x3f {
            0 => Yield {
                generic: 1,
                ..Yield::default()
            },
            mask => Yield {
                key: unit::key(0, 0, if pips >> 7 != 0 { unit::GENERIC } else { 0 }),
                mask,
                n: 1,
                ..Yield::default()
            },
        };
        let one = a.obj(s).and_then(|obj| {
            a.capped.0 |= u32::from(limited) << obj;
            a.add_use(Use {
                obj,
                tag: crate::judge::MANY,
                tap: true,
                late: true,
                most: 1,
                add,
                ..Use::default()
            })
        });
        room = room.and(one);
    })?;
    room?;
    if !tp.delves(cx.env.derive.prog) {
        return Ok(());
    }
    a.has_delve();
    for s in 0..cx.g.regions().slots.len() as u16 {
        let r = cx.g.regions();
        let there = r.slots.get(usize::from(s)).is_some_and(|c| {
            c.zone == zone::graveyard(usize::from(seat))
                && c.status & (status::TOKEN | status::COPY) == 0
        });
        if there && s != slot {
            a.delves(s)?;
        }
    }
    Ok(())
}
