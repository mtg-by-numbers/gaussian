//! `gx-core::control::game`: Game: start, mulligan, end, departures.
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//! Rules: [100 to 105](../../../../docs/rules/100-105-general.md).
//!
//! The `Game` frame is always the bottom frame. Its `pc` walks four stages:
//!
//! | pc | stage | does |
//! |---|---|---|
//! | [`pc::DEAL`] | deal | starting seat by a `Chance` (CR 103.1), every library shuffled (103.3), seven cards drawn (103.5) |
//! | [`pc::MULLIGAN`] | mulligans | one keep-or-mulligan decision per seat in turn order from the starting seat, round after round (103.5) |
//! | [`pc::PLAYING`] | turns | whenever `Game` is the top frame, pushes the next `Turn` frame (103.8, 500.7) |
//!
//! [`start`] runs before the first `step`: it pushes the frame, brings every
//! deck card into its owner's library (`ZoneMove` cause `Create`, CR 103.2)
//! and sets each seat's starting life (103.4). All writes go through `emit`.
//!
//! The frame's two reserve bytes hold the mulligan stage's kept-seat mask
//! (low byte) and cursor (high byte); 04-frame-game.toml names neither (doc
//! conflict in the handoff).

use core::mem::offset_of;

use gx_state::event::{EmitStore, Event, Purpose, SourceFlag};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::{ChanceSource, Rng, Xoshiro256};
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::{FrameGame, FrameHeader, FrameTurn};
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::{Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, StepError};
use crate::legal::{Sink, class, class_of, code};

/// The `Game` frame's stages (its header `pc`).
pub mod pc {
    /// Choose the starting seat, shuffle, draw opening hands.
    pub const DEAL: u16 = 0;
    /// Keep-or-mulligan decisions.
    pub const MULLIGAN: u16 = 1;
    /// Turns: push the next `Turn` frame whenever `Game` is on top.
    pub const PLAYING: u16 = 2;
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
    /// One deck per seat, in seat order: card ids, top of the library first
    /// (shuffled at deal, CR 103.3).
    pub decks: &'a [&'a [u16]],
    /// Starting life (CR 103.4; the format row's number).
    pub life: u32,
}

/// Starts a game: pushes the `Game` frame at [`pc::DEAL`], creates every
/// deck card in its owner's library and sets starting life. The store's
/// generator must be seeded (the deal draws from it). A store that already
/// has frames is refused.
pub fn start<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    cx: &mut Ctx<'_, J, L, G>,
    setup: &Setup<'_>,
) -> Result<(), StepError> {
    let n = cx.seats();
    if cx.g.regions().control.depth != 0 {
        return Err(StepError::Started);
    }
    if setup.decks.len() != n {
        return Err(StepError::BadSetup);
    }
    cx.push(FrameKind::Game, pc::DEAL, &[])?;
    let b = cx.batch()?;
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
        if setup.life > 0 {
            cx.emit_with(&Event::gain_life(b, s as u8, setup.life, 0), &[])?;
        }
    }
    Ok(())
}

fn no_slot() -> StepError {
    super::stall(gx_state::journal::CapacityExceeded {
        what: gx_state::journal::Capacity::Record,
        need: 1,
        free: 0,
    });
    StepError::NoSlot
}

fn free_slot<G: EmitStore>(g: &mut G) -> Option<u16> {
    let r = g.regions();
    (0..r.slots.len())
        .find(|&i| zone::bit(r.free, i))
        .map(|i| i as u16)
}

/// Whether the game has begun turns (the bottom `Game` frame is at
/// [`pc::PLAYING`]); before that a lone live seat does not end the game.
pub fn begun<J: Journal, L: FullLog + ?Sized, G: EmitStore>(cx: &mut Ctx<'_, J, L, G>) -> bool {
    cx.frame(0)
        .is_some_and(|f| f.kind == FrameKind::Game && f.pc >= pc::PLAYING)
}

fn top_of_library<G: EmitStore>(g: &mut G, s: usize) -> u32 {
    let r = g.regions();
    let top = zone::segment(r.order, r.zones, r.index, zone::library(s))
        .first()
        .copied();
    top.map_or(0, |slot| {
        ObjRef {
            slot,
            incarnation: r.slots[slot as usize].incarnation,
        }
        .to_u32()
    })
}

fn draw_hand<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    cx: &mut Ctx<'_, J, L, G>,
    b: u16,
    s: usize,
) -> Result<(), StepError> {
    for _ in 0..OPENING_HAND {
        let top = top_of_library(cx.g, s);
        cx.emit_with(&Event::draw(b, s as u8, top), &[])?;
    }
    Ok(())
}

fn shuffle<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    cx: &mut Ctx<'_, J, L, G>,
    b: u16,
    s: usize,
) -> Result<(), StepError> {
    cx.emit_with(&Event::shuffle(b, s as u8, 0, SourceFlag::Rng), &[])?;
    Ok(())
}

