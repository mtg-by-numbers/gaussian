//! `gx-compile::filter::operand_read`: a compare against a value read from the
//! game (a count, a property of a reference, a life total, the greatest or
//! the total over a set). Not built: refuses `engine:filter number`.

use gx_ir::value::Value;

use super::{Refusal, Site, operand::NUMBER};

pub(super) fn compile(_v: &Value, _site: Site) -> Result<u8, Refusal> {
    Err(NUMBER.into())
}
