//! `gx-compile::pay`: the synthetic cost entries of payments made as an instruction resolves (CR 118.1, 608.2c).
//!
//! A stub: [`row`] adds nothing until the pay family fills this file. `Row.cost_rows` holds its rows (empty).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Refusal, Subtypes};
use gx_ir::card::Card;

/// A card's synthetic cost entries, one per payment its routines make.
#[derive(Clone, Debug, Default)]
pub struct Rows {}

/// Compiles the cost entries of `c`'s payments into `rows`; called once per
/// card after its abilities, and adds nothing for now.
pub fn row(c: &Card, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    let _ = (c, st, rows);
    Ok(())
}
