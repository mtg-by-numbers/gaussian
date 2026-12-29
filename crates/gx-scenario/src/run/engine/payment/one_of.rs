//! `gx-scenario::run::engine::payment::one_of`: reads the two legs of a
//! `CostPart::OneOf` `kind::PAY` ask (CR 118.8, 118.12) so the compliance
//! adapter can decline leg 0 when the fixture's explicit spend selects leg 1.

use core::mem::offset_of;

use super::super::{Game, Layout};
use crate::run::Refusal;
use gx_core::control::{self as ctl, FrameKind};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::{self, Ability, Pips, leg};
use gx_state::event::push_ability::ACTIVATED;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::{FrameChoose, FrameResolve};
use gx_view::derive::Program;

/// Both legs of a `CostPart::OneOf` payment ask: `(pips, pure_mana)` per leg.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OneOfAsk {
    pub leg0: (Pips, bool),
    pub leg1: (Pips, bool),
}

impl<G: Layout> Game<G> {
    /// When the pending decision is leg 0 of a `CostPart::OneOf` `kind::PAY`
    /// ask, returns both legs' mana pips and whether each leg is pure mana.
    pub(super) fn pay_ask_one_of(&mut self) -> Result<Option<OneOfAsk>, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(None);
        };
        if !self.is_pay_ask(&dec) {
            return Ok(None);
        }
        let r = self.g.regions();
        let Some(rf) = resolve_of(r.frames, r.control.used, dec.frame) else {
            return Ok(None);
        };
        let Some(s) = stack_slot(r.frames, r.slots, rf) else {
            return Ok(None);
        };
        let routine = s.stack_ability;
        if routine >= (1 << 15)
            || !ctl::resolve::effect_of(&self.prog, s)
                .is_some_and(|sp| is_one_of_leg0(sp.ops, usize::from(rf.pc)))
        {
            return Ok(None);
        }
        let (Some(ab0), Some(ab1)) = (
            self.prog.cost_ability(routine),
            self.prog.cost_ability(routine | (1 << 15)),
        ) else {
            return Ok(None);
        };
        let x = if s.stack_source != 0 && s.cast_flags & ACTIVATED == 0 {
            0
        } else {
            u32::from(s.cast_x)
        };
        Ok(Some(OneOfAsk {
            leg0: leg_pips(&ab0, x),
            leg1: leg_pips(&ab1, x),
        }))
    }
}

fn resolve_of(frames: &[u8], used: u16, choose_at: u16) -> Option<ctl::FrameRef> {
    let f = ctl::frame_at(frames, used, choose_at).filter(|f| f.kind == FrameKind::Choose)?;
    let off = usize::from(f.at) + offset_of!(FrameChoose, dest);
    let b = frames.get(off..off + 2)?;
    let dest = u16::from_le_bytes([b[0], b[1]]);
    ctl::frame_at(frames, used, dest).filter(|f| f.kind == FrameKind::Resolve)
}

fn stack_slot<'a>(
    frames: &[u8],
    slots: &'a [gx_state::store::d01_store_identity_zones::Slot],
    rf: ctl::FrameRef,
) -> Option<&'a gx_state::store::d01_store_identity_zones::Slot> {
    let off = usize::from(rf.at) + offset_of!(FrameResolve, obj);
    let b = frames.get(off..off + 4)?;
    let obj = ObjRef::from_u32(u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    gx_state::store::resolve(slots, obj).and_then(|si| slots.get(usize::from(si)))
}

fn is_one_of_leg0(ops: &[Op], pc: usize) -> bool {
    let (Some(&w0), Some(&w1), Some(&w2)) = (ops.get(pc), ops.get(pc + 1), ops.get(pc + 2)) else {
        return false;
    };
    let (Ok(i0), Ok(i1), Ok(i2)) = (Instr::decode(w0), Instr::decode(w1), Instr::decode(w2)) else {
        return false;
    };
    if (i0.op, i1.op, i2.op) != (Opcode::PayCost, Opcode::JumpIf, Opcode::PayCost) {
        return false;
    }
    matches!(
        (i0.args[0], i0.args[1], i1.args[0], i1.args[1], i2.args[0], i2.args[1]),
        (
            Arg::Reg(r0),
            Arg::Imm(ix0),
            Arg::Reg(r1),
            Arg::Imm(target),
            Arg::Reg(r2),
            Arg::Imm(ix2),
        ) if r0 == r1 && r0 == r2 && (ix0 & 1) == 0 && (ix2 & 1) == 1 && usize::from(target) == pc + 4
    )
}

fn leg_pips(ab: &Ability<'_>, x: u32) -> (Pips, bool) {
    let mut cost = ab.cost;
    let pure_mana = ab.costs.iter().all(|l| l.kind == leg::X_MANA);
    if let Some(n) = ab.costs.iter().find(|l| l.kind == leg::X_MANA).map(|l| l.n) {
        let (add, at) = (
            u32::from(spell::x_symbols(n)).saturating_mul(x),
            spell::x_place(n),
        );
        cost[at] = u8::try_from(u32::from(cost[at]).saturating_add(add)).unwrap_or(255);
    }
    (cost, pure_mana)
}
