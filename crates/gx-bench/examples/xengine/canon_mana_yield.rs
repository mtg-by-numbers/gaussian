//! Unbranched mana-ability yield analysis for the canonical planner
//! (`canon_mana.rs`; CR 106.1, 106.4, 106.5, 106.6, 605.1a, 605.3a, 607.2).
//!
//! Mirrors `gx_core::control::activate::potential`'s unbranched scan so the
//! planner sees the same sources the engine's potential counts: constant
//! `ADD_MANA` words alongside non-branching rider ops (`DEAL_DAMAGE`,
//! `LOSE_LIFE`, `GAIN_LIFE`, etc.), `CHOSEN`-colour words resolved from the
//! permanent's mark, and dynamic board-counted `ADD_MANA` words (`COUNT` plus
//! register arithmetic). Zero heap allocations.

use gx_core::chosen::{chosen_colour, chosen_type};
use gx_core::control::cast::autopay::plan::MAX_WORDS;
use gx_core::mana;
use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Ctx as OpCtx, Instr, Opcode, Slot};
use gx_prog::spell::Ability;
use gx_state::event::{EmitStore, mana as unit};
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::Buffer;
use gx_view::sba_cand::counter;

use super::{CanonSession, is_flow, yield_of};
use crate::canon_adapter::{Dv, St};

/// The most ops [`reg_value`] walks back from an op to locate a register's
/// writer (matches `gx_core::control::activate::potential::branch::cond`).
const WALK: u8 = 8;
/// Maximum expression nesting depth [`reg_value`] evaluates.
const DEPTH: u8 = 6;

/// Admitted mana words an unbranched ability produces on this board.
#[derive(Clone, Copy)]
pub(super) struct LinearYield {
    pub(super) words: [u32; MAX_WORDS],
    pub(super) len: u8,
    pub(super) total: u16,
}

impl LinearYield {
    pub(super) const EMPTY: Self = Self {
        words: [0; MAX_WORDS],
        len: 0,
        total: 0,
    };

    /// One word `(key, amt)` as a `LinearYield`.
    pub(super) fn single(key: u16, amt: u8) -> Self {
        let mut words = [0u32; MAX_WORDS];
        words[0] = unit::word(key, amt);
        Self {
            words,
            len: 1,
            total: u16::from(amt),
        }
    }

    /// The single mana key when this ability adds exactly one unit of one type.
    pub(super) fn single_unit(&self) -> Option<u16> {
        (self.len == 1 && self.total == 1).then(|| unit::key_of(self.words[0]))
    }

    pub(super) fn push(&mut self, w: u32) -> Option<()> {
        let key = unit::key_of(w);
        let add = (w >> 16) & 0xff;
        if add == 0 || usize::from(unit::ty(key)) >= unit::TYPES {
            return Some(());
        }
        let cur_len = usize::from(self.len);
        for slot in self.words.iter_mut().take(cur_len) {
            if unit::key_of(*slot) == key {
                let cur = (*slot >> 16) & 0xff;
                if cur + add <= 0xff {
                    *slot = u32::from(key) | ((cur + add) << 16);
                    self.total = self.total.saturating_add(add as u16);
                    return Some(());
                }
            }
        }
        *self.words.get_mut(cur_len)? = u32::from(key) | (add << 16);
        self.len += 1;
        self.total = self.total.saturating_add(add as u16);
        Some(())
    }
}

