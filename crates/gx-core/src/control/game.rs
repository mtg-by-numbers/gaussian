//! `gx-core::control::game`: Game: start, mulligan, end, departures.
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//! Rules: [100 to 105](../../../../docs/rules/100-105-general.md).
//!
//! The `Game` frame is always the bottom frame. Its `pc` walks these stages:
//!
//! | pc | stage | does |
//! |---|---|---|
//! | [`pc::DEAL`] | deal | starting seat by a `Chance` from the env's chance source (CR 103.1), every library shuffled through it (103.3), seven cards drawn (103.5) |
//! | [`pc::MULLIGAN`] | mulligans | one keep-or-mulligan decision per seat in turn order from the starting seat, round after round; a keep after `k` mulligans bottoms `k` cards through a `Choose` (London mulligan, 103.5), one fewer when the format row makes the first mulligan free (103.5c) |
//! | [`pc::BOTTOM`] | bottoms | once every live seat has kept, each seat that mulliganed bottoms its cards through a `Choose`, in APNAP order from the starting seat (101.4, 103.5) |
//! | [`pc::FIRST`] | start choice | entered from the deal by [`start_choosing`]: the random result's winner chooses the starting seat through a `Choose` (103.1); the rest of the deal follows the answer |
//! | [`pc::PLAYING`] | turns | whenever `Game` is the top frame, pushes the next `Turn` frame (103.8, 500.7) |
//!
//! [`start`] runs before the first `step`: it checks the whole setup, then
//! pushes the frame, records seat count and format (`GameSetup`), brings
//! every deck card into its owner's library (`ZoneMove` cause `Create`, CR
//! 103.2); `GameSetup` also sets each seat's starting life (103.4: a set,
//! not a `GainLife`, CR 119.1), and one `Designate` a seat records that
//! number in the seat facts record's `start_life` byte (D-ARCH1), where a card
//! that reads "your starting life total" finds it. It writes nothing when
//! the setup does not fit (Neon-218 F10). All writes go through `emit`.
//!
//! The frame's two reserve bytes hold the mulligan stage's kept-seat mask
//! (low byte) and cursor (high byte), cleared at [`pc::PLAYING`]; before the
//! deal, [`start_choosing`] sets bit 1 of the low byte. `ring[0]` holds each
//! seat's bottom count (one byte per seat) from its keep to the bottoms
//! (the priority ring is unused until turns begin). Once turns
//! begin, `start` holds the seat of the latest normal turn, so turn order
//! resumes after an extra turn from that seat (500.7). 04-frame-game.toml
//! names neither use (doc conflict in the handoff).

use core::mem::offset_of;

