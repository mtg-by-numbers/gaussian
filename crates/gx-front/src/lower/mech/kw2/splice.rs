//! Splice onto a quality (CR 702.47a, 612.10): "Splice onto [quality] [cost]"
//! lowers to [`Keyword::Splice`] for one subtype or one or more card types and a
//! plain mana cost. The compile writes the casting record
//! (`gx_compile::mech::splice`).
//!
//! Refused: `engine:splice quality` (any other filter, such as "any spell"),
//! `engine:splice cost` (a cost that is not plain mana; the engine pays those
//! legs in a later change) and `engine:splice amount`.

use super::super::{Refusal, args, cost, kind, mana_only, null};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::filter::Filter;
use gx_ir::keyword::Keyword;

/// The `SpliceOnto` arm of [`super::super::mechanic`]; `x` is the node's `args`.
pub(in super::super) fn splice(x: &Value) -> Result<Ability, Refusal> {
    if !null(x.get("amount")) {
        return Err("engine:splice amount".into());
    }
    let quality = || Refusal::from("engine:splice quality");
    let f = x
        .get("filter")
        .filter(|f| !null(Some(f)))
        .ok_or_else(quality)?;
    let onto = match kind(f) {
        Some("Subtype") => args(f)
            .str()
            .filter(|s| !s.is_empty())
            .map(|s| Filter::Subtype(crate::lower::filter::subtype(s).to_owned())),
        Some("CardType") => card_type(f),
        Some("AnyOf") => args(f)
            .arr()
            .filter(|a| !a.is_empty())
            .and_then(|a| a.iter().map(card_type).collect::<Option<Vec<_>>>())
            .map(Filter::AnyOf),
        _ => None,
    }
    .ok_or_else(quality)?;
    let c = x
        .get("cost")
        .map(cost)
        .and_then(Result::ok)
        .filter(|c: &Cost| {
            mana_only(c).is_some() && matches!(c.parts.as_slice(), [CostPart::Mana(_)])
        })
        .ok_or_else(|| Refusal::from("engine:splice cost"))?;
    Ok(Ability::Keyword(Keyword::Splice {
        onto: Box::new(onto),
        cost: Box::new(c),
    }))
}

/// One `CardType` filter node as a [`Filter::Type`].
fn card_type(f: &Value) -> Option<Filter> {
    (kind(f) == Some("CardType"))
        .then(|| args(f).str())
        .flatten()
        .and_then(|s| crate::lower::filter::card_type(s).ok())
        .map(Filter::Type)
}
