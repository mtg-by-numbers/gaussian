//! `gx-core::control::activate::costs::power_x`: the sacrificed permanent's
//! power as the ability's X (`leg::SACRIFICE_OTHER_POWER`, CR 602.2b,
//! 400.7j), or its toughness or mana value (the other recording legs,
//! [`records`]).
//!
//! The cost moved the object, so the effect may find what the cost moved
//! (CR 400.7j), and the quantity it names is the power the object had as it
//! was sacrificed: layer 7's power, counters and pumps included (CR 608.2h,
//! 613.4c), and below 0 when that is (CR 107.1b: a comparison uses it as it is, an effect that does
//! something so many times takes it as 0).
//!
//! It is written onto the activation's own stack object as its announced X,
//! the `cast_x` the `StackWord` pool `stack_word::X` writes (CR 107.3a),
//! which `resolve` reads into `ctx.x`, exactly as a cast spell's
//! announcement is. A mana ability never becomes a stack object (CR 605.3b),
//! so it has none to write: the X goes on the activation frame's cost plan
//! `x` instead, 0 for a number below it since the mana added is so many (CR 107.1b), which the
//! frame's effect reads into `ctx.x` (CR 107.3a). The
//! stack-object write is a cost event like the move after it, so it is under
//! the activation's undo mark: a rolled-back activation leaves no X behind.
//! The frame write needs no undo record: a rolled-back activation pops the
//! frame that holds it.
//!
//! A discarded or exiled card, or a tapped creature, is read the same way
//! through a [`RECORD_PAID`] leg that names the paying leg's kind
//! ([`record_paid`]): the number is the object's as it is paid (CR 400.7j,
//! 602.2b).
//!
//! A tapped creature is not moved by its cost, so the leg with the
//! `OBJECT` flag writes the creature itself ([`write_object`]) and the effect
//! reads its power as the ability resolves; the leg also writes the power as
//! X, which stands if the creature has left (CR 608.2h).
//!
//! With the number or the object goes which object it was
//! ([`paid_object::write`]), but not with the attack target of a returned
//! attacker: that text names the player, not the attacker (CR 508.5, 609.7a).
//!
//! Cost: only an ability that carries the leg reaches this module.

use gx_prog::part::{self, flag};
use gx_prog::spell::{Ability, Leg};
use gx_prog::spell_legs::RECORD_PAID;
use gx_state::event::Event;
use gx_state::event::EventKind as K;
use gx_state::event::emit::stack_word;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::ViewId;

use super::super::super::cast::{cost_link, paid_cost, paid_object};
use super::super::super::{Ctx, FrameRef, GameStore, StepError};
use super::super::{X_AT, targets};

/// The number a recording leg of kind `k` writes as X, as a
/// `gx_prog::filter::prop` code; `None` for a leg that records nothing.
fn records(k: u8) -> Option<u8> {
    use gx_prog::filter::prop;
    let p = part::of(k);
    [
        (flag::POWER, prop::POWER),
        (flag::TOUGHNESS, prop::TOUGHNESS),
        (flag::MANA_VALUE, prop::MANA_VALUE),
    ]
    .into_iter()
    .find_map(|(f, n)| p.has(f).then_some(n))
}

/// Writes the power (or the toughness or mana value a leg of kind `k`
/// records, [`records`]) of the object in slot `si`, as it is sacrificed, as
/// the ability's X (CR 400.7j, 107.3a) — onto its stack object, or onto the
/// frame for a mana ability, which has none (CR 605.3b).
pub(super) fn record<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    si: usize,
    k: u8,
) -> Result<(), StepError> {
    use gx_prog::filter::prop;
    let p = match records(k) {
        Some(prop::MANA_VALUE)
            if part::of(k).has(flag::OTHER)
                && gx_state::mutant::on("sacrifice-other-mv-records-power") =>
        {
            prop::POWER
        }
        Some(p) => p,
        None => prop::POWER,
    };
    write(cx, f, si, p)
}

