//! `gx-core::control::game`: Game: start, mulligan, end, departures.
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//! Rules: [100 to 105](../../../../docs/rules/100-105-general.md).
//!
//! The `Game` frame is always the bottom frame. Its `pc` walks three stages:
//!
//! | pc | stage | does |
//! |---|---|---|
//! | [`pc::DEAL`] | deal | starting seat by a `Chance` from the env's chance source (CR 103.1), every library shuffled through it (103.3), seven cards drawn (103.5) |
//! | [`pc::MULLIGAN`] | mulligans | one keep-or-mulligan decision per seat in turn order from the starting seat, round after round; a keep after `k` mulligans bottoms `k` cards through a `Choose` (London mulligan, 103.5), one fewer when the format row makes the first mulligan free (103.5c) |
//! | [`pc::PLAYING`] | turns | whenever `Game` is the top frame, pushes the next `Turn` frame (103.8, 500.7) |
//!
//! [`start`] runs before the first `step`: it checks the whole setup, then
//! pushes the frame, records seat count and format (`GameSetup`), brings
//! every deck card into its owner's library (`ZoneMove` cause `Create`, CR
//! 103.2); `GameSetup` also sets each seat's starting life (103.4: a set,
//! not a `GainLife`, CR 119.1). It writes nothing when
//! the setup does not fit (Neon-218 F10). All writes go through `emit`.
//!
//! The frame's two reserve bytes hold the mulligan stage's kept-seat mask
//! (low byte) and cursor (high byte), cleared at [`pc::PLAYING`]; once turns
//! begin, `start` holds the seat of the latest normal turn, so turn order
//! resumes after an extra turn from that seat (500.7). 04-frame-game.toml
//! names neither use (doc conflict in the handoff).

use core::mem::offset_of;

use gx_state::event::{EmitStore, Event, EventKind, Purpose, SourceFlag, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::{ChanceSource, Rng, Xoshiro256};
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::{FrameGame, FrameHeader, FrameTurn};
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::{Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError, step};
use crate::legal::{Sink, class, class_of, code};

/// The `Game` frame's stages (its header `pc`).
pub mod pc {
    /// Choose the starting seat, shuffle, draw opening hands.
    pub const DEAL: u16 = 0;
    /// Keep-or-mulligan decisions.
    pub const MULLIGAN: u16 = 1;
    /// Turns: push the next `Turn` frame whenever `Game` is on top.
    pub const PLAYING: u16 = 2;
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
const MULL: usize = offset_of!(FrameGame, mull);
/// Kept-seat mask (low byte) and cursor (high byte).
const KEPT: usize = offset_of!(FrameGame, reserve);

/// What the host supplies to start a game (CR 100.2: the deck is the host's).
#[derive(Clone, Copy, Debug)]
pub struct Setup<'a> {
    /// One deck per seat, in seat order (2 to N seats): card ids, top of the
    /// library first (shuffled at deal, CR 103.3).
    pub decks: &'a [&'a [u16]],
    /// Starting life (CR 103.4; the format row's number).
    pub life: u32,
    /// The format row (`gx_prog::format::FORMATS` index): its free first
    /// mulligan (103.5c) is read at each keep.
    pub format: u8,
}