use gx_state::event::{EmitStore, Event, Purpose, SourceFlag, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::{ChanceSource, Rng, Xoshiro256};
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::{FrameGame, FrameHeader, FrameTurn};
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::{Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError, step};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// The `Game` frame's stages (its header `pc`).
pub mod pc {
    /// Choose the starting seat, shuffle, draw opening hands.
    pub const DEAL: u16 = 0;
    /// Keep-or-mulligan decisions.
    pub const MULLIGAN: u16 = 1;
    /// Turns: push the next `Turn` frame whenever `Game` is on top.
    pub const PLAYING: u16 = 2;
    /// Bottoms after every seat has kept: one `Choose` per seat that
    /// mulliganed, in APNAP order from the starting seat (CR 103.5, 101.4).
    pub const BOTTOM: u16 = 3;
    /// The winner of the random result chooses the starting seat (CR 103.1);
    /// the shuffles, `GameSetup` and hands wait for the answer.
    pub const FIRST: u16 = 4;
    /// `REDRAW | seat`: the seat's mulligan put its hand on the bottom;
    /// shuffle its library and draw a new hand (CR 103.5), then back to
    /// [`MULLIGAN`]. A stage of its own, so a hand move that waits in a
    /// `Replace` frame resumes here (W4-2).
    pub const REDRAW: u16 = 0x100;
}

/// Opening hand size (CR 103.5).
pub const OPENING_HAND: usize = 7;

/// Mulligan rounds after which only keeping is offered: a hand of seven
/// cards can bottom at most seven (CR 103.5).
pub const MAX_MULLIGANS: u8 = 7;

const START: usize = offset_of!(FrameGame, start);
/// The `reserve` byte that, once turns begin, marks the first normal turn
/// pushed (04-frame-game.toml).
const TAKEN: usize = offset_of!(FrameGame, reserve);
const MULL: usize = offset_of!(FrameGame, mull);
/// Kept-seat mask (low byte) and cursor (high byte).
const KEPT: usize = offset_of!(FrameGame, reserve);
/// `reserve` low byte, before the deal: the winner chooses the starting seat.
const ASK_START: u64 = 2;
/// During the mulligans, one byte per seat: the cards it bottoms.
const BOTTOMS: usize = offset_of!(FrameGame, ring);

/// What the host supplies to start a game (CR 100.2: the deck is the host's).
#[derive(Clone, Copy, Debug)]
pub struct Setup<'a> {
    /// One deck per seat, in seat order (2 to N seats): card ids, top of the
    /// library first (shuffled at deal, CR 103.3).
    pub decks: &'a [&'a [u16]],
    /// Starting life (CR 103.4, 119.1): `0` derives from the format row's
    /// [`Format::life`](gx_prog::format::Format::life) for the seat count; a
    /// nonzero value is an explicit override.
    pub life: u32,
    /// The format row (`gx_prog::format::FORMATS` index): its free first
    /// mulligan (103.5c) is read at each keep.
    pub format: u8,
}

/// Starts a game: checks the setup (seat count, slots for every card),
/// then pushes the `Game` frame at [`pc::DEAL`], emits `GameSetup`, creates
/// every deck card in its owner's library, sets starting life and records it
/// in each seat's facts record. A store
/// that already has frames, or a setup that does not fit, is refused with
/// nothing written (Neon-218 F10).
pub fn start<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    setup: &Setup<'_>,
) -> Result<(), StepError> {
    start_with(cx, setup, Options::DEFAULT)
}

pub use super::cast::autopay::Options;

/// [`start`] with game options.
pub fn start_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    setup: &Setup<'_>,
    options: Options,
) -> Result<(), StepError> {
    start_inner(cx, setup, options, false)
}

/// [`start_with`] where the winner of the random result chooses the
/// starting seat (CR 103.1): the deal stops at one `Choose` listing every
/// live seat, and its answer is the starting seat. [`start`] and
/// [`start_with`] keep the random result as the starting seat.
pub fn start_choosing<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    setup: &Setup<'_>,
    options: Options,
) -> Result<(), StepError> {
    start_inner(cx, setup, options, true)
}