impl<P: Program> CanonSession<'_, P> {
    pub(super) fn snow_bit(&self, slot: u16) -> u16 {
        let snow = chars::get(&self.d.view(), usize::from(slot))
            .is_some_and(|e| gx_view::sba_cand::supertypes(&e) & (1 << 3) != 0);
        if snow { (unit::SNOW as u16) << 12 } else { 0 }
    }

    /// The rank of the creature type the permanent in `slot` chose as it
    /// entered (`Program::creature_rank`), 0 when none or when no mana of the
    /// program is limited to a chosen type (CR 106.6, 607.2d).
    pub(super) fn chosen_rank(&mut self, slot: u16) -> u8 {
        if !self.book.has_restricted_mana() || !self.book.chosen_type_mana() {
            return 0;
        }
        let ty = chosen_type(self.g, usize::from(slot)).unwrap_or(0);
        self.book.creature_rank(ty)
    }

    /// Replaces the placeholder class of an `OF_TYPE` key with the rank of
    /// `slot`'s chosen creature type (CR 106.5, 106.6, 607.2d); `None` when it
    /// chose none (adds nothing), or `Some(key)` for any other key.
    pub(super) fn resolve_type_key(&mut self, slot: u16, key: u16) -> Option<u16> {
        if !unit::of_type(unit::attr(key)) {
            return Some(key);
        }
        let w = mana::typed::resolved(unit::word(key, 1), self.chosen_rank(slot))?;
        Some(unit::key_of(w))
    }

    /// Evaluates an unbranched, untargeted mana ability `ab` of `slot` for
    /// `seat`, returning the admitted mana words it produces on this board, or
    /// `None` if `ab` is branched, targeted, unreadable, or adds zero admitted
    /// units (CR 106.5, 106.6, 605.3a).
    ///
    /// Caller must have pulled `chars` on `self.d` before calling.
    pub(super) fn linear_yield(
        &mut self,
        seat: u8,
        slot: u16,
        ab: &Ability<'_>,
        admit: u128,
    ) -> Option<LinearYield> {
        let read = self.read_yield(seat, slot, ab, admit);
        read.filter(|y| y.len > 0)
    }

    /// [`Self::linear_yield`], empty where the ability adds no admitted unit now; `None` where its ops say no amount.
    pub(super) fn read_yield(
        &mut self,
        seat: u8,
        slot: u16,
        ab: &Ability<'_>,
        admit: u128,
    ) -> Option<LinearYield> {
        if !ab.effect.targets.is_empty() {
            return None;
        }
        let snow = u32::from(self.snow_bit(slot));
        let ops = ab.effect.ops;
        let consts = ab.effect.consts;
        let mut out = LinearYield::EMPTY;
        let mut chosen_cache: Option<Option<u8>> = None;
        let mut rank_cache: Option<u8> = None;
        for (pc, &op) in ops.iter().enumerate() {
            if op.is(Opcode::Ret) || op.is(Opcode::Return) {
                break;
            }
            if is_flow(op) {
                return None;
            }
            let raw = if let Some(w) = yield_of(op, consts) {
                if unit::ty(unit::key_of(w)) == unit::CHOSEN {
                    let colour = *chosen_cache
                        .get_or_insert_with(|| chosen_colour(self.g, usize::from(slot)));
                    let Some(rw) = mana::resolved(w, colour) else {
                        continue;
                    };
                    rw
                } else {
                    w
                }
            } else if op.is(Opcode::AddMana) {
                let mut cx = EvalCx {
                    g: self.g,
                    d: self.d,
                    book: self.book,
                    ops,
                    consts,
                    seat,
                    me: slot,
                };
                counted_word(&mut cx, pc)?
            } else {
                continue;
            };
            let raw = if unit::of_type(unit::attr(unit::key_of(raw))) {
                let rank = *rank_cache.get_or_insert_with(|| self.chosen_rank(slot));
                let Some(rw) = mana::typed::resolved(raw, rank) else {
                    continue;
                };
                rw
            } else {
                raw
            };
            let k = unit::key_of(raw);
            if (raw >> 16) & 0xff == 0 {
                continue;
            }
            if usize::from(unit::ty(k)) >= unit::TYPES {
                return None;
            }
            if mana::admits(admit, k) {
                out.push(raw | snow)?;
            }
        }
        Some(out)
    }
}

/// Read-only context for evaluating a counted `ADD_MANA` register expression.
struct EvalCx<'a, P> {
    g: &'a mut St,
    d: &'a Dv,
    book: &'a P,
    ops: &'a [Op],
    consts: &'a [u32],
    seat: u8,
    /// The slot of the ability's source.
    me: u16,
}

/// Evaluates a register `ADD_MANA` op at `at` when its word is computed from
/// board counts and register arithmetic (CR 106.4, 605.3b).
fn counted_word<P: Program>(cx: &mut EvalCx<'_, P>, at: usize) -> Option<u32> {
    let ins = Instr::decode(*cx.ops.get(at)?).ok()?;
    let (Opcode::AddMana, Some(&Arg::Reg(r))) = (ins.op, ins.args.get(1)) else {
        return None;
    };
    reg_value(cx, r, at, DEPTH)
}

