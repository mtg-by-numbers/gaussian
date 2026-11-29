//! `gx-core::control::turn`: Turn (CR 500 to 514).
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//! Rules: [500 to 505](../../../../docs/rules/500-505-turn-beginning-main.md).
//!
//! The `Game` frame pushes each `Turn` at pc 0 with `turn_no`, `active` and
//! flags bit 0 for an extra turn (CR 500.7). The handler emits `TurnBegin`,
//! then walks the turn plan: each time it is the top frame it picks the next
//! entry and pushes one `Step` frame for it ([`super::step`]); with nothing
//! left it pops itself and `Game` pushes the next turn.
//!
//! **Plan walk.** The base list is [`step::BASE`] (CR 500.1). After a step
//! or an inserted entry completes, the inserted entries (`AddStep`, CR 500.8
//! to 500.10) placed after it run first, newest first; an entry with
//! [`step::PHASE`] set runs every step of that phase. Then the next base
//! step. The plan's skip bits (500.11) drop the next untap, upkeep, draw or
//! combat phase, or the next turn, and are cleared as they are used.
//! Declare blockers and combat damage are skipped when no creature attacks
//! (508.8); the starting seat skips the first draw at two seats (103.8a).
//!
//! **Position.** The frame's `pc` holds the next base index (low byte) and
//! the last completed entry (high byte: a step id, [`ENTRY`] plus an
//! inserted index, or [`LAST_NONE`]). Its two reserve bytes hold the mask of
//! inserted entries already run (low) and the phase entry in progress (high:
//! entry index + 1 in the high nibble, next step offset in the low). Flags
//! bit 1 marks `TurnBegin` done. 04-frame-turn.toml names none of these
//! (handoff, doc conflicts).

use core::mem::offset_of;

use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d04_control_stack::{FrameGame, FrameHeader, FrameTurn};

use super::step::{self, BASE, PHASE, id, steps_of};
use super::{Ctx, Flow, FrameRef, GameStore, StepError, priority};

const ACTIVE: usize = offset_of!(FrameTurn, active);
const FLAGS: usize = offset_of!(FrameTurn, flags);
const RESERVE: usize = offset_of!(FrameTurn, reserve);
const TURN_NO: usize = offset_of!(FrameTurn, turn_no);

/// `Turn` frame flag bits (04-frame-turn.toml `flags`).
pub mod flag {
    /// An extra turn taken from the plan's queue (CR 500.7).
    pub const EXTRA: u8 = 1;
    /// `TurnBegin` has been emitted.
    pub const BEGUN: u8 = 2;
}

/// The turn plan's skip bits (`SkipNext` operand, CR 500.11).
pub mod skip {
    /// The next untap step.
    pub const UNTAP: u8 = 0;
    /// The next upkeep step.
    pub const UPKEEP: u8 = 1;
    /// The next draw step.
    pub const DRAW: u8 = 2;
    /// The next combat phase.
    pub const COMBAT: u8 = 3;
    /// The next turn.
    pub const TURN: u8 = 4;
}

/// The position's "last completed" byte before any step has run.
pub const LAST_NONE: u8 = 0xFF;
/// The position's "last completed" byte for inserted entry `e` is `ENTRY | e`.
pub const ENTRY: u8 = 0x40;

/// Where the walk is (the frame's `pc` and reserve bytes).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pos {
    /// Index of the next base step.
    pub base: u8,
    /// The last completed entry.
    pub last: u8,
    /// Inserted entries already run (bit per entry).
    pub done: u8,
    /// The phase entry in progress: `(e + 1) << 4 | next step offset`, or 0.
    pub prog: u8,
}

/// The turn plan as the walk reads it.
#[derive(Clone, Copy, Debug)]
pub struct Plan {
    /// Skip bits (CR 500.11).
    pub skips: u8,
    /// Inserted entries in use.
    pub n_ins: u8,
    /// Inserted entries: step or phase id, then the id it follows.
    pub inserted: [u8; 16],
    /// CR 103.8a: this turn skips its draw step.
    pub no_first_draw: bool,
    /// CR 508.8: whether any creature attacks this combat.
    pub attackers: bool,
}

/// What the walk does next.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Next {
    /// Push a `Step` frame for this step id.
    Push(u8),
    /// A skip bit was used: clear it, then walk on.
    Skip(u8),
    /// The turn is over.
    End,
}

fn ins(p: &Plan, e: u8) -> (u8, u8) {
    let i = 2 * e as usize;
    (
        p.inserted.get(i).copied().unwrap_or(0),
        p.inserted.get(i + 1).copied().unwrap_or(0),
    )
}

/// The ids that completing `last` completes: a step, and its phase when it
/// is the phase's last step; or an inserted entry's own id.
fn ids(last: u8, p: &Plan) -> [u8; 2] {
    if last == LAST_NONE {
        return [LAST_NONE; 2];
    }
    if last & ENTRY != 0 {
        return [ins(p, last & 7).0, LAST_NONE];
    }
    let ph = step::phase_of(last);
    let closes = steps_of(ph).1 == last;
    [last, if closes { PHASE | ph } else { LAST_NONE }]
}