fn start_inner<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    setup: &Setup<'_>,
    options: Options,
    ask: bool,
) -> Result<(), StepError> {
    let n = setup.decks.len();
    if cx.g.regions().control.depth != 0 {
        return Err(StepError::Started);
    }
    let Some(fmt) = gx_prog::format::format(setup.format) else {
        return Err(StepError::BadSetup);
    };
    if !(2..=cx.layout_seats()).contains(&n) {
        return Err(StepError::BadSetup);
    }
    let cards: usize = setup.decks.iter().map(|d| d.len()).sum();
    let free = {
        let r = cx.g.regions();
        (0..r.slots.len()).filter(|&i| zone::bit(r.free, i)).count()
    };
    if cards > free {
        return Err(no_slot());
    }
    let life = if setup.life == 0 {
        u32::from(fmt.life(n as u8))
    } else {
        setup.life
    };
    if i32::try_from(life).is_err() {
        return Err(StepError::BadSetup);
    }
    // The seat facts record keeps the starting life in one byte (D-ARCH1 row 4:
    // per-seat game facts go to the seat facts record). CR 103.4 and 119.1
    // number 20, 30 and 40, so only a setup no format row produces is refused
    // here, before anything is written.
    let start = u8::try_from(life).map_err(|_| StepError::BadSetup)?;
    cx.push(FrameKind::Game, pc::DEAL, &[])?;
    let b = cx.batch()?;
    // Starting life is set, not gained (CR 103.4, 119.1): `GameSetup`
    // writes it, so no `GainLife` row and no `LIFE_GAINED` tally. When
    // `setup.life` is 0, the format row's `Format::life(n)` supplies it;
    // a nonzero `setup.life` stays an explicit override.
    let ev = game_setup(b, n, 0, setup.format, life, options.autopay);
    cx.emit_with(&ev, &[])?;
    // The number every card that reads "your starting life total" wants (CR
    // 103.4, 119.1): `GameSetup` sets each seat's life, and this writes the same
    // number to the seat facts record's `start_life` byte, once per seat. It
    // comes after `GameSetup` so the fold sees the seats, and before the deck's
    // `ZoneMove` loop so a store that fails later leaves a refused setup.
    for s in 0..n {
        let ev = Event::new(gx_state::event::EventKind::Designate, b)
            .with_seat(s as u8)
            .with_c(u32::from(gx_state::facts::id::START_LIFE) | (u32::from(start) << 8));
        cx.emit_with(&ev, &[])?;
    }
    for (s, deck) in setup.decks.iter().enumerate() {
        for &card in deck.iter() {
            let slot = free_slot(cx.g).ok_or_else(no_slot)?;
            let ev = Event::zone_move(
                b,
                slot as u32 | (card as u32) << 16,
                pack_dest(zone::library(s), Pos::Bottom),
                Cause::Create,
            )
            .with_b(card as u32 | (s as u32) << 24);
            cx.emit_with(&ev, &[])?;
        }
    }
    if ask {
        let at = cx.top().ok_or(StepError::NoGame)?.at as usize;
        cx.set(at + KEPT, 1, ASK_START)?;
    }
    Ok(())
}

fn game_setup(b: u16, seats: usize, start: u8, format: u8, life: u32, autopay: bool) -> Event {
    Event::new(gx_state::event::EventKind::GameSetup, b)
        .with_seat(start)
        .with_b(life)
        .with_c(seats as u32 & 0xff | (format as u32) << 8 | u32::from(autopay) << 16)
}

fn no_slot() -> StepError {
    StepError::NoSlot
}

fn free_slot<G: EmitStore>(g: &mut G) -> Option<u16> {
    let r = g.regions();
    // The lowest free slot is at most the high-water mark (01).
    let hi = usize::from(r.header.slot_high) + 1;
    (0..r.slots.len().min(hi))
        .find(|&i| zone::bit(r.free, i))
        .map(|i| i as u16)
}

/// Whether the game has begun turns (the bottom `Game` frame is at
/// [`pc::PLAYING`]).
pub fn begun<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    cx.frame(0)
        .is_some_and(|f| f.kind == FrameKind::Game && f.pc == pc::PLAYING)
}

fn nth_of<G: EmitStore>(g: &mut G, z: u8, k: usize) -> Option<ObjRef> {
    let r = g.regions();
    let slot = *zone::segment(r.order, r.zones, r.index, z).get(k)?;
    let incarnation = r.slots.get(slot as usize)?.incarnation;
    Some(ObjRef { slot, incarnation })
}

/// Stages seat `s`'s seven opening draws from row `from` of `env.staged`
/// (CR 103.5); `act` names each card (W4-13). Returns the next free row.
fn stage_hand<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    from: usize,
    s: usize,
) -> Result<usize, StepError> {
    for i in 0..OPENING_HAND {
        step::stage(cx, from + i, Event::draw(0, s as u8, 0))?;
    }
    Ok(from + OPENING_HAND)
}

