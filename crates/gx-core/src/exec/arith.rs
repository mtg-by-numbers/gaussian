//! `gx-core::exec::arith`: register arithmetic and comparison ops (CR 107.1, 608.2b).
//!
//! Design: [02-ir-program-filters.md, "Op catalogue"](../../../../docs/hld/02-ir-program-filters.md#op-catalogue)
//! and "Evaluation model" (D14).

use gx_prog::op::{Arg, Opcode};

use super::{Exec, ExecError, Routine};

impl Exec<'_> {
    /// Executes `Add | Sub | Mul | Div | DivUp | Min | Max | Eq | Ne | Lt | Le`
    /// (CR 107.1). A dead input propagates deadness to destination `a` (CR 608.2b).
    pub(super) fn arith_op(
        &mut self,
        routine: &Routine<'_>,
        op: Opcode,
        [a, b, c]: [Arg; 3],
        pc: u16,
    ) -> Result<(), ExecError> {
        let (x, y) = match (self.val(routine, b, pc, op)?, self.val(routine, c, pc, op)?) {
            (Some(x), Some(y)) => (x, y),
            _ => {
                self.kill(a);
                return Ok(());
            }
        };
        let (sx, sy) = (x as i32, y as i32);
        let r = match op {
            Opcode::Add => x.wrapping_add(y),
            Opcode::Sub => x.wrapping_sub(y),
            Opcode::Mul => x.wrapping_mul(y),
            Opcode::Div | Opcode::DivUp => {
                if sy == 0 {
                    return Err(ExecError::DivideByZero(pc));
                }
                // CR 107.1a: DIV rounds down (toward -inf), DIV_UP up.
                let q = sx.wrapping_div(sy);
                let frac = sx.wrapping_rem(sy) != 0;
                let same = (sx < 0) == (sy < 0);
                let r = match op {
                    Opcode::DivUp if frac && same => q.wrapping_add(1),
                    Opcode::Div if frac && !same => q.wrapping_sub(1),
                    _ => q,
                };
                r as u32
            }
            Opcode::Min => sx.min(sy) as u32,
            Opcode::Max => sx.max(sy) as u32,
            Opcode::Eq => (x == y) as u32,
            Opcode::Ne => (x != y) as u32,
            Opcode::Lt => (sx < sy) as u32,
            _ => (sx <= sy) as u32,
        };
        self.set(a, r);
        Ok(())
    }
}
