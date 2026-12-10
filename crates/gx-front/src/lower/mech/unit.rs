//! `gx-front::lower::mech::unit`: the parameterless `Ability::Mechanic` arms
//! (a bare keyword or a casting variant).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::super::{Refusal, null};
use crate::json::Value;
use gx_ir::ability::{Ability, Repl};
use gx_ir::casting::Casting;
use gx_ir::keyword::Keyword;

/// A parameterless `Ability::Mechanic` that lowers to a bare [`Keyword`]
/// when cost, filter and amount are all null.
pub(super) fn unit_keyword(
    x: &Value,
    k: Keyword,
    refused: &dyn Fn() -> Refusal,
) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("filter")) || !null(x.get("amount")) {
        return Err(refused());
    }
    Ok(Ability::Keyword(k))
}

/// A parameterless `Ability::Mechanic` that lowers to a [`Casting`] variant
/// when cost, filter and amount are all null.
pub(super) fn unit_casting(
    x: &Value,
    c: Casting,
    refused: &dyn Fn() -> Refusal,
) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("filter")) || !null(x.get("amount")) {
        return Err(refused());
    }
    Ok(Ability::Casting(Box::new(c)))
}

/// A parameterless `Ability::Mechanic` that lowers to a [`Repl`] variant when
/// cost, filter and amount are all null.
pub(super) fn unit_repl(
    x: &Value,
    r: Repl,
    refused: &dyn Fn() -> Refusal,
) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("filter")) || !null(x.get("amount")) {
        return Err(refused());
    }
    Ok(Ability::Replacement(r))
}