/// Shuffles seat `s`'s library through the env's chance source (CR 103.3,
/// 701.24a): `Rng` lets the fold draw from the store's generator; any other
/// source writes its order into `Env::staging` and the event carries it.
fn shuffle<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: u16,
    s: usize,
) -> Result<(), StepError> {
    if C::FLAG == SourceFlag::Rng {
        cx.emit_with(&Event::shuffle(b, s as u8, 0, SourceFlag::Rng), &[])?;
        return Ok(());
    }
    let len = {
        let r = cx.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::library(s)).len()
    };
    let env = &mut *cx.env;
    let order = env.staging.get_mut(..len).ok_or(StepError::BadSetup)?;
    env.chance.shuffle(order).map_err(StepError::Chance)?;
    let ev = Event::shuffle(b, s as u8, 0, C::FLAG);
    emit::<J, L, G>(
        cx.g,
        cx.d,
        cx.log,
        &ev,
        cx.env.staging.get(..len).unwrap_or(&[]),
    )?;
    Ok(())
}

/// The starting seat: a random result through the env's source (CR 103.1).
fn seating<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: usize,
) -> Result<u32, StepError> {
    if C::FLAG == SourceFlag::Rng {
        // The generator is read from a copy and the fold checks the same
        // value (03 "Randomness").
        let state = Xoshiro256::from_bytes(&cx.g.regions().header.rng)
            .ok_or(StepError::Emit(gx_state::event::EmitError::Unseeded))?;
        Rng::new(state)
            .chance(Purpose::Seating, n as u32)
            .map_err(StepError::Chance)
    } else {
        cx.env
            .chance
            .chance(Purpose::Seating, n as u32)
            .map_err(StepError::Chance)
    }
}

/// The first live seat at or after `from` in seat order (CR 800.4j).
fn live_from(from: usize, live: u8, n: usize) -> Option<usize> {
    (0..n)
        .map(|k| (from + k) % n)
        .find(|&s| live & (1 << s) != 0)
}

/// The `Game` frame's handler.
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    match f.pc {
        pc::DEAL => deal(cx, f),
        pc::MULLIGAN => mulligans(cx, f),
        pc::BOTTOM => bottoms(cx, f),
        pc::FIRST => first(cx, f),
        pc::PLAYING => {
            // CR 800.4m: a departed seat's turn would begin where this choice
            // passes it over; its "until your next turn" effects end now.
            let at = f.at as usize;
            let last = cx.read(at + START, 1) as u8;
            let tn = cx.g.regions().turn_plan.turn_no;
            let first = tn == 0 && cx.read(at + TAKEN, 1) & 1 == 0;
            if super::leave::end_skipped_turns(cx, f.at, last, first)? {
                return Ok(Flow::Continue);
            }
            push_next_turn(cx, at)?;
            Ok(Flow::Continue)
        }
        p if p & !0xff == pc::REDRAW => redraw(cx, f, (p & 0xff) as usize),
        _ => Err(StepError::BadFrame(f.at)),
    }
}

fn deal<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let n = cx.seats();
    let b = cx.batch()?;
    let start = seating(cx, n)?;
    cx.emit_with(
        &Event::chance(b, Purpose::Seating, n as u32, start, C::FLAG),
        &[],
    )?;
    if cx.read(at + KEPT, 1) & ASK_START != 0 {
        // CR 103.1: the winner chooses; the rest of the deal waits.
        cx.set(at + START, 1, start as u64)?;
        cx.set(at + KEPT, 1, 0)?;
        cx.set_pc(f.at, pc::FIRST)?;
        return Ok(Flow::Continue);
    }
    deal_rest(cx, f, b, start as u8)?;
    Ok(Flow::Continue)
}

/// The deal from `GameSetup` on, once the starting seat is known: the
/// shuffles (CR 103.3) and the opening hands (103.5).
fn deal_rest<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    b: u16,
    start: u8,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let n = cx.seats();
    let live = cx.live_mask();
    let format =
        cx.g.regions()
            .header
            .seat_fields
            .get(HEADER_FORMAT)
            .copied()
            .unwrap_or(0);
    // The deal's `GameSetup` keeps the options the setup chose.
    let autopay = super::cast::autopay_on(cx.g);
    cx.emit_with(&game_setup(b, n, start, format, 0, autopay), &[])?;
    cx.set(at + START, 1, start as u64)?;
    for s in 0..n {
        if live & (1 << s) != 0 {
            shuffle(cx, b, s)?;
        }
    }
    // The opening hands are one batch of draws through `act` (D4, W4-2),
    // proposed after the stage moves on.
    cx.set_pc(f.at, pc::MULLIGAN)?;
    let mut k = 0;
    for s in 0..n {
        if live & (1 << s) != 0 {
            k = stage_hand(cx, k, s)?;
        }
    }
    step::propose(cx, f.at, k)?;
    Ok(())
}

