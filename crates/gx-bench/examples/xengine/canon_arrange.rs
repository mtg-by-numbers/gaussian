//! Scry and surveil as the contract's `ARRANGE` sequence (CR 701.22, 701.25;
//! `gx_oracle::canon`, section "Arrange, division and unless").
//!
//! The engine asks a scry or surveil as native `LIBRARY` choices: one pick of
//! the cards that leave the top (to the bottom for a scry, into the graveyard
//! for a surveil) and then one ordering pick per position of each end that
//! holds two or more cards. The contract poses the same ask as two phases:
//!
//! 1. one decision per card in ascending canonical ref, its options the
//!    destinations it may take (`TOP`, and `BOTTOM` or `GRAVEYARD`), a forced
//!    destination elided (grain rule 3);
//! 2. one `NEXT_ON_TOP` decision per position of the cards sent `TOP`, the last
//!    position elided.
//!
//! `purpose` is 0 and the owner of the card is in `flags`, as the Go driver's
//! `arrange` encodes it. The answers are collected first and only then
//! replayed as the engine's own picks, `DONE` and orderings, the way
//! `canon_attackers.rs` replays a declaration. The contract names no order for
//! the cards a scry sends to the bottom: they keep the order they had from the
//! top, which is the engine's own default for an ordering it is not asked.

use core::mem::offset_of;

use gx_core::control::resolve::effect_of;
use gx_core::control::{Decision, DecisionKind, FrameKind, Outcome, StepError, Topic, frame_at};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::{act, kind, owner_flag, pack};
use gx_oracle::trace::ExceptionClass;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::event::EmitStore;
use gx_state::store::d04_control_stack::{FrameChoose, FrameResolve};
use gx_state::store::{self, ObjRef};
use gx_state::zone;
use gx_view::ce::part::Program;

use super::{Cand, CanonSession};

/// Whether the first answer is in, by the scry state word the engine keeps in the `Resolve`
/// frame's `aux` (`exec::library::scry::State`, its second byte is no number until then). Only a
/// first ask is posed as an `ARRANGE`.
const fn ordering(aux: u32) -> bool {
    aux >> 8 & 0xff != 0xff
}

/// `SEARCH`'s look flag (`exec::library::SEARCH_LOOK`) and `MOVE_SET` zones (`m1p_look.rs`).
const SEARCH_LOOK: u16 = 0x8000;
const MOVE_TOP: u16 = 0;
const MOVE_GRAVEYARD: u16 = 3;
const MOVE_BOTTOM_CHOSEN: u16 = 256;
const MOVE_BOTTOM_RANDOM: u16 = 4 << 8;

/// One card of the ask: its canonical ref, library slot and owner flag.
#[derive(Clone, Copy)]
struct Row {
    r: u16,
    slot: u16,
    own: u8,
}

/// Which destinations the card with `rest` cards still to ask after it may
/// take, when `away` cards already leave and the engine takes `min..=max` of
/// them away: `(top, leave)`. A destination the bounds force is the only one
/// true, and is elided (grain rule 3).
pub(super) const fn destinations(away: usize, rest: usize, min: usize, max: usize) -> (bool, bool) {
    (away + rest >= min, away < max)
}

/// Which kind of library arrangement posed the decision.
#[derive(Clone, Copy)]
enum ArrangeKind {
    Scry,
    Surveil,
    /// `LookArrange` splitting top picks (`s0`) against `BOTTOM`/`GRAVEYARD` (`s1`).
    LookTop(u8, Option<u16>),
}

/// Where a `LIBRARY` decision of the `Resolve` frame below it stands.
struct Scry {
    /// The posing `Resolve` frame.
    at: u16,
    kind: ArrangeKind,
    ordering: bool,
    min: usize,
    max: usize,
}

fn op_at(ops: &[gx_prog::op::d02_ir_program_filters::Op], i: usize) -> Option<Instr> {
    ops.get(i).and_then(|&w| Instr::decode(w).ok())
}

