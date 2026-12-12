//! `gx-scenario::run::engine::ask`: two facts the corpus adapter reads to
//! translate an answer (docs/compliance.md): the seat a per-opponent yes/no
//! question is about (CR 702.116a), and the regeneration shields standing on
//! each permanent (CR 701.19a, 616.1).

use super::snapshot::{resolve_dest, resolve_obj};
use super::{CoreEngine, Either, Game, Layout};
use gx_core::control as ctl;

/// A regeneration shield row's recipient (an `ObjRef` word) and how many rows
/// equal to it stand.
pub type ShieldGroup = (u32, u8);

impl CoreEngine {
    /// The regeneration shields standing now, grouped by recipient and by
    /// equal rows; `None` before a setup.
    pub fn regen_shields(&mut self) -> Option<Vec<ShieldGroup>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.regen_shields()),
            Some(Either::N4(g)) => Some(g.regen_shields()),
            Some(Either::N8(g)) => Some(g.regen_shields()),
            None => None,
        }
    }

    /// Kept `ShieldUse` events since the first action; `None` before a setup.
    pub fn shield_uses(&self) -> Option<u32> {
        let k = gx_state::event::EventKind::ShieldUse as u8;
        match &self.game {
            Some(Either::N2(g)) => Some(g.log.of(k)),
            Some(Either::N4(g)) => Some(g.log.of(k)),
            Some(Either::N8(g)) => Some(g.log.of(k)),
            None => None,
        }
    }
}

impl<G: Layout> Game<G> {
    /// The opponent the open yes/no question is about when the resolving
    /// routine asks once for each seat of a loop (myriad, CR 702.116a): the
    /// loop head's register, read from the suspended `Resolve` frame.
    pub(super) fn asked_seat(&mut self, dec: &ctl::Decision) -> Option<u8> {
        use core::mem::offset_of;
        use gx_prog::op::{Arg, Instr, Opcode};
        use gx_state::store::d04_control_stack::FrameResolve;
        if dec.topic != ctl::Topic::YesNo {
            return None;
        }
        let r = self.g.regions();
        let res = resolve_dest(r.frames, r.control.used, dec.frame)?;
        let slot = resolve_obj(r.frames, res)
            .and_then(|o| gx_state::store::resolve(r.slots, o))
            .and_then(|si| r.slots.get(usize::from(si)))?;
        let ops = ctl::resolve::effect_of(&self.prog, slot)?.ops;
        let pc = usize::from(res.pc);
        let asks = ops.get(pc.checked_sub(1)?).map(|w| Instr::decode(*w));
        if !matches!(asks, Some(Ok(i)) if i.op == Opcode::ChooseMay) {
            return None;
        }
        let head = ops.get(..pc)?.iter().rev().find_map(|w| {
            let h = Instr::decode(*w).ok()?;
            let Arg::Imm(end) = h.args[2] else {
                return None;
            };
            (h.op == Opcode::ForEachSeat && usize::from(end) >= pc).then_some(h)
        })?;
        let Arg::Reg(reg) = head.args[0] else {
            return None;
        };
        let at = usize::from(res.at) + offset_of!(FrameResolve, regs) + 4 * usize::from(reg);
        let seat = u32::from_le_bytes(r.frames.get(at..at + 4)?.try_into().ok()?);
        u8::try_from(seat).ok()
    }

    fn regen_shields(&mut self) -> Vec<ShieldGroup> {
        use gx_state::event::emit::shield_flag;
        let r = self.g.regions();
        let live: Vec<_> = r
            .shields
            .iter()
            .enumerate()
            .filter(|(k, s)| {
                s.flags & shield_flag::REGENERATION != 0
                    && s.recipient != 0
                    && r.shields_free
                        .get(k / 32)
                        .is_some_and(|w| w & (1 << (k % 32)) == 0)
            })
            .map(|(_, s)| *s)
            .collect();
        let mut out: Vec<ShieldGroup> = Vec::new();
        for (i, s) in live.iter().enumerate() {
            if live[..i].iter().any(|p| p == s) {
                continue;
            }
            let n = live.iter().filter(|p| *p == s).count();
            out.push((s.recipient, u8::try_from(n).unwrap_or(u8::MAX)));
        }
        out
    }
}