fn reg_value<P: Program>(cx: &mut EvalCx<'_, P>, r: u8, at: usize, depth: u8) -> Option<u32> {
    if depth == 0 {
        return None;
    }
    let mut pc = at;
    for _ in 0..WALK {
        pc = pc.checked_sub(1)?;
        let op = *cx.ops.get(pc)?;
        if is_flow(op) || op.is(Opcode::Ret) || op.is(Opcode::Return) {
            return None;
        }
        let ins = Instr::decode(op).ok()?;
        if ins.op.info().has(Slot::Dst) && ins.args.first() == Some(&Arg::Reg(r)) {
            return op_value(cx, ins, pc, depth - 1);
        }
    }
    None
}

fn arg_value<P: Program>(cx: &mut EvalCx<'_, P>, a: Arg, at: usize, depth: u8) -> Option<u32> {
    match a {
        Arg::Imm(v) => Some(u32::from(v)),
        Arg::Const(k) => cx.consts.get(usize::from(k)).copied(),
        Arg::Reg(r) => reg_value(cx, r, at, depth),
        Arg::None | Arg::Ctx(_) => None,
    }
}

fn op_value<P: Program>(cx: &mut EvalCx<'_, P>, ins: Instr, at: usize, depth: u8) -> Option<u32> {
    use Opcode::*;
    match ins.op {
        Load => arg_value(cx, ins.args[1], at, depth),
        Count => match ins.args[1] {
            Arg::Imm(k) => count_matches(cx, usize::from(k)),
            _ => None,
        },
        // CR 122.1: the counters on the source, of one kind or (0) of every kind, as the engine's
        // potential reads them.
        CountCounters => match (ins.args[1], ins.args[2]) {
            (Arg::Ctx(OpCtx::Source), Arg::Imm(k)) => counters_on_source(cx, u8::try_from(k).ok()?),
            _ => None,
        },
        Add | Sub | Mul | Min | Max | Eq | Ne | Lt | Le => {
            let x = arg_value(cx, ins.args[1], at, depth)?;
            let y = arg_value(cx, ins.args[2], at, depth)?;
            let (sx, sy) = (x as i32, y as i32);
            Some(match ins.op {
                Add => x.wrapping_add(y),
                Sub => x.wrapping_sub(y),
                Mul => x.wrapping_mul(y),
                Min => sx.min(sy) as u32,
                Max => sx.max(sy) as u32,
                Eq => u32::from(x == y),
                Ne => u32::from(x != y),
                Lt => u32::from(sx < sy),
                _ => u32::from(sx <= sy),
            })
        }
        _ => None,
    }
}

fn counters_on_source<P: Program>(cx: &mut EvalCx<'_, P>, kind: u8) -> Option<u32> {
    let r = EmitStore::regions(cx.g);
    let s = r.slots.get(usize::from(cx.me))?;
    Some(match kind {
        0 => counter::counters_total(r.counter_spill, s),
        k => counter::counters_in(r.counter_spill, s, k),
    })
}

fn count_matches<P: Program>(cx: &mut EvalCx<'_, P>, k: usize) -> Option<u32> {
    let f = pf::Filter::decode(cx.consts.get(k..)?)?;
    if reads_context(&f) {
        return None;
    }
    let v = cx.d.view();
    let cx_f = FilterCx {
        controller: cx.seat,
        ..FilterCx::default()
    };
    let r = EmitStore::regions(cx.g);
    let free = zone::NONE;
    let mut n = 0u32;
    for (si, s) in r.slots.iter().enumerate() {
        if s.zone == free || s.status & status::PHASED_OUT != 0 {
            continue;
        }
        let Some(e) = chars::get(&v, si) else {
            continue;
        };
        let o = ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        }
        .to_u32();
        if pf::test(&f, &chars::candidate(cx.book, &e, o, &f, Some(s)), &cx_f) {
            n = n.saturating_add(1);
        }
    }
    Some(n)
}

fn reads_context(f: &pf::Filter) -> bool {
    f.is_event_group()
        || f.reads_attached()
        || f.reads_source_card()
        || f.reads_chosen()
        || f.reads_counters()
        || f.atoms
            .iter()
            .take(usize::from(f.atoms_n))
            .any(|a| a.kind == pf::atom::SOURCE)
}
