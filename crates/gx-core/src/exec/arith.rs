//! `gx-core::exec::arith`: register arithmetic and comparison ops (CR 107.1, 608.2b).
//!
//! Design: [02-ir-program-filters.md, "Op catalogue"](../../../../docs/hld/02-ir-program-filters.md#op-catalogue)
//! and "Evaluation model" (D14).

use gx_prog::op::{Arg, Opcode};
use gx_state::event::{EmitStore, Event, Purpose};
use gx_state::rng::ChanceSource;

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

    /// Executes `Flip | Roll` (CR 705.1, 706.1): a coin or a die for a seat. A
    /// dead operand is information about an illegal target that cannot be
    /// determined, so nothing is flipped or rolled and the destination `a`
    /// goes dead (CR 608.2b).
    pub(super) fn dice_op<G: EmitStore + ?Sized, C: ChanceSource>(
        &mut self,
        g: &mut G,
        chance: &mut C,
        routine: &Routine<'_>,
        op: Opcode,
        [a, b, c]: [Arg; 3],
        pc: u16,
    ) -> Result<(), ExecError> {
        let coin = op == Opcode::Flip;
        let (who, sides) = if coin {
            (b, Some(2))
        } else {
            (c, self.val(routine, b, pc, op)?)
        };
        let (Some(who), Some(sides)) = (self.val(routine, who, pc, op)?, sides) else {
            self.kill(a);
            return Ok(());
        };
        let s = Self::seat(g, who, pc, op)?;
        // CR 107.1b: a negative number of sides is 0, a die nobody can roll.
        let sides = if coin { sides } else { super::amount(sides) };
        if sides == 0 {
            return Err(ExecError::Operand { pc, op });
        }
        let purpose = if coin { Purpose::Coin } else { Purpose::Die };
        let (x, next) = self.chance(g, chance, purpose, sides, pc)?;
        self.stage(
            Event::chance(0, purpose, sides, x, C::FLAG).with_seat(s),
            pc,
        )?;
        self.commit(0, next);
        // `chance` refused any x >= sides, so x + 1 <= sides (F24).
        self.set(a, if coin { x } else { x.saturating_add(1) });
        Ok(())
    }
}
