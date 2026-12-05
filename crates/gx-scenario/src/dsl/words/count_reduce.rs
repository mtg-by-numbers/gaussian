//! `gx-scenario::dsl::words::count_reduce`: the `reduce-by-count` card-table
//! word (CR 601.2f, 118.7a).
//!
//! `reduce-by-count battlefield "TYPES"`: this spell costs {1} less for each
//! permanent of any of the types on the battlefield, whoever controls it.
//! `reduce-by-count graveyard "TYPES"`: {1} less for each card of any of the
//! types in its caster's graveyard.
//!
//! Parsing is tooling: it allocates.

use super::{Def, Problem};
use crate::dsl::def::TYPES;
use crate::dsl::{Cur, err};
use gx_prog::casting::flag;

pub(super) fn reduce_by_count(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let extra = match c.word("battlefield or graveyard")? {
        "battlefield" => flag::ANY_CONTROLLER,
        "graveyard" => flag::FROM_YARD,
        w => return err(line, format!("reduce-by-count zone {w:?}")),
    };
    let mut types = 0u16;
    for w in c.string("card types")?.split_whitespace() {
        let Some(i) = TYPES.iter().position(|t| *t == w) else {
            return err(line, format!("reduce-by-count card type {w:?}"));
        };
        types |= 1 << i;
    }
    if types == 0 {
        return err(line, "reduce-by-count: no card type");
    }
    d.cr2_costs.reduce_by_count.push((types, extra));
    Ok(())
}
