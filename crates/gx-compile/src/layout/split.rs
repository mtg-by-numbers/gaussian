//! `gx-compile::layout::split`: whether an activated ability's choice of
//! mana types splits into one ability per type (CR 605.1a, 106.1, 608.2d).

use gx_ir::effect::Body;

use super::{ability_row, routine};
use crate::filter::{Refusal, Subtypes};

/// The bodies an activated ability with a choice of mana types compiles to
/// ([`routine::mana_choices`]), when it is a mana ability (CR 605.1a, 106.1);
/// `None` when it has no choice or is no mana ability, which then chooses
/// the type on resolution (CR 608.2d).
pub fn mana_split(
    cost: &gx_ir::cost::Cost,
    limits: &gx_ir::ability::Limits,
    body: &Body,
    st: &Subtypes,
) -> Result<Option<Vec<(Body, u8)>>, Refusal> {
    let split = routine::mana_choices(body)?;
    let mana = |(b, id): &(Body, u8)| ability_row(cost, limits, b, st, *id).is_ok_and(|r| r.mana);
    Ok(split.filter(|v| v.first().is_none_or(mana)))
}