/// `LookArrange` top-vs-bottom/graveyard (`ARRANGE`) or single-top optional move (`YES`/`NO`).
fn look_ask(
    ops: &[gx_prog::op::d02_ir_program_filters::Op],
    pc: usize,
    opt1: bool,
) -> Option<LibAsk> {
    let (p1, p2) = (pc.checked_sub(1)?, pc.checked_sub(2)?);
    let is_look = matches!(
        (op_at(ops, p2), op_at(ops, p1)),
        (
            Some(Instr { op: Opcode::Load, args: [Arg::Reg(a), Arg::Imm(v), _] }),
            Some(Instr { op: Opcode::Search, args: [Arg::Reg(b), _, _] }),
        ) if a == b && v & SEARCH_LOOK != 0
    );
    if !is_look {
        return None;
    }
    let mv = |i, s, z| {
        op_at(ops, i).is_some_and(|x| {
            x.op == Opcode::MoveSet && x.args == [Arg::Imm(s), Arg::Imm(z), Arg::Imm(0)]
        })
    };
    if op_at(ops, pc)
        .is_some_and(|x| x.op == Opcode::SetOp && x.args == [Arg::Imm(1), Arg::Imm(0), Arg::Imm(3)])
    {
        let rev = op_at(ops, pc + 1).is_some_and(|x| x.op == Opcode::BatchOpen)
            && op_at(ops, pc + 3).is_some_and(|x| x.op == Opcode::Reveal)
            && op_at(ops, pc + 5).is_some_and(|x| x.op == Opcode::BatchClose);
        let at = pc + 1 + usize::from(rev) * 5;
        if mv(at, 0, MOVE_TOP) {
            let r = at + 1;
            let k = if mv(r, 1, MOVE_GRAVEYARD) {
                Some(ArrangeKind::LookTop(act::GRAVEYARD, None))
            } else if mv(r, 1, MOVE_BOTTOM_RANDOM) {
                Some(ArrangeKind::LookTop(act::BOTTOM, None))
            } else if op_at(ops, r).is_some_and(|x| x.op == Opcode::CountSet)
                && mv(r + 6, 0, MOVE_BOTTOM_CHOSEN)
            {
                Some(ArrangeKind::LookTop(act::BOTTOM, u16::try_from(r + 5).ok()))
            } else {
                None
            };
            if let Some(kind) = k {
                return Some(LibAsk::LookKind(kind));
            }
        }
    }
    let one = opt1
        && (0..p2).rev().find_map(|i| {
            let x = op_at(ops, i)?;
            (x.op == Opcode::TakeTop && x.args[0] == Arg::Imm(1))
                .then_some(x.args[2] == Arg::Imm(1))
        }) == Some(true);
    one.then_some(LibAsk::SingleTopMay)
}

fn le(frames: &[u8], at: usize, n: usize) -> u32 {
    frames
        .get(at..at + n)
        .map_or(0, |b| b.iter().rev().fold(0, |v, &x| v << 8 | u32::from(x)))
}

/// Which kind of library decision `handle_library` intercepts.
enum LibAsk {
    Arrange(Scry),
    LookKind(ArrangeKind),
    SingleTopMay,
}

