//! `gx-core::control::choose::delivery`: handing a finished `Choose` frame's picks over.
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md). Split out of
//! `choose.rs` (a pure move, #2739).

use gx_state::event::Event;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;

use super::cands::{framed, marked, next_picked};
use super::{
    APNAP, CKIND, DEST, PICKED, Pick, REG, SEAT, SET, START, answers, byte, has, kind, picked_slot,
    pull_chars, round, slots,
};
use super::{
    chosen, damage, flow, library, miracle, mixed, modal, name, object, option, pay, player, set,
};
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError, priority, step};
use gx_view::chars;
use gx_view::derive::Buffer;

/// Closes the answered frame `f`, the topmost, or makes it the next question about the same drawn card
/// ([`miracle::again`]).
#[inline]
pub(super) fn close<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    if miracle::is(cx.g, f.at as usize) && miracle::again(cx, f)? {
        return Ok(());
    }
    cx.pop()
}

/// Delivers every collected pick at once: object picks, in ascending slot
/// order, become the destination's rows in `env.staged` (returns how many,
/// for one `act` batch); yes or no answers go to the destination in APNAP
/// order from the first seat. A pick that no longer names a live seat's
/// object (its card ceased, left the hand or battlefield, or its seat
/// conceded after picking, CR 800.4a, 101.4) is skipped, never an error.
pub(super) fn deliver_all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<usize, StepError> {
    let at = f.at as usize;
    let k = byte(cx.g, at + CKIND) & 0x0f;
    let dest = cx.read(at + DEST, 2) as u16;
    let reg = byte(cx.g, at + REG);
    let n = cx.seats();
    if miracle::is(cx.g, at) {
        return miracle::deliver(cx, f).map(|()| 0);
    }
    if k == kind::DAMAGE {
        return damage::deliver_amount(cx, f).map(|()| 0);
    }
    if framed(k) {
        drop_departed(cx, at, (k, dest))?;
    }
    if k == kind::LIBRARY {
        return library::deliver_picks(cx, f).map(|()| 0);
    }
    if k == kind::OBJECT {
        return object::deliver_picks(cx, f);
    }
    if k == kind::SET {
        return set::deliver_picks(cx, f).map(|()| 0);
    }
    if k == kind::NAME {
        return name::deliver_picks(cx, f).map(|()| 0);
    }
    if k == kind::OPTION {
        return option::deliver_picks(cx, f).map(|()| 0);
    }
    if k == kind::PLAYER {
        return player::deliver_picks(cx, f).map(|()| 0);
    }
    if answers(k) {
        let (asked, yes) = (byte(cx.g, at + SET), byte(cx.g, at + SET + 1));
        let start = byte(cx.g, at + START);
        let live = round::round_mask(cx, at);
        for s in priority::apnap(start, asked, n) {
            if !has(live, s) {
                continue;
            }
            let pick = Pick::YesNo(has(yes, s));
            family!(k, m => m::deliver(cx, dest, s, reg, pick), deliver(cx, dest, s, reg, pick))?;
        }
        return Ok(0);
    }
    let kind = cx.frame(dest).ok_or(StepError::BadFrame(dest))?.kind;
    let mut rows = 0;
    let live = round::round_mask(cx, at);
    pull_chars(cx)?;
    let mut from = 0;
    while let Some(i) = next_picked(cx.g, at, from) {
        from = i + 1;
        let (o, seat) = {
            let v = cx.d.view();
            let r = cx.g.regions();
            let Some(s) = r.slots.get(i) else { continue };
            // A permanent's pick is its layer-2 controller's (D12, F7). A
            // pick whose card left its zone since (a seat that conceded:
            // CR 800.4a) has no seat and is dropped.
            let seat = match k {
                kind::HAND => round::hand_seat(s.zone, n),
                _ if s.zone == zone::battlefield(r.n) => chars::controller_at(&v, i),
                _ => None,
            };
            let o = ObjRef {
                slot: i as u16,
                incarnation: s.incarnation,
            };
            (o, seat)
        };
        let Some(seat) = seat.filter(|&s| has(live, s)) else {
            continue;
        };
        let row = family!(k, m => m::pick_row(kind, seat, o), pick_row(kind, seat, o))?;
        step::stage(cx, rows, row)?;
        rows += 1;
    }
    Ok(rows)
}