/// Writes the number the [`RECORD_PAID`] leg of `ab` names for the leg `l`
/// being paid with the object in `si`, if there is one (CR 400.7j): read
/// before the object is paid, so a discarded card's value is as it was in
/// hand.
pub(super) fn record_paid<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    l: &Leg,
    si: usize,
) -> Result<(), StepError> {
    if gx_state::mutant::on("record-paid-dropped") {
        return Ok(());
    }
    let Some(r) = ab
        .costs
        .iter()
        .find(|r| r.kind == RECORD_PAID && r.n >> 8 == u16::from(l.kind))
    else {
        return Ok(());
    };
    let p = (r.n & 0xFF) as u8;
    if p == gx_prog::spell_legs::BECAME {
        return Ok(());
    }
    if p == gx_prog::spell_legs::MATCHES {
        // The tests take X, so a number read beside them is the second one.
        let of = |r: &&Leg| {
            r.kind == RECORD_PAID
                && r.n >> 8 == u16::from(l.kind)
                && r.n & u16::from(gx_prog::spell_legs::SECOND) != 0
        };
        if let Some(r) = ab.costs.iter().find(of) {
            let p = (r.n & 0x7F) as u8;
            write_second(cx, f, si, (l.kind, p))?;
        }
        return write_tests(cx, f, ab, l, si);
    }
    if p == gx_prog::filter::prop::STATION_POWER {
        // The station number and the tapped creature: both stand if it has left (CR 608.2h).
        write(cx, f, si, p)?;
        return write_object(cx, f, si);
    }
    if p & gx_prog::spell_legs::OBJECT != 0 {
        // The number too: it stands if the creature has left (CR 608.2h).
        write(cx, f, si, p & !gx_prog::spell_legs::OBJECT)?;
        return write_object(cx, f, si);
    }
    if p == gx_prog::filter::prop::ATTACKED {
        return write_attacked(cx, f, si);
    }
    if p & gx_prog::spell_legs::SECOND != 0 {
        return write_second(cx, f, si, (l.kind, p & !gx_prog::spell_legs::SECOND));
    }
    write(cx, f, si, p)
}

/// Writes which of the tests named for the leg `l` the object in `si` passes
/// as it is paid, one bit for each [`RECORD_PAID`] leg with the code `MATCHES`,
/// the first the lowest (CR 400.7j, 608.2h).
fn write_tests<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    l: &Leg,
    si: usize,
) -> Result<(), StepError> {
    let want = u16::from(l.kind) << 8 | u16::from(gx_prog::spell_legs::MATCHES);
    let at = f.at as usize;
    let seat = cx.read(at + super::super::SEAT, 1) as u8;
    let src = gx_state::store::ObjRef::from_u32(cx.read(at + super::super::OBJ, 4) as u32);
    cx.pull(ViewId::Chars)?;
    let mut x = 0;
    let named = (ab.costs.iter()).filter(|r| r.kind == RECORD_PAID && r.n == want);
    let first = usize::from(gx_state::mutant::on("paid-tests-swapped"));
    for (bit, r) in named.enumerate() {
        // Wrong engine: the two tests answer for each other.
        let bit = bit ^ first;
        x |= (paid_cost::paid_matches(cx, src, seat, &r.filter, si) as u16) << (bit & 15);
    }
    // Wrong: the paid object passes no test.
    if gx_state::mutant::on("paid-tests-never-hold") {
        x = 0;
    }
    // Wrong: it passes every test.
    if gx_state::mutant::on("paid-tests-always-hold") {
        x = 3;
    }
    write_x(cx, f, si, x as i16)
}

/// Once leg `l` is paid: writes what the payment made of the object in `si`
/// for a [`RECORD_PAID`] leg that names it (`BECAME`, CR 400.7j, 608.2k). An
/// effect finds it only in a public zone, so any other leaves the word 0. The materials of a craft
/// ability are linked to what they craft (CR 702.167c).
pub(super) fn record_became<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    l: &Leg,
    si: usize,
) -> Result<(), StepError> {
    if gx_prog::spell_legs::crafts(l.kind) {
        let src = cx.read(usize::from(f.at) + super::super::OBJ, 4) as u32;
        cost_link::crafted(cx, src, si)?;
    }
    let want = u16::from(l.kind) << 8 | u16::from(gx_prog::spell_legs::BECAME);
    let named = ab
        .costs
        .iter()
        .any(|r| r.kind == RECORD_PAID && r.n == want);
    if !named {
        return Ok(());
    }
    let r = cx.g.regions();
    let public = r
        .slots
        .get(si)
        .is_some_and(|s| gx_state::zone::kind(s.zone, r.n).is_public());
    if public {
        write_object(cx, f, si)
    } else {
        Ok(())
    }
}

