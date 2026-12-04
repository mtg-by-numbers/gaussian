//! `gx-compile::filter::operand`: the right side of a filter compare that is
//! not a constant. One dispatcher by [`Value`] kind, one file per kind, so
//! each lane that builds a kind edits only its own file (design-filters
//! section 2). The dispatcher returns the comparison flag the atom carries
//! ([`cmp::OPND0`] or [`cmp::OPND1`]); a kind that is not built refuses
//! `engine:filter number`.

use gx_ir::value::Value;
use gx_prog::filter::cmp;

use super::{Refusal, Site};

/// The refusal of a number the filter cannot read yet.
pub(super) const NUMBER: &str = "engine:filter number";

/// The [`cmp`] operand flag for compare right side `v` at `site`, or the refusal.
pub(super) fn compile(v: &Value, site: Site) -> Result<u8, Refusal> {
    match v {
        // CR 107.3a, 601.2b: the announced X.
        Value::X => super::operand_x::compile(site).map(|()| cmp::OPND0),
        // CR 107.3a: a count of objects, or arithmetic over reads.
        Value::Count(_) | Value::Expr(_) => super::operand_read::compile(v, site),
        // CR 608.2h: a value a routine bound to a register earlier.
        Value::Bound(_) | Value::Kicks | Value::Share(_) => super::operand_reg::compile(v, site),
        Value::Fixed(_) => Err(NUMBER.into()),
    }
}