/// Starts a game: checks the setup (seat count, slots for every card),
/// then pushes the `Game` frame at [`pc::DEAL`], emits `GameSetup`, creates
/// every deck card in its owner's library and sets starting life. A store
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
    let n = setup.decks.len();
    if cx.g.regions().control.depth != 0 {
        return Err(StepError::Started);
    }
    if !(2..=cx.layout_seats()).contains(&n) || gx_prog::format::format(setup.format).is_none() {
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
    if i32::try_from(setup.life).is_err() {
        return Err(StepError::BadSetup);
    }
    cx.push(FrameKind::Game, pc::DEAL, &[])?;
    let b = cx.batch()?;
    // Starting life is set, not gained (CR 103.4, 119.1): `GameSetup`
    // writes it, so no `GainLife` row and no `LIFE_GAINED` tally.
    let ev = game_setup(b, n, 0, setup.format, setup.life, options.autopay);
    cx.emit_with(&ev, &[])?;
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
    (0..r.slots.len())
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
        let state = Xoshiro256::from_bytes(cx.g.regions().rng)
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
        pc::PLAYING => {
            push_next_turn(cx, f.at as usize)?;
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
    let live = cx.live_mask();
    let b = cx.batch()?;
    let start = seating(cx, n)?;
    cx.emit_with(
        &Event::chance(b, Purpose::Seating, n as u32, start, C::FLAG),
        &[],
    )?;
    let format =
        cx.g.regions()
            .seat_fields
            .get(HEADER_FORMAT)
            .copied()
            .unwrap_or(0);
    // The deal's `GameSetup` keeps the options the setup chose.
    let autopay = super::cast::autopay_on(cx.g);
    cx.emit_with(&game_setup(b, n, start as u8, format, 0, autopay), &[])?;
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
    Ok(Flow::Continue)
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
        None => {
            // Neon-218 F6: the mulligan bytes do not outlive the stage.
            cx.set(at + KEPT, 2, 0)?;
            cx.set(at + MULL, 1, 0)?;
            cx.set_pc(f.at, pc::PLAYING)?;
            Ok(Flow::Continue)
        }
    }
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
            let from = if turn_no == 0 { last } else { last + 1 };
            let s = live_from(from % n.max(1), live, n).unwrap_or(last);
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
        let spec = super::choose::Spec {
            kind: super::choose::kind::HAND,
            seat: d.seat,
            min: bottom,
            max: bottom,
            apnap: false,
            dest: f.at,
            reg: 0,
        };
        super::choose::push(cx, &spec)?;
    }
    Ok(())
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

/// The rows of one departure (13 "Leave", CR 800.4a), staged into a
/// caller's buffer: the caller proposes them as one event batch through
/// `act`, alone or after rows of its own (the `Sba` pass, `LOSE_GAME`).
struct Rows<'o> {
    out: &'o mut [Event],
    n: usize,
}

impl Rows<'_> {
    fn push(&mut self, ev: Event) -> Result<(), StepError> {
        let n = self.n;
        let row =
            self.out
                .get_mut(n)
                .ok_or(StepError::Stall(gx_state::journal::CapacityExceeded {
                    what: gx_state::journal::Capacity::Record,
                    need: n as u32 + 1,
                    free: n as u32,
                }))?;
        *row = ev;
        self.n += 1;
        Ok(())
    }
}

/// Whether bit `i` of slot bitset `set` is set (a short set has none).
fn in_set(set: &[u8], i: usize) -> bool {
    set.get(i / 8).is_some_and(|b| b & (1 << (i % 8)) != 0)
}

/// Whether seat `s` is in seat mask `mask`.
fn seat_in(mask: u8, s: u8) -> bool {
    s < 8 && mask & (1 << s) != 0
}

/// The seats a `ce` record's layer-2 parts give control to (CR 613.1b):
/// a part's seat operand, its `regs` seat, or the effect's controller. The
/// record's parts run from its first part to the routine's last (06).
fn grantees(
    prog: &dyn gx_view::ce::part::Program,
    routine: u16,
    part: u8,
    ctl: u8,
    regs: [i16; 3],
) -> u8 {
    use gx_view::ce::part::{Op, Part};
    (0..8u8)
        .map_while(|i| prog.part(routine, part.wrapping_add(i)))
        .filter(|p| p.op == Op::Control)
        .fold(0u8, |m, p| {
            let seat = match (p.from_regs, p.arg) {
                (true, _) => regs[0] as u8,
                (false, Part::EFFECT_CONTROLLER) => ctl,
                (false, a) => a as u8,
            };
            m | 1u8.checked_shl(u32::from(seat)).unwrap_or(0)
        })
}

