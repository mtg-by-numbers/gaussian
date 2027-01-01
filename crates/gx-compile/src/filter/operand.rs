//! `gx-compile::filter::operand`: the right side of a filter compare that is
//! not a constant. One dispatcher by [`Value`] kind, one file per kind, so
//! each lane that builds a kind edits only its own file (design-filters
//! section 2). [`place`] gives the atom its comparison flag
//! ([`cmp::OPND0`] or [`cmp::OPND1`]) and constant, and records the operand
//! the site evaluates; a kind that is not built refuses
//! `engine:filter number`. Whether the site fills what the filter reads is
//! checked once the filter is built ([`super::fills`]).

use gx_ir::arith::Expr;
use gx_ir::value::Value;
use gx_prog::filter::{MAX_OPERANDS, cmp};

use super::{Refusal, Scratch, Site, Subtypes};

/// The refusal of a number the filter cannot read yet.
pub(crate) const NUMBER: &str = "engine:filter number";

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
        // CR 107.3m, 603.3d: a trigger announces no X; the row of the source's own entering keeps
        // the X it was cast with as its amount.
        Value::X if site == Site::TriggerTarget => (super::operand_read::CAST_X, 0),
        // CR 107.3a, 601.2b: the announced X, and "X plus 1".
        Value::X => return announced(0, site, sx),
        Value::Expr(e) if site != Site::Routine && x_plus(e).is_some() => {
            return announced(x_plus(e).unwrap_or(0), site, sx);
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

/// The announced X plus the constant `k`: operand 0, unstored (CR 107.3a, 601.2b).
fn announced(k: i32, site: Site, sx: &Scratch<'_>) -> Result<(u8, i16), Refusal> {
    super::operand_x::compile(site)?;
    sx.x.set(true);
    let k = i16::try_from(k).map_err(|_| "compile:filter constant")?;
    Ok((cmp::OPND0, k))
}

/// The constant `k` of "X plus k" (CR 107.3a); `None` for any other number.
fn x_plus(e: &Expr) -> Option<i32> {
    match e {
        Expr::Add(Value::X, Value::Fixed(k)) | Expr::Add(Value::Fixed(k), Value::X) => Some(*k),
        _ => None,
    }
}