/// The `Game` frame's handler.
pub fn run<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    cx: &mut Ctx<'_, J, L, G>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    match f.pc {
        pc::DEAL => {
            let n = cx.seats();
            let live = cx.live_mask();
            let b = cx.batch()?;
            // CR 103.1: a random seat. The generator is read from a copy and
            // the fold checks the same value (03 "Randomness").
            let state = {
                let r = cx.g.regions();
                Xoshiro256::from_bytes(r.rng)
            }
            .ok_or(StepError::Emit(gx_state::event::EmitError::Unseeded))?;
            let start = Rng::new(state)
                .chance(Purpose::Seating, n as u32)
                .map_err(|_| StepError::BadSetup)?;
            cx.emit_with(
                &Event::chance(b, Purpose::Seating, n as u32, start, SourceFlag::Rng),
                &[],
            )?;
            cx.set(at + START, 1, start as u64)?;
            for s in 0..n {
                if live & (1 << s) != 0 {
                    shuffle(cx, b, s)?;
                    draw_hand(cx, b, s)?;
                }
            }
            cx.set_pc(f.at, pc::MULLIGAN)?;
            Ok(Flow::Continue)
        }
        pc::MULLIGAN => {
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
                    cx.set_pc(f.at, pc::PLAYING)?;
                    Ok(Flow::Continue)
                }
            }
        }
        pc::PLAYING => {
            push_next_turn(cx, at)?;
            Ok(Flow::Continue)
        }
        _ => Err(StepError::BadFrame(f.at)),
    }
}

/// Pushes the next `Turn` frame (CR 103.8, 500.7): the newest queued extra
/// turn's seat, else the next live seat after the turn plan's active seat in
/// seat order, else (the first turn) the starting seat. The frame carries the
/// turn number the turn plan will hold after its `TurnBegin`, and its flags
/// bit 0 marks an extra turn; the `Turn` handler emits `TurnBegin`.
fn push_next_turn<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    cx: &mut Ctx<'_, J, L, G>,
    at: usize,
) -> Result<(), StepError> {
    let n = cx.seats();
    let live = cx.live_mask();
    let start = cx.read(at + START, 1) as u8;
    let (turn_no, active, extra) = {
        let r = cx.g.regions();
        let p = &*r.turn_plan;
        let extra = (p.n_extra() > 0).then_some(p.extra_turns[0]);
        (p.turn_no, p.active, extra)
    };
    let (seat, flags) = match extra {
        Some(s) => (s, 1u8),
        None if turn_no == 0 => (start, 0),
        None => {
            let next = (1..=n)
                .map(|k| (active as usize + k) % n)
                .find(|&s| live & (1 << s) != 0)
                .unwrap_or(active as usize);
            (next as u8, 0)
        }
    };
    let mut body = [0u8; FrameTurn::SIZE - FrameHeader::SIZE];
    let h = FrameHeader::SIZE;
    let t = offset_of!(FrameTurn, turn_no) - h;
    body[t..t + 4].copy_from_slice(&turn_no.wrapping_add(1).to_le_bytes());
    body[offset_of!(FrameTurn, active) - h] = seat;
    body[offset_of!(FrameTurn, flags) - h] = flags;
    cx.push(FrameKind::Turn, 0, &body)?;
    Ok(())
}

/// Answers the `Game` frame's mulligan decision (CR 103.5): keep marks the
/// seat kept; a mulligan puts the hand on the bottom of the library, shuffles
/// and draws seven. Either moves the cursor to the next seat.
pub fn resume<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    cx: &mut Ctx<'_, J, L, G>,
    f: FrameRef,
    d: Decision,
    action: u32,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let s = d.seat as usize;
    let w = cx.read(at + KEPT, 2) as u16;
    let (mut kept, cur) = ((w & 0xff) as u8, (w >> 8) as u8);
    match class_of(action) {
        class::KEEP => kept |= 1 << s,
        class::MULLIGAN => {
            let b = cx.batch()?;
            loop {
                let first = {
                    let r = cx.g.regions();
                    zone::segment(r.order, r.zones, r.index, zone::hand(s))
                        .first()
                        .map(|&slot| ObjRef {
                            slot,
                            incarnation: r.slots[slot as usize].incarnation,
                        })
                };
                let Some(o) = first else { break };
                let ev = Event::zone_move(
                    b,
                    o.to_u32(),
                    pack_dest(zone::library(s), Pos::Bottom),
                    Cause::Effect,
                );
                cx.emit_with(&ev, &[])?;
            }
            shuffle(cx, b, s)?;
            draw_hand(cx, b, s)?;
        }
        _ => return Err(StepError::OutOfRange),
    }
    cx.set(at + KEPT, 2, (kept as u16 | (cur as u16 + 1) << 8) as u64)?;
    Ok(())
}

/// The mulligan decision's legal list, in canonical order: keep, then
/// mulligan while fewer than [`MAX_MULLIGANS`] rounds have passed.
pub fn enumerate<G: EmitStore>(g: &mut G, f: FrameRef, kind: DecisionKind, sink: &mut Sink) {
    if kind != DecisionKind::Mulligan {
        return;
    }
    let round = g.regions().frames[f.at as usize + MULL];
    if !sink.push(code(class::KEEP, 0)) {
        return;
    }
    if round < MAX_MULLIGANS {
        sink.push(code(class::MULLIGAN, 0));
    }
}