/// [`pc::FIRST`]: the random result's winner, or the next live seat from it
/// when it has left (CR 800.4a), chooses the starting seat (CR 103.1).
fn first<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let n = cx.seats();
    let live = cx.live_mask();
    let w = cx.read(f.at as usize + START, 1) as usize;
    let seat = live_from(w % n.max(1), live, n).ok_or(StepError::BadFrame(f.at))? as u8;
    Ok(Flow::Decide(super::Ask {
        seat,
        answerer: seat,
        kind: DecisionKind::Choose,
    }))
}

/// [`pc::REDRAW`]: after a mulligan's hand move, seat `s` shuffles and
/// draws a new hand of seven (CR 103.5), the draws through `act`.
fn redraw<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    s: usize,
) -> Result<Flow, StepError> {
    let b = cx.batch()?;
    shuffle(cx, b, s)?;
    cx.set_pc(f.at, pc::MULLIGAN)?;
    let k = stage_hand(cx, 0, s)?;
    step::propose(cx, f.at, k)?;
    Ok(Flow::Continue)
}

/// The seat header's format byte (13-seat-header.toml, `GameSetup`).
const HEADER_FORMAT: usize = 6;

fn mulligans<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let n = cx.seats();
    let live = cx.live_mask();
    let start = cx.read(at + START, 1) as usize;
    let mut round = cx.read(at + MULL, 1) as u8;
    let w = cx.read(at + KEPT, 2) as u16;
    let (kept, mut cur) = ((w & 0xff) as u8, (w >> 8) as usize);
    let (r0, c0) = (round, cur);
    let next = loop {
        if kept & live == live {
            break None;
        }
        if cur >= n {
            cur = 0;
            round = round.saturating_add(1);
            continue;
        }
        let s = (start + cur) % n;
        if live & !kept & (1 << s) != 0 {
            break Some(s as u8);
        }
        cur += 1;
    };
    if round != r0 {
        cx.set(at + MULL, 1, round as u64)?;
    }
    if cur != c0 {
        cx.set(at + KEPT, 2, (kept as u16 | (cur as u16) << 8) as u64)?;
    }
    match next {
        Some(seat) => Ok(Flow::Decide(super::Ask {
            seat,
            answerer: seat,
            kind: DecisionKind::Mulligan,
        })),
        None if cx.read(at + BOTTOMS, 8) != 0 => {
            // CR 103.5: every seat has kept; the bottoms begin.
            cx.set_pc(f.at, pc::BOTTOM)?;
            Ok(Flow::Continue)
        }
        None => finish_mulligans(cx, f),
    }
}

/// Neon-218 F6: the mulligan bytes do not outlive the stage.
fn finish_mulligans<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    cx.set(at + KEPT, 2, 0)?;
    cx.set(at + MULL, 1, 0)?;
    cx.set_pc(f.at, pc::PLAYING)?;
    Ok(Flow::Continue)
}

