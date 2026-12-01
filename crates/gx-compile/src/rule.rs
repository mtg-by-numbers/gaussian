//! `gx-compile::rule`: rule-changing static effects, such as what may attack or block (CR 613.11, 508.1), as layer parts.
//!
//! A [`Rule`] is one part of the rules layer (CR 613.11, after the layers):
//! its [`Op::Rule`](crate::statics::Op::Rule) carries the rule's bit in the
//! word `gx_view::chars::ch_flag` holds, shifted down by four (the bits
//! here are the view's, `CANT_ATTACK >> 4` and so on; a test in
//! `gx-bench` holds the two lists equal). A static's part takes the
//! static's scope; a continuous effect's the effect's recipient
//! ([`crate::effects`]).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::Refusal;
use crate::statics::{Op, PartRow, Scope};
use gx_ir::rule::Rule;

/// The object can't attack (`ch_flag::CANT_ATTACK >> 4`).
pub const CANT_ATTACK: u8 = 1;
/// The object can't block (`ch_flag::CANT_BLOCK >> 4`).
pub const CANT_BLOCK: u8 = 2;
/// The object can't be blocked (`ch_flag::CANT_BE_BLOCKED >> 4`).
pub const CANT_BE_BLOCKED: u8 = 4;

/// The rule bits of `x`.
pub const fn bits(x: &Rule) -> u8 {
    match x {
        Rule::CantAttack => CANT_ATTACK,
        Rule::CantBlock => CANT_BLOCK,
        Rule::CantBeBlocked => CANT_BE_BLOCKED,
    }
}

/// The part op of a rule change `x`.
pub const fn op(x: &Rule) -> Op {
    Op::Rule(bits(x))
}

/// Compiles a rule change `x` of a static whose scope is `sc` into one part row.
pub fn part(x: &Rule, sc: &Scope) -> Result<PartRow, Refusal> {
    Ok(PartRow {
        op: op(x),
        scope: *sc,
    })
}
