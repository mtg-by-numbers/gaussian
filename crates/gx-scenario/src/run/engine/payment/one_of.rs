//! `gx-scenario::run::engine::payment::one_of`: inspects whether a pending
//! `kind::PAY` decision is the first leg of a `CostPart::OneOf` payment
//! (CR 118.8, 118.12) and returns both legs' mana costs.

use super::super::{CoreEngine, Either, Game, Layout};
use crate::run::Refusal;
use core::mem::offset_of;
use gx_core::control::choose::kind as ck;
use gx_core::control::{self as ctl, DecisionKind, FrameKind, Topic};
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::{Ability, GENERIC, Pips, leg};
use gx_state::event::push_ability::ACTIVATED;
use gx_state::store::d04_control_stack::{FrameChoose, FrameResolve};
use gx_state::store::{self, ObjRef};
use gx_view::derive::Program;

const PAY_PHASE: u16 = 16;
const ENTRY_J: u16 = 1 << 15;

fn imm(arg: Arg) -> Option<u16> {
    match arg {
        Arg::Imm(v) => Some(v),
        _ => None,
    }
}

fn pips_with_x(ab: &Ability<'_>, x: u32) -> Option<Pips> {
    let mut cost = ab.cost;
    if let Some(n) = ab
        .costs
        .iter()
        .find(|l| l.kind == leg::X_MANA)
        .map(|l| u32::from(l.n))
    {
        cost[GENERIC] =
            u8::try_from(u32::from(cost[GENERIC]).checked_add(n.checked_mul(x)?)?).ok()?;
    }
    Some(cost)
}

fn is_one_of_ops(ops: &[gx_prog::op::d02_ir_program_filters::Op], pc: usize) -> bool {
    if pc == 0 || pc + 2 >= ops.len() {
        return false;
    }
    let (Ok(ask0), Ok(pay0), Ok(jmp), Ok(ask1)) = (
        Instr::decode(ops[pc - 1]),
        Instr::decode(ops[pc]),
        Instr::decode(ops[pc + 1]),
        Instr::decode(ops[pc + 2]),
    ) else {
        return false;
    };
    let same_reg =
        ask0.args[0] == pay0.args[0] && pay0.args[0] == jmp.args[0] && jmp.args[0] == ask1.args[0];
    ask0.op == Opcode::PayCost
        && pay0.op == Opcode::PayCost
        && jmp.op == Opcode::JumpIf
        && ask1.op == Opcode::PayCost
        && same_reg
        && imm(ask0.args[1]).is_some_and(|ix| ix & (PAY_PHASE | 1) == 0)
        && imm(pay0.args[1]).is_some_and(|ix| ix & (PAY_PHASE | 1) == PAY_PHASE)
        && imm(ask1.args[1]).is_some_and(|ix| ix & (PAY_PHASE | 1) == 1)
}

/// Mana costs of a `CostPart::OneOf` payment ask: `(leg0, leg1, leg1_mana_only)`.
pub type OneOfPips = (Pips, Pips, bool);

impl CoreEngine {
    /// When the pending decision is leg 0 of a `CostPart::OneOf` payment ask,
    /// returns `(leg0_pips, leg1_pips, leg1_mana_only)`.
    pub fn ask_one_of_pips(&mut self) -> Option<Result<Option<OneOfPips>, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.ask_one_of_pips()),
            Some(Either::N4(g)) => Some(g.ask_one_of_pips()),
            Some(Either::N8(g)) => Some(g.ask_one_of_pips()),
            None => None,
        }
    }
}

impl<G: Layout> Game<G> {
    /// When the pending decision is leg 0 of a compiled `CostPart::OneOf`
    /// payment (`pair_one_of`, CR 118.8), returns `Some((leg0, leg1, mana_only))`
    /// where `mana_only` is true if leg 1 has no non-mana cost parts.
    pub(super) fn ask_one_of_pips(&mut self) -> Result<Option<OneOfPips>, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(None);
        };
        if dec.kind != DecisionKind::Choose || dec.topic != Topic::YesNo {
            return Ok(None);
        }
        let r = self.g.regions();
        let Some(f) = ctl::frame_at(r.frames, r.control.used, dec.frame)
            .filter(|f| f.kind == FrameKind::Choose)
        else {
            return Ok(None);
        };
        let at = usize::from(f.at);
        if r.frames
            .get(at + offset_of!(FrameChoose, ckind))
            .copied()
            .unwrap_or(0)
            & 0x0f
            != ck::PAY
        {
            return Ok(None);
        }
        let Some(db) = r
            .frames
            .get(at + offset_of!(FrameChoose, dest)..at + offset_of!(FrameChoose, dest) + 2)
        else {
            return Ok(None);
        };
        let dest = u16::from_le_bytes([db[0], db[1]]);
        let Some(df) = ctl::frame_at(r.frames, r.control.used, dest)
            .filter(|df| df.kind == FrameKind::Resolve)
        else {
            return Ok(None);
        };
        let obj_at = usize::from(df.at) + offset_of!(FrameResolve, obj);
        let Some(ob) = r.frames.get(obj_at..obj_at + 4) else {
            return Ok(None);
        };
        let obj = ObjRef::from_u32(u32::from_le_bytes([ob[0], ob[1], ob[2], ob[3]]));
        let Some(s) = store::resolve(r.slots, obj).and_then(|si| r.slots.get(usize::from(si)))
        else {
            return Ok(None);
        };
        let routine = s.stack_ability;
        if routine >= ENTRY_J {
            return Ok(None);
        }
        let Some(spell) = ctl::resolve::effect_of(&self.prog, s) else {
            return Ok(None);
        };
        if !is_one_of_ops(spell.ops, usize::from(df.pc)) {
            return Ok(None);
        }
        let x = if s.stack_source != 0 && s.cast_flags & ACTIVATED == 0 {
            0
        } else {
            u32::from(s.cast_x)
        };
        let (Some(ab0), Some(ab1)) = (
            self.prog.cost_ability(routine),
            self.prog.cost_ability(routine | ENTRY_J),
        ) else {
            return Ok(None);
        };
        let (Some(p0), Some(p1)) = (pips_with_x(&ab0, x), pips_with_x(&ab1, x)) else {
            return Ok(None);
        };
        let mana_only = ab1.costs.iter().all(|l| l.kind == leg::X_MANA);
        Ok(Some((p0, p1, mana_only)))
    }
}