/// Takes out of the pick set of the frame at `at` every object that is no candidate any more,
/// before the picks go into a set register: once a player has left the game, an object picked
/// before that may have left with them (CR 800.4a), and a set register holds live objects only.
/// The instruction then does what it can with the rest (CR 101.3, 608.2). Returns how many went.
/// No player has left: one mask test.
#[inline]
fn drop_departed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    (k, dest): (u8, u16),
) -> Result<u8, StepError> {
    if cx.live_mask().count_ones() as usize == cx.seats() {
        return Ok(0);
    }
    drop_gone(cx, at, (k, dest))
}

/// A single chooser's choice that goes on after a player has left: a pick that left with them is
/// owed again (CR 101.3, 608.2d), so the chooser picks another object while there is one.
#[inline]
pub(super) fn owe_again<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    ck: u8,
) -> Result<(), StepError> {
    if ck & APNAP != 0 || !framed(ck & 0x0f) {
        return Ok(());
    }
    let dest = cx.read(at + DEST, 2) as u16;
    match drop_departed(cx, at, (ck & 0x0f, dest))? {
        0 => Ok(()),
        gone => lower(cx, at, gone),
    }
}

/// Takes `gone` off the number of picks the choosing seat of the frame at `at` has made.
fn lower<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    gone: u8,
) -> Result<(), StepError> {
    // Engine point (CR 608.2d): wrong, a pick that left with its owner still counts.
    if gx_state::mutant::on("departed-pick-still-counts") {
        return Ok(());
    }
    let picked = byte(cx.g, at + PICKED);
    cx.set(at + PICKED, 1, u64::from(picked.saturating_sub(gone)))
}

/// Engine point (CR 800.4a): wrong, a leaver's pick of a borrowed permanent stays, here and in what the departure
/// takes back ([`Picks::take_back`]).
pub(in crate::control) fn leavers_pick_stays() -> bool {
    gx_state::mutant::on("leavers-borrowed-pick-stays")
}

/// Before seats `mask` leave (CR 800.4a), in an each-player round among each player's own
/// permanents, while the picks still show whose they are. What the leavers picked is forgotten: a
/// permanent they had borrowed goes back to a player who made, or will make, a choice of their own.
/// What the player still choosing picked and a leaver owns is owed again; a choice that is finished
/// stands, and [`drop_departed`] takes the object out of it.
pub(in crate::control) fn forget_leavers<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mask: u8,
) -> Result<(), StepError> {
    let Some(f) = cx.top().filter(|f| f.kind == FrameKind::Choose) else {
        return Ok(());
    };
    let at = f.at as usize;
    let ck = byte(cx.g, at + CKIND);
    if ck & APNAP == 0 || ck & 0x0f != kind::OBJECT || mixed::is(cx.g, at) || leavers_pick_stays() {
        return Ok(());
    }
    pull_chars(cx)?;
    let (seat, mut gone) = (byte(cx.g, at + SEAT), 0);
    for i in 0..slots(cx.g) {
        if !picked_slot(cx.g, at, i) {
            continue;
        }
        let whose = chars::controller_at(&cx.d.view(), i);
        let owner = cx.g.regions().slots.get(i).map(|s| s.owner());
        if whose.is_some_and(|s| has(mask, s)) {
            unpick(cx, at, i)?;
        } else if whose == Some(seat) && owner.is_some_and(|s| has(mask, s)) {
            unpick(cx, at, i)?;
            gone += 1;
        }
    }
    if gone == 0 {
        return Ok(());
    }
    lower(cx, at, gone)
}

