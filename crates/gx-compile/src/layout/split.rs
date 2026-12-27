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
    let mut parts: Vec<Part> = halves(cost)
        .into_iter()
        .flat_map(|c| split.iter().map(move |(b, id)| (c.clone(), b.clone(), *id)))
        .collect();
    parts.extend(none(cost, limits, &split));
    parts.extend(no_colour(cost, &split)?);
    let mana = |(c, b, id): &Part| ability_row(c, limits, b, st, *id).is_ok_and(|r| r.mana);
    Ok(Some(parts).filter(|v| v.first().is_none_or(mana)))
}

/// The ability that stands for "no type to produce" (CR 106.7) beside the
/// per-type abilities of a "could produce" body: when no permanent could make
/// any of the types the split has, the activation is still legal and adds no
/// mana. Its body adds zero of each type, which is what the leg reads
/// (`gx_prog::spell_legs::COULD_NONE`); `None` for any other ability.
fn none(cost: &Cost, limits: &gx_ir::ability::Limits, split: &[(Body, u8)]) -> Option<Part> {
    use gx_ir::ability::ActCond;
    use gx_ir::effect::Effect;
    // A hybrid cost splits into halves, each its own cost: not built.
    if !matches!(limits.cond, Some(ActCond::CouldProduce(_)))
        || halves(cost).len() != 1
        || crate::toggle::on("could-twin-dropped")
    {
        return None;
    }
    let (first, _) = split.first()?;
    let mut types = Vec::new();
    for (b, _) in split {
        let [Effect::AddMana(v)] = b.effects.as_slice() else {
            return None;
        };
        let &[(m, 1)] = v.as_slice() else {
            return None;
        };
        if !types.contains(&m) {
            types.push(m);
        }
    }
    let mut body = first.clone();
    body.effects = vec![Effect::AddMana(types.into_iter().map(|m| (m, 0)).collect())];
    Some((cost.clone(), body, 0))
}

/// The ability that stands for an identity with no colour (CR 106.5, 903.4f)
/// beside the per-colour abilities of a body limited to the commander's
/// identity: the activation is legal and adds no mana. Its body is the first
/// one with the mana it adds replaced by zero of each colour; `None` for a
/// split with no identity limit.
fn no_colour(cost: &Cost, split: &[(Body, u8)]) -> Result<Option<Part>, Refusal> {
    use gx_ir::effect::Effect;
    if split.iter().any(|&(_, id)| id == 0) {
        return Ok(None);
    }
    let refused = || Refusal::from("engine:identity mana with no colour");
    let Some((first, _)) = split.first() else {
        return Ok(None);
    };
    // A hybrid cost splits into halves, each its own cost: not built.
    if halves(cost).len() != 1 {
        return Err(refused());
    }
    let types = split
        .iter()
        .filter_map(|&(_, id)| crate::cmdr::colour(id))
        .map(|m| (m, 0))
        .collect();
    let mut body = first.clone();
    let at = body
        .effects
        .iter_mut()
        .find(|e| matches!(e, Effect::AddMana(_) | Effect::AddManaWhenSpent(_)));
    *at.ok_or_else(refused)? = Effect::AddMana(types);
    Ok(Some((cost.clone(), body, gx_prog::spell::IDENTITY_NONE)))
}

/// Whether `body` is the one [`none`] or [`no_colour`] makes: it adds zero of every type it names.
pub fn is_none(body: &Body) -> bool {
    use gx_ir::effect::Effect;
    matches!(body.effects.as_slice(), [Effect::AddMana(v)] if !v.is_empty() && v.iter().all(|&(_, n)| n == 0))
}
