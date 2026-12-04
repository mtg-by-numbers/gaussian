//! `gx-compile::filter::operand_reg`: a compare against a value a routine
//! computed into a register before the scan (CR 608.2h). Not built: refuses
//! `engine:filter number`.

use gx_ir::value::Value;

use super::{Refusal, Site, operand::NUMBER};

pub(super) fn compile(_v: &Value, _site: Site) -> Result<u8, Refusal> {
    Err(NUMBER.into())
}
