//! `gx-compile::filter::operand`: the right side of a filter compare that is
//! not a constant. One dispatcher by [`Value`] kind, one file per kind, so
//! each lane that builds a kind edits only its own file (design-filters
//! section 2). [`place`] gives the atom its comparison flag
//! ([`cmp::OPND0`] or [`cmp::OPND1`]) and constant, and records the operand
//! the site evaluates; a kind that is not built refuses
//! `engine:filter number`. Whether the site fills what the filter reads is
//! checked once the filter is built ([`super::fills`]).

use gx_ir::value::Value;
use gx_prog::filter::{MAX_OPERANDS, cmp};

use super::{Refusal, Scratch, Site, Subtypes};

/// The refusal of a number the filter cannot read yet.
pub(super) const NUMBER: &str = "engine:filter number";

/// The [`cmp`] operand flag and constant for compare right side `v` at
/// `site`, or the refusal. The announced X is operand 0 unstored; any other
/// value is stored in `sx`, one slot per distinct operand.
pub(super) fn place(
    v: &Value,
    site: Site,
    st: &Subtypes,
    sx: &Scratch<'_>,
) -> Result<(u8, i16), Refusal> {
    let (o, k) = match v {
        // CR 107.3m: X copied into a register by the routine (a triggered
        // ability's own X), read there and not off the stack object.
        Value::X if site == Site::Routine && sx.regs.iter().any(|(w, _)| *w == Value::X) => {
            super::operand_reg::compile(v, sx)?
        }
        // CR 107.3a, 601.2b: the announced X.
        Value::X => {
            super::operand_x::compile(site)?;
            sx.x.set(true);
            return Ok((cmp::OPND0, 0));
        }
        // CR 608.2h: at a routine site every computed value is read once,
        // into a register, before the op.
        _ if site == Site::Routine => super::operand_reg::compile(v, sx)?,
        // CR 107.3a: a count of objects, or arithmetic over reads.
        Value::Count(_) | Value::Expr(_) => super::operand_read::compile(v, site, st)?,
        Value::Bound(_) | Value::Kicks | Value::Share(_) | Value::Fixed(_) | Value::When(..) => {
            return Err(NUMBER.into());
        }
    };
    let mut ops = sx.ops.borrow_mut();
    let i = match ops.iter().position(|x| *x == o) {
        Some(i) => i,
        None if ops.len() < MAX_OPERANDS => {
            ops.push(o);
            ops.len() - 1
        }
        None => return Err(NUMBER.into()),
    };
    Ok((if i == 0 { cmp::OPND0 } else { cmp::OPND1 }, k))
}