/// [`pc::BOTTOM`]: the next seat, in APNAP order from the starting seat
/// (CR 101.4), that still owes cards puts them on the bottom of its library
/// through a `Choose` (CR 103.5); a seat that has left owes nothing
/// (CR 800.4a). When none is left the mulligan stage ends.
fn bottoms<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let n = cx.seats();
    let live = cx.live_mask();
    let start = cx.read(at + START, 1) as usize;
    for k in 0..n {
        let s = (start + k) % n;
        let owed = cx.read(at + BOTTOMS + s, 1) as u8;
        if owed == 0 {
            continue;
        }
        cx.set(at + BOTTOMS + s, 1, 0)?;
        if live & (1 << s) == 0 {
            continue;
        }
        let spec = super::choose::Spec {
            kind: super::choose::kind::HAND,
            seat: s as u8,
            min: owed,
            max: owed,
            apnap: false,
            dest: f.at,
            reg: 0,
        };
        super::choose::push(cx, &spec)?;
        return Ok(Flow::Continue);
    }
    finish_mulligans(cx, f)
}

/// Pushes the next `Turn` frame (CR 103.8, 500.7): the newest queued extra
/// turn's seat (an extra turn of a seat that has left is dropped first,
/// 800.4j), else the next live seat after the latest normal turn's seat
/// (the frame's `start` byte once turns begin, so an extra turn does not move
/// the order: 500.7), else (the first turn) the first live seat from the
/// starting seat (800.4j). A normal turn records its seat in `start`. The
/// frame carries the turn number the turn plan will hold after its
/// `TurnBegin`, and its flags bit 0 marks an extra turn.
fn push_next_turn<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Result<(), StepError> {
    let n = cx.seats();
    let live = cx.live_mask();
    let last = cx.read(at + START, 1) as usize;
    let (turn_no, extra) = loop {
        let (turn_no, extra) = {
            let r = cx.g.regions();
            let p = &*r.turn_plan;
            let extra = (p.n_extra() > 0)
                .then(|| p.extra_turns.first().copied())
                .flatten();
            (p.turn_no, extra)
        };
        // CR 800.4j: a queued extra turn of a seat that has left is dropped
        // (AUDIT-w4 W4-8).
        match extra {
            Some(s) if !super::choose::has(live, s) => super::turn::drop_extra(cx, s)?,
            _ => break (turn_no, extra),
        }
    };
    let (seat, flags) = match extra {
        Some(s) => (s, 1u8),
        None => {
            // The first normal turn starts at the starting seat; every later
            // one after the latest normal turn's seat, even when the first
            // was skipped and the turn number never moved (CR 500.11, 614.10;
            // REVIEW-main-c078104 F7): `reserve` bit 0 marks it pushed.
            let first = turn_no == 0 && cx.read(at + TAKEN, 1) as u8 & 1 == 0;
            let from = if first { last } else { last + 1 };
            let s = live_from(from % n.max(1), live, n).unwrap_or(last);
            if first {
                cx.set(at + TAKEN, 1, 1)?;
            }
            if s != last {
                cx.set(at + START, 1, s as u64)?;
            }
            (s as u8, 0)
        }
    };
    let mut body = [0u8; FrameTurn::SIZE - FrameHeader::SIZE];
    let h = FrameHeader::SIZE;
    let t = offset_of!(FrameTurn, turn_no) - h;
    if let Some(x) = body.get_mut(t..t + 4) {
        x.copy_from_slice(&turn_no.wrapping_add(1).to_le_bytes());
    }
    if let Some(x) = body.get_mut(offset_of!(FrameTurn, active) - h) {
        *x = seat;
    }
    if let Some(x) = body.get_mut(offset_of!(FrameTurn, flags) - h) {
        *x = flags;
    }
    cx.push(FrameKind::Turn, 0, &body)?;
    Ok(())
}

/// Mulligans the seat took before keeping that it bottoms: the round, one
/// fewer when the format row makes the first mulligan free (CR 103.5c).
fn to_bottom<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    round: u8,
) -> u8 {
    let n = cx.seats() as u8;
    let format =
        cx.g.regions()
            .header
            .seat_fields
            .get(HEADER_FORMAT)
            .copied()
            .unwrap_or(0);
    let free = gx_prog::format::format(format).is_some_and(|f| f.first_mulligan_free(n));
    round.saturating_sub(u8::from(free))
}

