//! `gx-core::exec` mana ops beyond `ADD_MANA` (CR 106.1, 106.4).
//!
//! `POOL_COUNT` reads a seat's pool: how much mana of one type, or of every
//! type, it holds. Every other op that reaches [`Exec::mana_step`] ends the
//! routine [`ExecError::Unsupported`]. The count adds the units of all
//! restriction classes and attributes of the type, so "double the mana of a
//! type" (CR 701.10f) adds that many unrestricted units.
//!
//! Cost: none; it runs only for an op nothing else runs. `POOL_COUNT` reads
//! at most 12 pool cells and writes one register.

use gx_prog::op::{Instr, Opcode};
use gx_state::event::{EmitStore, mana};
use gx_view::derive::{Buffer, Source};

use super::{Exec, ExecError, Routine};

/// `POOL_COUNT`'s `c` for every type at once.
pub const ALL_TYPES: u32 = 6;

impl Exec<'_> {
    /// Runs an op no other arm routes.
    pub(super) fn mana_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let _ = d;
        if ins.op != Opcode::PoolCount {
            return Err(ExecError::Unsupported(ins.op));
        }
        let [a, b, c] = ins.args;
        let op = ins.op;
        let bad = ExecError::Operand { pc, op };
        let (Some(s), Some(ty)) = (self.val(routine, b, pc, op)?, self.val(routine, c, pc, op)?)
        else {
            return Ok(());
        };
        let s = Self::seat(g, s, pc, op)?;
        if ty > ALL_TYPES {
            return Err(bad);
        }
        let n: u32 = crate::mana::pool(g, s)
            .iter()
            .filter(|&&cell| {
                mana::count(cell) != 0
                    && (ty == ALL_TYPES || u32::from(mana::ty(mana::key_of(cell))) == ty)
            })
            .map(|&cell| u32::from(mana::count(cell)))
            .sum();
        self.set(a, n);
        Ok(())
    }
}