fn after_done_entry(after: u8, pos: &Pos, p: &Plan) -> bool {
    (0..p.n_ins.min(8)).any(|j| pos.done & (1 << j) != 0 && ins(p, j).0 == after)
}

/// The next inserted entry to run: newest first among those after the last
/// completed entry, else newest among those after the last base step or an
/// entry already run (CR 500.8, 500.9).
pub fn pick(pos: &Pos, p: &Plan) -> Option<u8> {
    let near = ids(pos.last, p);
    let base_last = pos
        .base
        .checked_sub(1)
        .and_then(|i| BASE.get(i as usize).copied())
        .map_or([LAST_NONE; 2], |s| ids(s, p));
    let mut any = None;
    for e in (0..p.n_ins.min(8)).rev() {
        if pos.done & (1 << e) != 0 {
            continue;
        }
        let after = ins(p, e).1;
        if after != LAST_NONE && near.contains(&after) {
            return Some(e);
        }
        let eligible = base_last.contains(&after) || after_done_entry(after, pos, p);
        if any.is_none() && after != LAST_NONE && eligible {
            any = Some(e);
        }
    }
    any
}

/// Whether step `s` is dropped without a skip bit: 508.8 (no attackers) and
/// 103.8a (first draw at two seats).
fn dropped(s: u8, p: &Plan) -> bool {
    match s {
        id::BLOCKERS | id::DAMAGE => !p.attackers,
        id::DRAW => p.no_first_draw,
        _ => false,
    }
}

/// The skip bit that drops base step `s`, if set (CR 500.11).
fn skip_bit(s: u8, p: &Plan) -> Option<u8> {
    let bit = match s {
        id::UNTAP => skip::UNTAP,
        id::UPKEEP => skip::UPKEEP,
        id::DRAW => skip::DRAW,
        id::BEGIN_COMBAT => skip::COMBAT,
        _ => return None,
    };
    (p.skips & (1 << bit) != 0).then_some(bit)
}

/// Steps through a phase entry in progress; `Some` when it yields a step.
fn phase_step(pos: &mut Pos, p: &Plan) -> Option<u8> {
    let e = (pos.prog >> 4).wrapping_sub(1) & 7;
    let (first, last) = steps_of(ins(p, e).0 & !PHASE);
    loop {
        let s = first + (pos.prog & 0xf);
        if s > last {
            pos.prog = 0;
            pos.last = ENTRY | e;
            return None;
        }
        pos.prog += 1;
        if p.attackers || !matches!(s, id::BLOCKERS | id::DAMAGE) {
            return Some(s);
        }
    }
}

/// One move of the plan walk (pure: reads `p`, advances `pos`).
pub fn plan_next(pos: &mut Pos, p: &Plan) -> Next {
    for _ in 0..64 {
        if pos.prog != 0 {
            if let Some(s) = phase_step(pos, p) {
                return Next::Push(s);
            }
            continue;
        }
        if let Some(e) = pick(pos, p) {
            pos.done |= 1 << e;
            let entry = ins(p, e).0;
            if entry & PHASE != 0 {
                pos.prog = (e + 1) << 4;
                continue;
            }
            pos.last = ENTRY | e;
            return Next::Push(entry);
        }
        let Some(&s) = BASE.get(pos.base as usize) else {
            return Next::End;
        };
        pos.base += 1;
        pos.last = s;
        if let Some(bit) = skip_bit(s, p) {
            if bit == skip::COMBAT {
                pos.base = id::MAIN2;
                pos.last = id::END_COMBAT;
            }
            return Next::Skip(bit);
        }
        if !dropped(s, p) {
            return Next::Push(s);
        }
    }
    Next::End
}

fn read_pos<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Pos {
    let r = cx.read(f.at as usize + RESERVE, 2) as u16;
    Pos {
        base: (f.pc & 0xff) as u8,
        last: (f.pc >> 8) as u8,
        done: (r & 0xff) as u8,
        prog: (r >> 8) as u8,
    }
}

fn write_pos<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    old: Pos,
    pos: Pos,
) -> Result<(), StepError> {
    if (old.base, old.last) != (pos.base, pos.last) {
        cx.set_pc(f.at, pos.base as u16 | (pos.last as u16) << 8)?;
    }
    if (old.done, old.prog) != (pos.done, pos.prog) {
        let v = pos.done as u64 | (pos.prog as u64) << 8;
        cx.set(f.at as usize + RESERVE, 2, v)?;
    }
    Ok(())
}