/// Answers the `Game` frame's mulligan decision (CR 103.5): keep marks the
/// seat kept and, after `k` mulligans, pushes a `Choose` of `k` hand cards
/// to put on the bottom of the library (London mulligan; [`receive`]); a
/// mulligan puts the hand on the bottom, shuffles and draws seven. Either
/// moves the cursor to the next seat.
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    d: Decision,
    action: u32,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let s = d.seat as usize;
    if f.pc == pc::FIRST {
        return resume_first(cx, f, action);
    }
    let w = cx.read(at + KEPT, 2) as u16;
    let (mut kept, cur) = ((w & 0xff) as u8, (w >> 8) as u8);
    let round = cx.read(at + MULL, 1) as u8;
    let bottom = match class_of(action) {
        class::KEEP => {
            kept |= 1 << s;
            to_bottom(cx, round)
        }
        class::MULLIGAN => {
            // The hand goes to the bottom in one batch through `act` (D4,
            // W4-2) after the stage moves to the redraw.
            cx.set(at + KEPT, 2, (kept as u16 | (cur as u16 + 1) << 8) as u64)?;
            cx.set_pc(f.at, pc::REDRAW | s as u16)?;
            let mut k = 0;
            while let Some(o) = nth_of(cx.g, zone::hand(s), k) {
                let ev = Event::zone_move(
                    0,
                    o.to_u32(),
                    pack_dest(zone::library(s), Pos::Bottom),
                    Cause::Effect,
                );
                step::stage(cx, k, ev)?;
                k += 1;
            }
            step::propose(cx, f.at, k)?;
            return Ok(());
        }
        _ => return Err(StepError::OutOfRange),
    };
    cx.set(at + KEPT, 2, (kept as u16 | (cur as u16 + 1) << 8) as u64)?;
    if bottom > 0 {
        // The bottoms wait until every live seat has kept ([`bottoms`]).
        cx.set(at + BOTTOMS + s, 1, bottom as u64)?;
    }
    Ok(())
}

/// The start choice's answer (CR 103.1): the chosen seat starts; the deal
/// goes on from `GameSetup`.
fn resume_first<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let live = cx.live_mask();
    let s = arg_of(action);
    if class_of(action) != class::CHOOSE || s >= 8 || live & (1 << s) == 0 {
        return Err(StepError::OutOfRange);
    }
    let b = cx.batch()?;
    deal_rest(cx, f, b, s as u8)
}

/// The row for one bottomed card from a `Choose` (CR 103.5): it goes to
/// the bottom of its owner's library. The `Choose` frame proposes every
/// pick's row as one batch.
pub fn bottom_row(seat: u8, o: ObjRef) -> Event {
    Event::zone_move(
        0,
        o.to_u32(),
        pack_dest(zone::library(seat as usize), Pos::Bottom),
        Cause::Effect,
    )
}

/// The mulligan decision's legal list, in canonical order: keep, then
/// mulligan while fewer than [`MAX_MULLIGANS`] rounds have passed (one more
/// with a free first mulligan).
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: DecisionKind,
    sink: &mut Sink,
) {
    if kind == DecisionKind::Choose && f.pc == pc::FIRST {
        let live = cx.live_mask();
        for s in 0..8u32 {
            if live & (1 << s) != 0 && !sink.push(code(class::CHOOSE, s)) {
                return;
            }
        }
        return;
    }
    if kind != DecisionKind::Mulligan {
        return;
    }
    let round = cx.read(f.at as usize + MULL, 1) as u8;
    let limit = MAX_MULLIGANS.saturating_add(round - to_bottom(cx, round));
    if !sink.push(code(class::KEEP, 0)) {
        return;
    }
    if round < limit {
        sink.push(code(class::MULLIGAN, 0));
    }
}

// ---------------------------------------------------------------- leaving

pub use super::leave::{
    Abandon, abandon_casts, blocked, game_over_row, leave, settle, stage_leave, stage_whole,
};

/// `act`'s error as a step error (as the `Sba` pass maps it).
pub(super) fn act_error(e: crate::act::ActError) -> StepError {
    super::act_error(e, StepError::Derive)
}
