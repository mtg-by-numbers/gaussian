//! `gx-compile::layout::split`: whether an activated ability's choice of
//! mana types splits into one ability per type (CR 605.1a, 106.1, 608.2d).

use gx_ir::cost::{Cost, CostPart, FlexList, FlexPip};
use gx_ir::effect::Body;

use super::{ability_row, routine};
use crate::filter::{Refusal, Subtypes};

/// One mana ability a split makes: its cost, its body and the colour bit its
/// controller's commander identity must have (CR 903.4f), else 0.
pub type Part = (Cost, Body, u8);

/// The costs `cost` stands for when it has exactly one hybrid `{a/b}` pip: one
/// per half, the pip replaced by one fixed pip of that half (CR 107.4e). A mana
/// ability announces nothing, so paying and choosing happen inside one
/// activation (CR 605.3b) and the half is chosen by choosing the ability. Any
/// other cost (none, two flex pips, a Phyrexian or two-generic one) stays one
/// cost, so the cost's own refusal stands.
fn halves(cost: &Cost) -> Vec<Cost> {
    let flex: Vec<(usize, FlexPip)> = cost
        .parts
        .iter()
        .enumerate()
        .filter_map(|(i, p)| match p {
            CostPart::Mana(m) => Some(m.flex.iter().map(move |f| (i, f))),
            _ => None,
        })
        .flatten()
        .collect();
    let [(at, FlexPip::Hybrid(a, b))] = flex.as_slice() else {
        return vec![cost.clone()];
    };
    [*a, *b]
        .into_iter()
        .map(|c| {
            let mut one = cost.clone();
            if let Some(CostPart::Mana(m)) = one.parts.get_mut(*at) {
                let mut rest = FlexList::EMPTY;
                m.flex
                    .iter()
                    .filter(|f| *f != FlexPip::Hybrid(*a, *b))
                    .for_each(|f| {
                        rest.push(f);
                    });
                m.flex = rest;
                if let Some(p) = m.pips.get_mut(c as usize) {
                    *p += 1;
                }
            }
            one
        })
        .collect()
}

/// The abilities an activated ability with a choice of mana types compiles to
/// ([`routine::mana_choices`]), when it is a mana ability (CR 605.1a, 106.1);
/// `None` when it has no choice or is no mana ability, which then chooses
/// the type on resolution (CR 608.2d). A cost with one hybrid pip splits too,
/// one ability per half ([`halves`]), each half with every body in order.
pub fn mana_split(
    cost: &Cost,
    limits: &gx_ir::ability::Limits,
    body: &Body,
    st: &Subtypes,
) -> Result<Option<Vec<Part>>, Refusal> {
    let Some(split) = routine::mana_choices(body)? else {
        return Ok(None);
    };
    let parts: Vec<Part> = halves(cost)
        .into_iter()
        .flat_map(|c| split.iter().map(move |(b, id)| (c.clone(), b.clone(), *id)))
        .collect();
    let mana = |(c, b, id): &Part| ability_row(c, limits, b, st, *id).is_ok_and(|r| r.mana);
    Ok(Some(parts).filter(|v| v.first().is_none_or(mana)))
}
