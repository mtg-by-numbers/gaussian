//! `gx-core::control::activate::costs::together`: the parts of a cost that one action pays ("sacrifice
//! this creature and another one", "exile this card and two others"; CR 601.2h, 602.2b, 118.12).
//!
//! What one action sacrifices, exiles or discards moves in one event: a trigger that watches it sees one
//! event (CR 603.2c), and permanents that leave together see each other leave (CR 603.10a). The parts are
//! neighbours that send what they take to the same place ([`action`]). The player picks for all of them in
//! one list ([`run`]), in which an object is open only while the rest can still be paid ([`after`]), and
//! the ability's own source goes with what was picked ([`several::pay`]).
//!
//! Craft alone writes two exiles that are two actions (CR 702.167a). An ability of another card that is
//! written so would need a mark of its own. Two parts the player picks for, one of which gives the ability
//! a number, stay apart too: the number is that of the object that pays that part (CR 400.7j).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Several objects of
//! one cost part".
//!
//! Cost: a part with no such neighbour pays one compare of the next part.

use gx_prog::part::{Takes, To};
use gx_prog::spell::{Ability, Leg};
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::super::choose::several as list;
use super::super::super::combat::members;
use super::super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::pick::Apart;
use super::{NIBBLE, Paid, Who, gone, of_gone, of_source, several, who};

/// Whether part `l` is one that others can be one action with.
fn joins(l: &Leg) -> bool {
    let p = l.part();
    p.gives()
        && matches!(p.takes, Takes::Source | Takes::Pick)
        && !matches!(p.to, To::Library | To::Forage)
        && l.kind != spell_legs::CRAFT_EXILE
}

/// The parts of the cost of `ab` that one action pays, from place `i` on, where they are two or more.
#[inline]
pub(super) fn action<'a>(ab: &Ability<'a>, i: usize) -> Option<&'a [Leg]> {
    let legs = ab.costs.get(i..)?;
    let (first, next) = (legs.first()?, legs.get(1)?);
    if first.part().to != next.part().to || !joins(first) || !joins(next) {
        return None;
    }
    // Engine point (CR 603.2c, 603.10a): wrong, each part of one action is an event of its own.
    if gx_state::mutant::on("cost-action-in-two-events") {
        return None;
    }
    let same = |l: &&Leg| joins(l) && l.part().to == first.part().to;
    let all = legs.get(..legs.iter().take_while(same).count())?;
    // CR 400.7j: a number is read of the object that pays one part, and one list for two of them does not
    // say which object that is.
    let picks = all.iter().filter(|l| l.part().chosen()).count();
    let read = |l: &Leg| l.part().records() || l.kind == spell_legs::RECORD_PAID;
    (picks < 2 || !ab.costs.iter().any(read)).then_some(all)
}

/// Pays the action `legs`, which begins at place `i` of the cost of `ab`, or opens its pick list.
#[cold]
#[inline(never)]
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    src: ObjRef,
    ab: &Ability<'_>,
    (legs, i): (&[Leg], u8),
) -> Result<Paid, StepError> {
    let nx = usize::from(i) + legs.len();
    let Some(nx) = u8::try_from(nx).ok().filter(|_| nx <= NIBBLE) else {
        return Ok(Paid::Fail);
    };
    if legs.iter().any(|l| of_source(l.part())) && gone(cx, src) {
        return of_gone(cx, usize::from(f.at), nx);
    }
    let w = who(cx, f, ab);
    let Some(owed) = owed(cx, w, legs).filter(Apart::met) else {
        return Ok(Paid::Fail);
    };
    match u8::try_from(owed.count()) {
        // CR 107.3a: X, or any number, may be none, and the source goes alone.
        // CR 614.17c: where the source stays, nothing is paid.
        Ok(0) if !several::pay(cx, f, ab, None)? => return Ok(Paid::Fail),
        Ok(0) => {}
        Ok(n) => list::open(cx, (f.at, w.0), &owed.all(), Some(n))?,
        Err(_) => return Ok(Paid::Fail),
    }
    Ok(Paid::On(Flow::Continue))
}

/// What the parts of `legs` that the player picks for may take.
fn owed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: Who,
    legs: &[Leg],
) -> Option<Apart> {
    Apart::of(cx, who, legs.iter().filter(|l| l.part().chosen()))
}

/// After a pick of the list at `at`: an object that would leave a part of `legs` unpaid is off it.
#[cold]
#[inline(never)]
pub(super) fn after<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    who: Who,
    legs: &[Leg],
) -> Result<(), StepError> {
    // Engine point (CR 118.3): wrong, one object is counted for two parts.
    if gx_state::mutant::on("cost-action-pays-twice-with-one") {
        return Ok(());
    }
    let owed = owed(cx, who, legs).ok_or(StepError::BadFrame(at as u16))?;
    let (picked, mut open) = (list::picked(cx, at), list::marked(cx, at));
    open.iter_mut().zip(picked).for_each(|(o, p)| *o &= !p);
    let mut lost = open;
    for si in members(&open, 0) {
        let mut with = picked;
        let (word, bit) = (si / 32, 1u32 << (si % 32));
        with.iter_mut().skip(word).take(1).for_each(|w| *w |= bit);
        if owed.holds(&with) {
            lost.iter_mut().skip(word).take(1).for_each(|w| *w &= !bit);
        }
    }
    list::without(cx, at, &lost).map(|_| ())
}
