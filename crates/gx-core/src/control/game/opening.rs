//! `gx-core::control::game::opening`: the actions with cards in an opening hand.
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md).
//! Rules: [100 to 105](../../../../../docs/rules/100-105-general.md).
//!
//! Once the mulligans are over the starting player takes any of these actions in any order, then
//! each other player in turn order (CR 103.6). A card says so with an inert trigger row
//! ([`On::OpeningHand`]): begin the game with it on the battlefield (103.6a), or reveal it, which
//! may do something at once (103.6b).
//!
//! A seat with such a card is asked for one card or none, and again until it takes none or has no
//! other: the order of its picks is the order of the actions. The question is a
//! [`kind::LIBRARY`] choice over the marked cards. The answer waits in the frame's ring word, as
//! the choice pops, and [`run`] carries it out with the `Game` frame on top, so a permanent that
//! asks something as it enters (614.12) waits above it like any other. A card every seat already
//! knows was revealed here, and is not offered again (103.6b).
//!
//! The stage's bytes: the seats already done in the low reserve byte, counted from the starting
//! seat, and the pick in the ring word. Both are zero again as the first turn begins.
//!
//! Cost: a game whose hands hold no such card never enters the stage; the hands are read once.

use gx_prog::spell::{MAX_TRIGGERS, On};
use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::{BOTTOMS, KEPT, START, nth_of, pc};
use crate::control::choose::{self, has, kind, picked_slot};
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError, step};

/// The most cards one question lists; a hand never holds more here (CR 103.5).
const MAX: usize = super::OPENING_HAND;

/// What a row's `On::OpeningHand` does: reveal the card, else begin with it on the battlefield.
const REVEAL: u8 = 1;

/// Whether some seat still in the game has a card to act with.
pub(super) fn any<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    let live = cx.live_mask();
    (0..cx.seats()).any(|s| live & 1 << s != 0 && offered(cx, s).1 > 0)
        // Engine point (CR 103.6): no player may act with their opening hand.
        && !gx_state::mutant::on("opening-hand-not-offered")
}

/// [`pc::OPENING`]: carries out the action picked last, else asks the next seat in turn order that
/// has a card to act with, else ends the stage.
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let pick = cx.read(at + BOTTOMS, 4) as u32;
    if pick != 0 {
        cx.set(at + BOTTOMS, 4, 0)?;
        act(cx, f, ObjRef::from_u32(pick))?;
        return Ok(Flow::Continue);
    }
    let (n, live) = (cx.seats(), cx.live_mask());
    // Engine point (CR 103.6): the player after the starting player acts first.
    let start =
        cx.read(at + START, 1) as usize + usize::from(gx_state::mutant::on("opening-hand-late"));
    let done = cx.read(at + KEPT, 1) as usize;
    for k in done..n {
        let s = (start + k) % n;
        if live & 1 << s == 0 {
            continue;
        }
        let (cards, m) = offered(cx, s);
        if m == 0 {
            continue;
        }
        if k != done {
            cx.set(at + KEPT, 1, k as u64)?;
        }
        let spec = choose::Spec {
            kind: kind::LIBRARY,
            seat: s as u8,
            min: 0,
            max: 1,
            apnap: false,
            dest: f.at,
            reg: 0,
        };
        let c = choose::push(cx, &spec)?;
        choose::library::begin_slots(cx, c, cards.get(..m).unwrap_or(&[]))?;
        return Ok(Flow::Continue);
    }
    if done != 0 {
        cx.set(at + KEPT, 1, 0)?;
    }
    cx.set_pc(f.at, pc::PLAYING)?;
    Ok(Flow::Continue)
}

/// The answer of the `Choose` frame at `at` for the `Game` frame at `dest`: the card waits in the
/// ring word; with none the seat is done.
pub(super) fn picked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    seat: u8,
    at: usize,
) -> Result<(), StepError> {
    let dest = usize::from(dest);
    let (cards, m) = offered(cx, usize::from(seat));
    let pick = cards
        .iter()
        .take(m)
        .find(|&&c| picked_slot(cx.g, at, usize::from(c)))
        .copied();
    if let Some(slot) = pick
        && let Some(s) = cx.g.regions().slots.get(usize::from(slot))
    {
        let incarnation = s.incarnation;
        let o = ObjRef { slot, incarnation };
        cx.set(dest + BOTTOMS, 4, u64::from(o.to_u32()))?;
    }
    // Engine point (CR 103.6): a player takes one action, not any number.
    if pick.is_none() || gx_state::mutant::on("opening-hand-one-action") {
        let k = cx.read(dest + KEPT, 1);
        cx.set(dest + KEPT, 1, k + 1)?;
    }
    Ok(())
}

/// Takes the action of card `o`: it moves to the battlefield under its owner's control
/// (CR 103.6a), or is revealed and its row's routine runs now, off the stack (103.6b).
fn act<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Result<(), StepError> {
    let Some(sl) = cx.g.regions().slots.get(usize::from(o.slot)).copied() else {
        return Ok(());
    };
    let (n, seat) = (cx.seats(), usize::from(sl.owner()));
    if sl.incarnation != o.incarnation
        || sl.zone != zone::hand(seat)
        || !has(cx.live_mask(), seat as u8)
    {
        return Ok(());
    }
    let prog = cx.env.derive.prog;
    let Some((what, k)) = row(prog, sl.card) else {
        return Ok(());
    };
    if what != REVEAL {
        let to = pack_dest(zone::battlefield(cx.layout_seats()), Pos::Bottom);
        let ev = Event::zone_move(0, o.to_u32(), to, Cause::Effect).with_seat(seat as u8);
        step::propose_one(cx, f.at, ev)?;
        return Ok(());
    }
    let ev = Event::new(EventKind::Reveal, 0)
        .with_a(o.to_u32())
        .with_b((1 << n) - 1);
    // Engine point (CR 103.6b): the others do not see the card.
    if !gx_state::mutant::on("opening-hand-unseen") {
        step::propose_one(cx, f.at, ev)?;
    }
    match prog.trigger(sl.card, 0, k) {
        Some(t) => crate::control::resolve::aside::run(cx, (o, seat as u8), &t.effect),
        None => Ok(()),
    }
}

/// The cards in the hand of seat `s` that it may act with now, and how many.
fn offered<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    s: usize,
) -> ([u16; MAX], usize) {
    let (mut out, mut m) = ([0u16; MAX], 0);
    let all = (1u32 << cx.seats()) - 1;
    let prog = cx.env.derive.prog;
    for k in 0..MAX {
        let Some(o) = nth_of(cx.g, zone::hand(s), k) else {
            break;
        };
        let Some(sl) = cx.g.regions().slots.get(usize::from(o.slot)) else {
            continue;
        };
        let shown = u32::from(sl.known) & all == all
            // Engine point (CR 103.6b): a card is revealed any number of times.
            && !gx_state::mutant::on("opening-hand-revealed-again");
        let may = match row(prog, sl.card) {
            Some((REVEAL, _)) => !shown,
            other => other.is_some(),
        };
        if may && let Some(c) = out.get_mut(m) {
            (*c, m) = (o.slot, m + 1);
        }
    }
    (out, m)
}

/// The opening-hand row of `card`'s front face: what it does, and its index.
fn row(prog: &dyn gx_view::ce::part::Program, card: u16) -> Option<(u8, u8)> {
    (0..MAX_TRIGGERS).find_map(|k| match prog.trigger(card, 0, k)?.on {
        On::OpeningHand(what) => Some((what, k)),
        _ => None,
    })
}