impl<P: Program> CanonSession<'_, P> {
    /// A `LIBRARY` choice: a scry, surveil, or top-vs-bottom/graveyard look
    /// becomes an `ARRANGE`; an optional move of a single looked-at top card
    /// becomes `YES` / `NO`; anything else is the ordinary pick.
    pub(super) fn handle_library(&mut self, d: Decision) -> Result<Outcome, StepError> {
        match self.lib_ask(&d) {
            Some(LibAsk::Arrange(s)) if !s.ordering => self.arrange(d, &s),
            Some(LibAsk::SingleTopMay) => self.handle_single_top_look(d),
            _ => self.handle_choose(d),
        }
    }

    /// Reads the `Choose` and destination `Resolve` frames for a `LIBRARY` ask.
    fn library_resolve(&mut self, d: &Decision) -> Option<(u16, u16, u32, usize, usize, u16)> {
        if d.kind != DecisionKind::Choose || d.topic != Topic::Library {
            return None;
        }
        let r = EmitStore::regions(self.g);
        let f =
            frame_at(r.frames, r.control.used, d.frame).filter(|f| f.kind == FrameKind::Choose)?;
        let at = f.at as usize;
        let dest = le(r.frames, at + offset_of!(FrameChoose, dest), 2) as u16;
        let min = le(r.frames, at + offset_of!(FrameChoose, min), 1) as usize;
        let max = le(r.frames, at + offset_of!(FrameChoose, max), 1) as usize;
        let rf =
            frame_at(r.frames, r.control.used, dest).filter(|f| f.kind == FrameKind::Resolve)?;
        let rat = rf.at as usize;
        let o = ObjRef::from_u32(le(r.frames, rat + offset_of!(FrameResolve, obj), 4));
        let aux = le(r.frames, rat + offset_of!(FrameResolve, aux), 4);
        Some((rf.at, rf.pc, aux, min, max, store::resolve(r.slots, o)?))
    }

    /// Classifies a `LIBRARY` decision from its `Choose` and `Resolve` frames.
    fn lib_ask(&mut self, d: &Decision) -> Option<LibAsk> {
        let (rf_at, pc, aux, min, max, si) = self.library_resolve(d)?;
        let ops = effect_of(
            self.book,
            EmitStore::regions(self.g).slots.get(usize::from(si))?,
        )?
        .ops;
        let (kind, ordering) = match op_at(ops, usize::from(pc)).map(|i| i.op) {
            Some(Opcode::Surveil) => (ArrangeKind::Surveil, ordering(aux)),
            Some(Opcode::Scry) => (ArrangeKind::Scry, ordering(aux)),
            _ => match look_ask(ops, usize::from(pc), min == 0 && max == 1)? {
                LibAsk::LookKind(k) => (k, false),
                LibAsk::SingleTopMay => return Some(LibAsk::SingleTopMay),
                LibAsk::Arrange(_) => return None,
            },
        };
        Some(LibAsk::Arrange(Scry {
            at: rf_at,
            kind,
            ordering,
            min,
            max,
        }))
    }

    fn scry_of(&mut self, d: &Decision) -> Option<Scry> {
        match self.lib_ask(d) {
            Some(LibAsk::Arrange(s)) => Some(s),
            _ => None,
        }
    }

    /// Poses an optional move of a single looked-at top card as `CHOOSE`
    /// `YES` / `NO`, purpose 0 (CR 701.20e, 608.2d).
    fn handle_single_top_look(&mut self, d: Decision) -> Result<Outcome, StepError> {
        let mut buf = [0u32; 1024];
        let n = self.list_codes(&d, &mut buf);
        if n != 2 {
            return self.handle_choose(d);
        }
        if self
            .encode_fixed_pay(&buf[..n], act::YES, act::NO)
            .is_none()
        {
            return Ok(Outcome::Decision(d));
        }
        let Some(ch) = self.pose_canon(d.answerer, kind::CHOOSE, 0) else {
            return Ok(Outcome::Decision(d));
        };
        self.apply_native(&d, ch.native_idx)
    }

    /// The pick slots `d` lists, in listed order, with the index of `DONE`.
    fn listed_picks(&mut self, d: &Decision) -> (Vec<(u16, u16)>, Option<u16>) {
        let mut buf = [0u32; 1024];
        let n = self.list_codes(d, &mut buf);
        let mut picks = Vec::new();
        let mut done = None;
        for (i, &c) in buf[..n].iter().enumerate() {
            match decode(c) {
                Action::Choose { n } => picks.push((n as u16, i as u16)),
                Action::Done => done = Some(i as u16),
                _ => {}
            }
        }
        (picks, done)
    }

    fn arrange(&mut self, d: Decision, s: &Scry) -> Result<Outcome, StepError> {
        let (picks, _) = self.listed_picks(&d);
        let mut rows = Vec::with_capacity(picks.len());
        for &(slot, _) in &picks {
            let Some(r) = self.refs.ref_of(self.g, slot) else {
                self.stop_with(ExceptionClass::Unencodable, "arrange card has no ref");
                return Ok(Outcome::Decision(d));
            };
            let own = owner_flag(self.owner_of(slot));
            rows.push(Row { r, slot, own });
        }
        rows.sort_unstable_by_key(|r| r.r);
        let (leave, min_away, max_away) = match s.kind {
            ArrangeKind::Scry => (act::BOTTOM, s.min, s.max),
            ArrangeKind::Surveil => (act::GRAVEYARD, s.min, s.max),
            ArrangeKind::LookTop(leave, _) => (
                leave,
                rows.len().saturating_sub(s.max),
                rows.len().saturating_sub(s.min),
            ),
        };
        let Some((away, order)) = self.pose_arrange(&d, min_away, max_away, &rows, leave) else {
            return Ok(Outcome::Decision(d));
        };
        match s.kind {
            ArrangeKind::LookTop(_, bpc) => self.replay_look_top(d, s.at, bpc, &rows, &order),
            ArrangeKind::Scry | ArrangeKind::Surveil => self.replay(d, s, &rows, &away, &order),
        }
    }

    /// Poses both phases; the rows that leave, and the kept rows in order.
    fn pose_arrange(
        &mut self,
        d: &Decision,
        min_away: usize,
        max_away: usize,
        rows: &[Row],
        leave: u8,
    ) -> Option<(Vec<usize>, Vec<usize>)> {
        let n = rows.len();
        let (mut kept, mut away) = (Vec::new(), Vec::new());
        for (i, row) in rows.iter().enumerate() {
            let (top, out) = destinations(away.len(), n - i - 1, min_away, max_away);
            self.cands.clear();
            for (ok, a) in [(top, act::TOP), (out, leave)] {
                if ok {
                    self.cands.push(Cand {
                        code: pack(a, row.r, 0, 0, row.own),
                        native_idx: i as u16,
                        native_code: u32::from(row.slot),
                    });
                }
            }
            let ch = self.pose_canon(d.answerer, kind::ARRANGE, 0)?;
            if gx_oracle::canon::unpack(ch.code).act == act::TOP {
                kept.push(i);
            } else {
                away.push(i);
            }
        }
        let mut order = Vec::with_capacity(kept.len());
        let mut left = kept.clone();
        while left.len() > 1 {
            self.cands.clear();
            for &i in &left {
                let row = &rows[i];
                self.cands.push(Cand {
                    code: pack(act::NEXT_ON_TOP, row.r, 0, 0, row.own),
                    native_idx: i as u16,
                    native_code: u32::from(row.slot),
                });
            }
            let ch = self.pose_canon(d.answerer, kind::ARRANGE, 0)?;
            left.retain(|&i| i != usize::from(ch.native_idx));
            order.push(usize::from(ch.native_idx));
        }
        order.extend(left);
        Some((away, order))
    }

    /// Applies the answers as the engine's own picks: the cards that leave,
    /// `DONE`, then each ordering (the kept end in the answered order, the end
    /// a scry sends to the bottom from the top down).
    fn replay(
        &mut self,
        d: Decision,
        s: &Scry,
        rows: &[Row],
        away: &[usize],
        order: &[usize],
    ) -> Result<Outcome, StepError> {
        let mut cur = d;
        let mut o = Outcome::Decision(cur);
        for &i in away {
            let (picks, _) = self.listed_picks(&cur);
            let Some(&(_, idx)) = picks.iter().find(|p| p.0 == rows[i].slot) else {
                return Ok(self.replay_fail(cur, "arrange pick not offered"));
            };
            o = self.apply_native(&cur, idx)?;
            match o {
                Outcome::Decision(nd) if self.scry_of(&nd).is_some_and(|n| n.at == s.at) => {
                    cur = nd;
                }
                _ => return Ok(o),
            }
        }
        if let (_, Some(done)) = self.listed_picks(&cur) {
            o = self.apply_native(&cur, done)?;
        }
        let mut placed = 0;
        while let Outcome::Decision(nd) = o {
            if !self
                .scry_of(&nd)
                .is_some_and(|n| n.at == s.at && n.ordering)
            {
                break;
            }
            let (picks, _) = self.listed_picks(&nd);
            let kept = |slot: u16| order.iter().any(|&i| rows[i].slot == slot);
            let slot = if picks.iter().all(|p| kept(p.0)) {
                let want = order.get(placed).map(|&i| rows[i].slot);
                placed += 1;
                want
            } else {
                self.top_down(&picks)
            };
            let Some(&(_, idx)) = picks.iter().find(|p| Some(p.0) == slot) else {
                return Ok(self.replay_fail(nd, "arrange order not offered"));
            };
            o = self.apply_native(&nd, idx)?;
        }
        Ok(o)
    }

    /// Replays a `LookTop` arrangement into the engine's native `SEARCH`.
    fn replay_look_top(
        &mut self,
        d: Decision,
        rf_at: u16,
        bottom_order_pc: Option<u16>,
        rows: &[Row],
        order: &[usize],
    ) -> Result<Outcome, StepError> {
        let frame = d.frame;
        let mut o = Outcome::Decision(d);
        for &i in order {
            let Outcome::Decision(cur) = o else {
                return Ok(o);
            };
            let (picks, _) = self.listed_picks(&cur);
            let Some(&(_, idx)) = picks.iter().find(|p| p.0 == rows[i].slot) else {
                return Ok(self.replay_fail(cur, "arrange pick not offered"));
            };
            o = self.apply_native(&cur, idx)?;
        }
        if let Outcome::Decision(cur) = o
            && cur.frame == frame
            && let (_, Some(done)) = self.listed_picks(&cur)
        {
            o = self.apply_native(&cur, done)?;
        }
        while let (Some(bpc), Outcome::Decision(nd)) = (bottom_order_pc, o) {
            if !self
                .library_resolve(&nd)
                .is_some_and(|(at, pc, ..)| at == rf_at && pc == bpc)
            {
                return Ok(Outcome::Decision(nd));
            }
            let (picks, _) = self.listed_picks(&nd);
            let slot = self.top_down(&picks);
            let Some(&(_, idx)) = picks.iter().find(|p| Some(p.0) == slot) else {
                return Ok(self.replay_fail(nd, "arrange order not offered"));
            };
            o = self.apply_native(&nd, idx)?;
        }
        Ok(o)
    }

    /// The listed card nearest the top of its owner's library.
    fn top_down(&mut self, picks: &[(u16, u16)]) -> Option<u16> {
        let r = EmitStore::regions(self.g);
        picks
            .iter()
            .filter_map(|&(slot, _)| {
                let seat = usize::from(r.slots.get(usize::from(slot))?.owner());
                let lib = zone::segment(r.order, r.zones, r.index, zone::library(seat));
                Some((lib.iter().position(|&s| s == slot)?, slot))
            })
            .min()
            .map(|(_, slot)| slot)
    }

    fn replay_fail(&mut self, d: Decision, detail: &str) -> Outcome {
        self.stop_with(ExceptionClass::Error, detail);
        Outcome::Decision(d)
    }
}