/// Stages the rows of seats `mask` leaving the game (13 "Leave", CR
/// 800.4a's steps in rule order): `SeatLeaves`; every object a leaver owns
/// ceases to exist, from any zone, the stack included (`ZoneMove` cause
/// `Cease`); every `ce` record that gives a leaver control ends (`CeEnd`);
/// every object a leaver still controls but does not own is exiled (cause
/// `Leave`), or ceases to exist when it is not a card (a token or a copy on
/// the stack); every pending trigger a leaver controls is dropped
/// (`TriggerPut` drop, 800.4d). Slots in `skip` (moved by rows the caller
/// staged before) are left alone. Returns the rows written into `out`.
///
/// An object counts as still controlled when its layer-2 controller and
/// the store's controller are both leavers: control a `ce` record gave a
/// leaver ends with the record, and the object returns (the known
/// approximation: an older record giving it to a live seat is not walked).
pub fn stage_leave<G: GameStore>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut gx_view::derive::PullCx<'_>,
    mask: u8,
    skip: &[u8],
    out: &mut [Event],
) -> Result<usize, StepError> {
    pcx.pull(&*g, d, gx_view::derive::ViewId::Chars)
        .map_err(|_| StepError::Derive)?;
    let mut rows = Rows { out, n: 0 };
    rows.push(Event::new(EventKind::SeatLeaves, 0).with_b(u32::from(mask)))?;
    let lv = Leavers { mask, skip };
    lv.owned(g, &mut rows)?;
    lv.control_ends(g, pcx.prog, &mut rows)?;
    lv.controlled(g, d, &mut rows)?;
    lv.pending(g, &mut rows)?;
    Ok(rows.n)
}

/// The leaving seats and the slots the caller's rows already move.
struct Leavers<'s> {
    mask: u8,
    skip: &'s [u8],
}

fn obj_u32(i: usize, incarnation: u16) -> u32 {
    ObjRef {
        slot: i as u16,
        incarnation,
    }
    .to_u32()
}

fn word_used(free: &[u32], i: usize) -> bool {
    free.get(i / 32).is_some_and(|w| w & (1 << (i % 32)) == 0)
}