fn read_plan<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Plan {
    let turn_no = cx.read(f.at as usize + TURN_NO, 4) as u32;
    let seat = cx.read(f.at as usize + ACTIVE, 1) as usize;
    let two = cx.seats() == 2;
    let attackers = step::attackers_declared(cx.g);
    let r = cx.g.regions();
    let t = &*r.turn_plan;
    Plan {
        // The active seat's own skips (CR 500.11: "skip your next ...").
        skips: t.skips.get(seat).copied().unwrap_or(0),
        n_ins: t.n_ins(),
        inserted: t.inserted,
        no_first_draw: two && turn_no == 1,
        attackers,
    }
}

fn clear_skip<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bit: u8,
) -> Result<(), StepError> {
    let b = cx.batch()?;
    let ev = Event::new(K::SkipNext, b)
        .with_seat(seat)
        .with_c(bit as u32)
        .with_flags(1);
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// Starts the turn: `TurnBegin` (CR 500.1, 500.7). A set skip-turn bit
/// (500.11) drops an ordinary turn instead: the bit clears and the frame
/// passes to the next live seat in turn order, as though the skipped turn
/// did not exist (no `TurnBegin`, the turn number unchanged).
fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    fl: u8,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let seat = cx.read(at + ACTIVE, 1) as u8;
    let extra = fl & flag::EXTRA != 0;
    let skips =
        cx.g.regions()
            .turn_plan
            .skips
            .get(seat as usize)
            .copied()
            .unwrap_or(0);
    if !extra && skips & (1 << skip::TURN) != 0 {
        clear_skip(cx, seat, skip::TURN)?;
        let live = cx.live_mask();
        let n = cx.seats();
        cx.set(at + ACTIVE, 1, priority::next_live(seat, live, n) as u64)?;
        return Ok(Flow::Continue);
    }
    let b = cx.batch()?;
    let ev = Event::new(K::TurnBegin, b)
        .with_seat(seat)
        .with_flags(fl & flag::EXTRA);
    cx.emit_with(&ev, &[])?;
    cx.set(at + FLAGS, 1, (fl | flag::BEGUN) as u64)?;
    cx.set_pc(f.at, (LAST_NONE as u16) << 8)?;
    Ok(Flow::Continue)
}

/// The `Turn` frame's handler.
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let fl = cx.read(f.at as usize + FLAGS, 1) as u8;
    if fl & flag::BEGUN == 0 {
        return begin(cx, f, fl);
    }
    let old = read_pos(cx, f);
    let mut pos = old;
    let seat = cx.read(f.at as usize + ACTIVE, 1) as u8;
    for _ in 0..8 {
        let p = read_plan(cx, f);
        match plan_next(&mut pos, &p) {
            Next::Push(s) => {
                write_pos(cx, f, old, pos)?;
                step::push(cx, s)?;
                return Ok(Flow::Continue);
            }
            Next::Skip(bit) => clear_skip(cx, seat, bit)?,
            Next::End => {
                cx.pop()?;
                return Ok(Flow::Continue);
            }
        }
    }
    Err(StepError::BadFrame(f.at))
}

/// Enters a game mid-turn, for hosts that write a position directly (a
/// scenario's `turn` and `priority` lines, 16): pushes a `Game` frame at
/// `game::pc::PLAYING` (starting seat = the plan's active seat), a begun
/// `Turn` frame for the plan's turn number and active seat positioned just
/// after `step`, and that step's `Step` frame with its turn-based actions
/// treated as done, so the next `step` gives priority (or ends the step,
/// for untap and cleanup). The store must have no frames.
pub fn enter<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    step_id: u8,
) -> Result<(), StepError> {
    if cx.g.regions().control.depth != 0 {
        return Err(StepError::Started);
    }
    let base = BASE
        .iter()
        .position(|&s| s == step_id)
        .ok_or(StepError::BadSetup)?;
    let (turn_no, active) = {
        let r = cx.g.regions();
        (r.turn_plan.turn_no.max(1), r.turn_plan.active)
    };
    let h = FrameHeader::SIZE;
    let mut game = [0u8; FrameGame::SIZE - FrameHeader::SIZE];
    let gs = offset_of!(FrameGame, start) - h;
    if let Some(b) = game.get_mut(gs) {
        *b = active;
    }
    cx.push(super::FrameKind::Game, super::game::pc::PLAYING, &game)?;
    let mut body = [0u8; FrameTurn::SIZE - FrameHeader::SIZE];
    if let Some(b) = body.get_mut(TURN_NO - h..TURN_NO - h + 4) {
        b.copy_from_slice(&turn_no.to_le_bytes());
    }
    if let Some(b) = body.get_mut(ACTIVE - h) {
        *b = active;
    }
    if let Some(b) = body.get_mut(FLAGS - h) {
        *b = flag::BEGUN;
    }
    let pc = (base as u16 + 1) | (step_id as u16) << 8;
    cx.push(super::FrameKind::Turn, pc, &body)?;
    let at = step::push(cx, step_id)?;
    cx.set_pc(at, step::pc::PRIORITY)
}
