//! `gx-core::exec` `COLLECT_NEXT` and `FIGHT_EACH` (CR 701.14a, 701.14b,
//! 111.1, 120.3, 120.8): "each of those tokens fights a different one of
//! those creatures".
//!
//! `COLLECT_NEXT sA` empties set register `A` and makes it collect the next
//! event batch (the stale-slot sweep sets the bit of every object that
//! batch gives a new incarnation, here the tokens a creation batch makes).
//! `FIGHT_EACH sA, sB` ends that collect, then pairs the members of `A`
//! with the members of `B`, both in slot order: each pair fights, each of
//! the two dealing damage equal to its power to the other. All the damage of
//! the op is staged and dealt as one batch (CR 701.14a, 120.9); a member
//! left over because the sets differ in size does not fight, and a pair
//! with an object that is gone or no longer a creature deals none (CR
//! 701.14b). Zero power deals none (CR 120.8).
//!
//! Cost: runs only when a routine holds these ops; nothing on the priority path.

use gx_prog::op::Instr;
use gx_state::event::EmitStore;
use gx_state::event::emit::{COLLECT_NONE, set_tail};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Buffer, Source, ViewId};

use crate::exec::{Exec, ExecError, Opcode, derive_err, live};

impl Exec<'_> {
    /// One op of this module.
    pub(in crate::exec) fn fight_step<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        let [a, b, _] = ins.args;
        match op {
            Opcode::CollectNext => {
                // The batch `act` takes next is the header's `batch_next`.
                self.need_flush(pc)?;
                let (t, reg) = self.set_reg(g, a, pc, op)?;
                for w in (0..t.len).step_by(8) {
                    Self::put_word::<J, L, G>(g, d, log, reg + w, 0, pc)?;
                }
                let batch = u64::from(g.regions().header.batch_next);
                let sh = 8 * set_tail::COLLECT;
                let bb = 8 * set_tail::BATCH;
                let keep = !((0xffu64 << sh) | (0xffff_ffffu64 << bb));
                let head = (Self::word(g, t.at) & keep) | (Self::imm(a) as u64) << sh | batch << bb;
                Self::put_word::<J, L, G>(g, d, log, t.at, head, pc)
            }
            Opcode::FightEach => {
                let (t, ra) = self.set_reg(g, a, pc, op)?;
                let (_, rb) = self.set_reg(g, b, pc, op)?;
                // The collect of `COLLECT_NEXT` ends here.
                let sh = 8 * set_tail::COLLECT;
                let head = (Self::word(g, t.at) & !(0xffu64 << sh)) | u64::from(COLLECT_NONE) << sh;
                Self::put_word::<J, L, G>(g, d, log, t.at, head, pc)?;
                self.work
                    .derive
                    .pull(&*g, d, ViewId::Chars)
                    .map_err(derive_err(pc))?;
                let (mut fa, mut fb) = (0usize, 0usize);
                while let (Some(x), Some(y)) = (
                    Self::member_from(g, t, ra, fa),
                    Self::member_from(g, t, rb, fb),
                ) {
                    fa = usize::from(ObjRef::from_u32(x).slot) + 1;
                    fb = usize::from(ObjRef::from_u32(y).slot) + 1;
                    let (Some(sx), Some(sy)) = (live(g, x), live(g, y)) else {
                        continue;
                    };
                    let bf = zone::battlefield(g.regions().n);
                    let on = |g: &mut G, si: usize| {
                        g.regions().slots.get(si).is_some_and(|s| s.zone == bf)
                    };
                    if !on(g, sx) || !on(g, sy) {
                        continue;
                    }
                    let v = d.view();
                    let (Some(ex), Some(ey)) = (chars::get(&v, sx), chars::get(&v, sy)) else {
                        continue;
                    };
                    // CR 701.14b: both must be creatures.
                    if chars::types(&ex) & crate::control::combat::ty::CREATURE == 0
                        || chars::types(&ey) & crate::control::combat::ty::CREATURE == 0
                    {
                        continue;
                    }
                    let (px, py) = (
                        i32::from(ex.power).max(0) as u32,
                        i32::from(ey.power).max(0) as u32,
                    );
                    if px > 0 {
                        self.stage(crate::exec::damage(x, y, px, false), pc)?;
                    }
                    if py > 0 {
                        self.stage(crate::exec::damage(y, x, py, false), pc)?;
                    }
                }
                Ok(())
            }
            _ => Err(ExecError::Unsupported(op)),
        }
    }
}