impl Leavers<'_> {
    fn here(&self, s: &gx_state::store::d01_store_identity_zones::Slot, i: usize) -> bool {
        s.zone != zone::NONE && !in_set(self.skip, i)
    }

    /// 800.4a, first step: every object a leaver owns ceases to exist.
    fn owned<G: GameStore>(&self, g: &G, rows: &mut Rows<'_>) -> Result<(), StepError> {
        let f = g.facts();
        let gone = pack_dest(zone::NONE, Pos::Top);
        for (i, s) in f.slots.iter().enumerate() {
            if self.here(s, i) && seat_in(self.mask, s.owner()) {
                rows.push(Event::zone_move(
                    0,
                    obj_u32(i, s.incarnation),
                    gone,
                    Cause::Cease,
                ))?;
            }
        }
        Ok(())
    }

    /// 800.4a, second step: every `ce` record giving a leaver control ends.
    fn control_ends<G: GameStore>(
        &self,
        g: &G,
        prog: &dyn gx_view::ce::part::Program,
        rows: &mut Rows<'_>,
    ) -> Result<(), StepError> {
        let f = g.facts();
        for (k, rec) in f.ce.iter().enumerate() {
            if word_used(f.ce_free, k)
                && grantees(prog, rec.routine, rec.part, rec.controller(), rec.regs) & self.mask
                    != 0
            {
                rows.push(Event::new(EventKind::CeEnd, 0).with_c(k as u32))?;
            }
        }
        Ok(())
    }

    /// 800.4a, third step: what a leaver still controls is exiled, or
    /// ceases to exist when it is a token or copy on the stack.
    fn controlled<G: GameStore>(
        &self,
        g: &G,
        d: &G::Derived,
        rows: &mut Rows<'_>,
    ) -> Result<(), StepError> {
        use gx_view::derive::Buffer;
        let f = g.facts();
        let v = d.view();
        let exile = pack_dest(zone::exile(f.n), Pos::Top);
        let gone = pack_dest(zone::NONE, Pos::Top);
        for (i, s) in f.slots.iter().enumerate() {
            if !self.here(s, i) || seat_in(self.mask, s.owner()) {
                continue;
            }
            let ctl = gx_view::chars::get(&v, i).map_or(s.controller(), |e| e.controller());
            if !(seat_in(self.mask, ctl) && seat_in(self.mask, s.controller())) {
                continue;
            }
            let not_card = s.zone == zone::stack(f.n)
                && s.status & (zone::status::TOKEN | zone::status::COPY) != 0;
            let (to, cause) = if not_card {
                (gone, Cause::Cease)
            } else {
                (exile, Cause::Leave)
            };
            rows.push(Event::zone_move(0, obj_u32(i, s.incarnation), to, cause))?;
        }
        Ok(())
    }

    /// 800.4a, last step (800.4d): pending triggers a leaver controls are dropped.
    fn pending<G: GameStore>(&self, g: &mut G, rows: &mut Rows<'_>) -> Result<(), StepError> {
        let r = g.regions();
        for (i, p) in r.pending.iter().enumerate() {
            if word_used(r.pending_free, i) && seat_in(self.mask, p.controller & 15) {
                rows.push(
                    Event::new(EventKind::TriggerPut, 0)
                        .with_c(i as u32)
                        .with_cause(gx_state::event::emit::trig_put::DROP),
                )?;
            }
        }
        Ok(())
    }
}

/// The `GameOver` row once seats `rest` are all that remain (CR 104.2a: the
/// last seat wins; 104.4a: none left is a draw), else none.
pub fn game_over_row(rest: u8) -> Option<Event> {
    (rest.count_ones() <= 1).then(|| Event::new(EventKind::GameOver, 0).with_b(u32::from(rest)))
}

/// Seats `mask` leave the game on their own (a concession, CR 104.3a, or
/// any loss outside the `Sba` pass): [`stage_leave`]'s rows, then
/// `GameOver` when at most one seat remains (104.2a, 104.4a), as one event
/// batch through `act`. Seats already gone are ignored; a game already over
/// or a mask of none writes nothing. Returns whether a batch was proposed.
pub fn leave<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mask: u8,
) -> Result<bool, StepError> {
    let live = cx.live_mask();
    let mask = mask & live;
    let flags = {
        let r = cx.g.regions();
        r.seat_fields
            .get(offset_of!(
                gx_state::store::d13_multiplayer::SeatHeader,
                flags
            ))
            .copied()
            .unwrap_or(0)
    };
    if mask == 0 || flags & super::GAME_OVER_FLAG != 0 {
        return Ok(false);
    }
    let env = &mut *cx.env;
    let mut n = stage_leave(cx.g, cx.d, &mut env.derive, mask, &[], env.staged)?;
    if let Some(ev) = game_over_row(live & !mask) {
        let mut rows = Rows { out: env.staged, n };
        rows.push(ev)?;
        n = rows.n;
    }
    let rows = env.staged.get(..n).ok_or(StepError::Derive)?;
    match crate::act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, rows, &[], &[]) {
        Ok(_) => Ok(true),
        Err(e) => Err(act_error(e)),
    }
}

/// `act`'s error as a step error (as the `Sba` pass maps it).
pub(super) fn act_error(e: crate::act::ActError) -> StepError {
    use crate::act::ActError;
    match e {
        ActError::Frame(e) => e,
        ActError::Replace(_) => StepError::Derive,
        ActError::Emit { err, .. } | ActError::Batch(err) => err.into(),
        ActError::Trigger(t) => crate::trigger::step_error(t),
    }
}