/// Writes the second number of the paid object in `si` (a `prop` code `p`) into
/// word 0 of the ability's stack-object choice run, as it is sacrificed; the
/// routine reads it as `ctx.event_a` (CR 400.7j, 602.2b, 107.1b). The same
/// word holds ninjutsu's defender, but an ability with a second number is
/// never one: the compiler refuses the pair, and an activation's other
/// writers of the run (modes, divided amounts) are not built for it.
fn write_second<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    si: usize,
    (kind, p): (u8, u8),
) -> Result<(), StepError> {
    let p = if gx_state::mutant::on("paid-second-number-is-the-first") {
        // Wrong: repeats the number X took.
        records(kind).unwrap_or(p)
    } else {
        p
    };
    let x = number(cx, si, swapped(p))?;
    let o = targets::stack_obj(cx, f);
    if o == gx_state::store::ObjRef::NONE {
        return Ok(());
    }
    let b = cx.batch()?;
    let ev = Event::new(K::StackWord, b)
        .with_a(o.to_u32())
        .with_b(i32::from(x).cast_unsigned())
        .with_c(stack_word::c(stack_word::CHOICES, 0, 1));
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// The characteristic `p` (a `prop` code) of the object in `si`, as it is
/// now, with its sign ([`paid_cost::number`]).
fn number<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
    p: u8,
) -> Result<i16, StepError> {
    // The cost stage pulled `chars` before the leg ran; a miss is no object,
    // which reads 0 (CR 208.5).
    cx.pull(ViewId::Chars)?;
    Ok(paid_cost::number(cx, si, p))
}

/// `p`, or the other of power and toughness under the wrong engine.
fn swapped(p: u8) -> u8 {
    if gx_state::mutant::on("paid-numbers-swapped") {
        other_of(p)
    } else {
        p
    }
}

/// The other of power and toughness (the mutant's swap).
fn other_of(p: u8) -> u8 {
    use gx_prog::filter::prop;
    match p {
        prop::TOUGHNESS => prop::POWER,
        prop::POWER => prop::TOUGHNESS,
        p => p,
    }
}

/// Writes the object in `si` itself, as it is paid, into word 0 of the
/// ability's stack-object choice run; the routine reads its power as the
/// ability resolves while it is on the battlefield (CR 608.2h), or holds it
/// ([`record_became`]).
fn write_object<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    si: usize,
) -> Result<(), StepError> {
    if gx_state::mutant::on("paid-object-unrecorded") {
        return Ok(());
    }
    let o = targets::stack_obj(cx, f);
    let Some(inc) = cx.g.regions().slots.get(si).map(|s| s.incarnation) else {
        return Ok(());
    };
    if o == gx_state::store::ObjRef::NONE {
        return Ok(());
    }
    let r = gx_state::store::ObjRef {
        slot: si as u16,
        incarnation: inc,
    };
    let b = cx.batch()?;
    let ev = Event::new(K::StackWord, b)
        .with_a(o.to_u32())
        .with_b(r.to_u32())
        .with_c(stack_word::c(stack_word::CHOICES, 0, 1));
    cx.emit_with(&ev, &[])?;
    paid_object::write(cx, o, si)
}

/// Writes the attack target (player seat, planeswalker or battle `ObjRef`) of
/// the attacking creature in `si`, as it is paid, into word 0 of the ability's
/// stack-object choice run (`stack_word::CHOICES`; CR 702.49c, 400.7j).
fn write_attacked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    si: usize,
) -> Result<(), StepError> {
    if gx_state::mutant::on("ninjutsu-drops-defender") {
        return Ok(());
    }
    let Some(target) = crate::exec::each::attacked_by::target(&cx.g.regions(), si) else {
        return Ok(());
    };
    let o = targets::stack_obj(cx, f);
    if o == gx_state::store::ObjRef::NONE {
        return Ok(());
    }
    let b = cx.batch()?;
    let ev = Event::new(K::StackWord, b)
        .with_a(o.to_u32())
        .with_b(target)
        .with_c(stack_word::c(stack_word::CHOICES, 0, 1));
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// Writes the characteristic `p` (a `prop` code) of the object in `si` as the
/// ability's X.
fn write<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    si: usize,
    p: u8,
) -> Result<(), StepError> {
    let x = number(cx, si, swapped(p))?;
    write_x(cx, f, si, x)
}

/// Writes `x`, read of the object in `si`, as the ability's X.
fn write_x<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    si: usize,
    x: i16,
) -> Result<(), StepError> {
    let o = targets::stack_obj(cx, f);
    // A mana ability runs its effect in its own frame and never pushes a
    // stack object (CR 605.3b), so the frame's cost plan `x` carries the
    // value to the effect instead (CR 107.3a).
    if o == gx_state::store::ObjRef::NONE {
        return cx.set(f.at as usize + X_AT, 2, x.max(0) as u64);
    }
    let b = cx.batch()?;
    let ev = Event::new(K::StackWord, b)
        .with_a(o.to_u32())
        .with_b(u32::from(paid_cost::x_word(x)))
        .with_c(stack_word::c(stack_word::X, 0, 1));
    cx.emit_with(&ev, &[])?;
    paid_object::write(cx, o, si)
}