/// The open choice among each player's own permanents: its frame, who chooses, and the set register the picks go to.
pub(in crate::control) struct Picks {
    at: usize,
    seat: u8,
    pub(in crate::control) reg: u8,
}

/// The [`Picks`] of the `Choose` frame on top, when they go to the `Resolve` frame `f`.
pub(in crate::control) fn picks_of<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<Picks> {
    let top = cx.top().filter(|t| t.kind == FrameKind::Choose)?;
    let at = top.at as usize;
    let here = byte(cx.g, at + CKIND) & 0x0f == kind::OBJECT && !mixed::is(cx.g, at);
    (here && cx.read(at + DEST, 2) as u16 == f.at).then(|| Picks {
        at,
        seat: byte(cx.g, at + SEAT),
        reg: byte(cx.g, at + REG),
    })
}

impl Picks {
    /// Takes slot `i` out of the picks: another player has it now than `was`, who chose it. The one still choosing
    /// owes another.
    pub(in crate::control) fn take_back<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        i: usize,
        was: u8,
    ) -> Result<(), StepError> {
        if !picked_slot(cx.g, self.at, i) {
            return Ok(());
        }
        unpick(cx, self.at, i)?;
        if was == self.seat && has(cx.live_mask(), was) {
            return lower(cx, self.at, 1);
        }
        Ok(())
    }
}

/// Takes slot `i` out of the pick set of the frame at `at`.
fn unpick<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    i: usize,
) -> Result<(), StepError> {
    let b = byte(cx.g, at + SET + i / 8) & !(1 << (i % 8));
    cx.set(at + SET + i / 8, 1, u64::from(b))
}

/// [`drop_departed`] in a game a player has left.
#[cold]
#[inline(never)]
fn drop_gone<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    (k, dest): (u8, u16),
) -> Result<u8, StepError> {
    if cx.frame(dest).is_none_or(|d| d.kind != FrameKind::Resolve) {
        return Ok(0);
    }
    pull_chars(cx)?;
    let mut gone = mixed::drop_seats(cx, at)?;
    let (live, n) = (cx.live_mask(), cx.seats() as u8);
    for i in 0..slots(cx.g) {
        if !picked_slot(cx.g, at, i) {
            continue;
        }
        let v = cx.d.view();
        // The seat matters to a choice among each player's own objects only.
        // Engine point (CR 800.4a): wrong, a departure undoes the picks of those still in the game.
        let here = (0..n).any(|s| has(live, s) && marked(cx.g, &v, at, k, s, i))
            && !gx_state::mutant::on("departure-undoes-every-pick");
        if !here {
            unpick(cx, at, i)?;
            gone = gone.saturating_add(1);
        }
    }
    Ok(gone)
}

/// The row an object pick becomes at its destination: the `Step` frame's
/// cleanup discard, a `Resolve` frame's discard instruction (CR 701.9b: the
/// cards a player chose from their hand) or the `Game` frame's mulligan
/// bottoming; every other destination is `Unbuilt`.
fn pick_row(dest: FrameKind, seat: u8, o: ObjRef) -> Result<Event, StepError> {
    match dest {
        FrameKind::Step | FrameKind::Resolve => Ok(step::discard_row(seat, o)),
        FrameKind::Game => Ok(crate::control::game::bottom_row(seat, o)),
        other => Err(StepError::Unbuilt(other)),
    }
}

/// Hands a yes or no answer to the destination frame. No destination takes
/// one yet: every destination is `Unbuilt`.
pub fn deliver<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    _seat: u8,
    _reg: u8,
    _pick: Pick,
) -> Result<(), StepError> {
    let d = cx.frame(dest).ok_or(StepError::BadFrame(dest))?;
    Err(StepError::Unbuilt(d.kind))
}
