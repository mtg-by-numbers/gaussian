//! `gx-compile::filter::operand_reg`: a compare against a value a routine
//! computed into a register before the scan (CR 608.2h: "the answer is
//! determined only once, when the effect is applied"). The routine
//! (`routine::operand`) emits the computation and hands its `(value,
//! register)` pairs in [`Scratch::regs`]; the operand names the register and
//! the engine copies it into the filter context at the op. A value the
//! routine did not compute keeps `engine:filter number`.

use gx_ir::value::Value;
use gx_prog::filter::{Operand, needs, operand::kind};

use super::{Refusal, Scratch, operand::NUMBER};

/// The [`needs`] bits a routine site fills for these operands: every routine
/// site that tests a filter (`FOR_EACH_OBJ`, `COUNT`, `TEST`, `SEARCH`,
/// `CHOOSE_OBJ`, a look's choice) copies its registers in.
pub(super) const AT_ROUTINE: u16 = needs::OPERANDS;

/// The operand for `v` (one of `sx.regs`) and the constant folded into the atom.
pub(super) fn compile(v: &Value, sx: &Scratch<'_>) -> Result<(Operand, i16), Refusal> {
    let (_, r) = sx
        .regs
        .iter()
        .find(|(w, _)| w == v)
        .ok_or_else(|| Refusal::from(NUMBER))?;
    Ok((
        Operand {
            kind: kind::REG,
            reg: *r,
            ..Operand::NONE
        },
        0,
    ))
}
