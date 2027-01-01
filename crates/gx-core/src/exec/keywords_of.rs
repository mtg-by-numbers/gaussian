//! `gx-core::exec` `KEYWORDS_OF` (CR 113.10, 611.2c, 613.1f): the keywords of a list that the
//! objects of a set register, permanents or cards in graveyards, have as the effect is made, for the `ADD_EFFECT` that gives them.
//!
//! The parts of the effect name the list ([`gx_prog::keyword_set`]); the answer goes into the two
//! registers those parts read, and none leaves both dead, so nothing is made. A quality that doesn't
//! fit beside another is an effect of its own, asked for by its number after the first; past the last of
//! those the registers hold 0, which ends the loop that asks.
//!
//! Before the first effect of a resolution is made, all of them must have room: each takes a record
//! and, on a set of objects, a locked set. Otherwise the op is a capacity stall with nothing done.
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md) ("Keywords of a set").

use gx_prog::keyword_set::{MORE, regs};
use gx_prog::op::Arg;
use gx_state::event::EmitStore;
use gx_view::ce::{RECORD_PARTS, finds};
use gx_view::chars::KeywordsFound;
use gx_view::derive::{Buffer, Source, ViewId};

use super::super::{Exec, ExecError, derive_err};
use super::At;

impl Exec<'_> {
    /// `KEYWORDS_OF a, s, #part`: for the effect of `part`, the first operand of its `ADD_EFFECT`, its
    /// keywords into registers `a` and `a + 1`.
    /// `a` holds the number, from 0 on, of the quality to give alone when the part is one of those.
    pub(in crate::exec) fn keywords_of_step<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let (op, pc) = (at.ins.op, at.pc);
        let [a, set, part] = at.ins.args;
        let bad = ExecError::Operand { pc, op };
        let Arg::Reg(lo) = a else { return Err(bad) };
        let next = Arg::Reg(lo.checked_add(1).ok_or(bad)?);
        let on_set = Self::imm(part) >> 8 != 0;
        let (rid, part) = (self.routine_id(g), Self::imm(part) as u8);
        let prog = self.work.derive.prog;
        let parts = (0..RECORD_PARTS).map_while(|i| prog.part(rid, part.wrapping_add(i)));
        let list = parts.clone().fold(0, |l, p| l | p.arg);
        let first = prog.part(rid, part).filter(finds).ok_or(bad)?;
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(derive_err(pc))?;
        let (t, reg) = self.set_reg(g, set, pc, op)?;
        let mut found = KeywordsFound::none(list);
        let r = g.regions();
        for si in 0..r.slots.len() {
            let there = r.frames.get(reg + si / 8).filter(|_| si / 8 < t.len);
            if there.is_some_and(|b| b >> (si % 8) & 1 != 0) {
                let of = found.object(prog, (&d.view(), r.slots, r.patches, r.n), si);
                of.map_err(derive_err(pc))?;
                // Engine point (CR 113.10): wrong, the first one that has any is enough.
                let one = gx_state::mutant::on("keywords-of-one-permanent");
                if one && found.bits(first.arg, first.ext) != 0 {
                    break;
                }
            }
        }
        let word = if first.ext == MORE {
            let n = self.val(at.routine, a, pc, op)?.ok_or(bad)?;
            // A jump reads 0 as the end of these, and nothing in a dead register.
            Some(found.more().nth(n as usize).unwrap_or(0))
        } else {
            let room = |free: &[u32]| free.iter().map(|w| w.count_ones()).sum::<u32>() as usize;
            let word = parts.fold(0, |w, p| w | found.bits(p.arg, p.ext));
            let need = usize::from(word != 0) + found.more().count();
            if need > room(r.ce_free) || on_set && need > room(r.locked_free) {
                return Err(ExecError::Staging(pc));
            }
            Some(word).filter(|&w| w != 0)
        };
        match word {
            Some(w) => {
                let [x, y] = regs(w);
                self.set(a, i32::from(x) as u32);
                self.set(next, i32::from(y) as u32);
            }
            None => {
                self.kill(a);
                self.kill(next);
            }
        }
        Ok(())
    }
}
