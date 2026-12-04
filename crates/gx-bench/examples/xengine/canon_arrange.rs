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
use gx_prog::op::{Instr, Opcode};
use gx_state::event::EmitStore;
use gx_state::store::d04_control_stack::{FrameChoose, FrameResolve};
use gx_state::store::{self, ObjRef};
use gx_state::zone;
use gx_view::ce::part::Program;

use super::{Cand, CanonSession};

/// The ordering bit of the scry state word the engine keeps in the `Resolve`
/// frame's `aux` (`exec::library::scry::State`, bit 9): set once the first
/// answer is in. Only a first ask is posed as an `ARRANGE`.
const ORDERING: u32 = 1 << 9;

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

/// Where a `LIBRARY` decision of the `Resolve` frame below it stands.
struct Scry {
    /// The posing `Resolve` frame.
    at: u16,
    surveil: bool,
    ordering: bool,
    min: usize,
    max: usize,
}

fn le(frames: &[u8], at: usize, n: usize) -> u32 {
    frames
        .get(at..at + n)
        .map_or(0, |b| b.iter().rev().fold(0, |v, &x| v << 8 | u32::from(x)))
}

impl<P: Program> CanonSession<'_, P> {
    /// A `LIBRARY` choice: a scry's or surveil's cards become an `ARRANGE`,
    /// anything else (a search, a look) is the ordinary pick.
    pub(super) fn handle_library(&mut self, d: Decision) -> Result<Outcome, StepError> {
        match self.scry_of(&d) {
            Some(s) if !s.ordering => self.arrange(d, &s),
            _ => self.handle_choose(d),
        }
    }

    /// The scry or surveil that posed `d`, read from the `Choose` frame and the
    /// `Resolve` frame it answers (the op at the frame's pc).
    fn scry_of(&mut self, d: &Decision) -> Option<Scry> {
        if d.kind != DecisionKind::Choose || d.topic != Topic::Library {
            return None;
        }
        let r = EmitStore::regions(self.g);
        let f = frame_at(r.frames, r.control.used, d.frame)?;
        let at = f.at as usize;
        if f.kind != FrameKind::Choose {
            return None;
        }
        let dest = le(r.frames, at + offset_of!(FrameChoose, dest), 2) as u16;
        let min = le(r.frames, at + offset_of!(FrameChoose, min), 1) as usize;
        let max = le(r.frames, at + offset_of!(FrameChoose, max), 1) as usize;
        let rf = frame_at(r.frames, r.control.used, dest)?;
        if rf.kind != FrameKind::Resolve {
            return None;
        }
        let rat = rf.at as usize;
        let o = ObjRef::from_u32(le(r.frames, rat + offset_of!(FrameResolve, obj), 4));
        let aux = le(r.frames, rat + offset_of!(FrameResolve, aux), 4);
        let slot = r.slots.get(usize::from(store::resolve(r.slots, o)?))?;
        let word = *effect_of(self.book, slot)?.ops.get(usize::from(rf.pc))?;
        let op = Instr::decode(word).ok()?.op;
        (op == Opcode::Scry || op == Opcode::Surveil).then_some(Scry {
            at: rf.at,
            surveil: op == Opcode::Surveil,
            ordering: aux & ORDERING != 0,
            min,
            max,
        })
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
        let leave = if s.surveil {
            act::GRAVEYARD
        } else {
            act::BOTTOM
        };
        let Some((away, order)) = self.pose_arrange(&d, s, &rows, leave) else {
            return Ok(Outcome::Decision(d));
        };
        self.replay(d, s, &rows, &away, &order)
    }

    /// Poses both phases; the rows that leave, and the kept rows in order.
    fn pose_arrange(
        &mut self,
        d: &Decision,
        s: &Scry,
        rows: &[Row],
        leave: u8,
    ) -> Option<(Vec<usize>, Vec<usize>)> {
        let n = rows.len();
        let (mut kept, mut away) = (Vec::new(), Vec::new());
        for (i, row) in rows.iter().enumerate() {
            let (top, out) = destinations(away.len(), n - i - 1, s.min, s.max);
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
