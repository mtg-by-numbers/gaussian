//! `gx-compile::layout::split`: whether an activated ability's choice of
//! mana types splits into one ability per type (CR 605.1a, 106.1, 608.2d), and
//! a cost that is paid one way of several into one per way (CR 601.2b, 602.2b).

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

/// The abilities that one activated ability compiles to: one for each type of a choice of mana types
/// ([`mana_split`]), else one for each way to pay its cost. Its player chooses by choosing the ability.
pub fn several(
    cost: &Cost,
    limits: &gx_ir::ability::Limits,
    body: &Body,
    st: &Subtypes,
) -> Result<Option<Vec<Part>>, Refusal> {
    let split = mana_split(cost, limits, body, st)?;
    let ways = || Some(ways(cost, st)?.into_iter().map(|c| (c, body.clone(), 0)));
    Ok(split.or_else(|| Some(ways()?.collect())))
}

/// The costs that `cost` stands for where one of its parts is paid one way of several ("{3} or {B}, {T}"), in
/// printed order, each with the parts that are always paid (CR 601.2b, 602.2b). A forage is one part, though it's
/// paid one way of two (CR 701.61a).
pub(crate) fn ways(cost: &Cost, st: &Subtypes) -> Option<Vec<Cost>> {
    let choice = |p: &CostPart| match p {
        CostPart::OneOf(ways) if super::parts::leg(p, st).is_err() => Some(ways.clone()),
        _ => None,
    };
    let (at, ways) = cost
        .parts
        .iter()
        .enumerate()
        .find_map(|(i, p)| Some((i, choice(p)?)))?;
    let with = |way: Cost| {
        let mut one = cost.clone();
        one.parts.splice(at..=at, way.parts);
        one
    };
    // Wrong compile (scenario mutant): the ability has the first way alone.
    let n = if crate::toggle::on("ability-cost-paid-the-first-way") {
        1
    } else {
        ways.len()
    };
    Some(ways.into_iter().take(n).map(with).collect())
}

/// Gives the once-only limits of `r`, one of the abilities that one ability compiles to, the `key` that they
/// share (CR 602.5b). A number of uses above one is counted for each by itself: no such ability is split.
pub(super) fn share(r: &mut super::AbilityRow, key: u16) -> Result<(), Refusal> {
    use gx_prog::spell::leg::ONCE_PER_TURN;
    use gx_prog::spell_legs::{MAX_PER_TURN, ONCE_EVER};
    for l in &mut r.legs {
        match l.kind {
            ONCE_PER_TURN | ONCE_EVER => l.n = key,
            MAX_PER_TURN => return Err("engine:uses of a split ability".into()),
            _ => {}
        }
    }
    Ok(())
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
    // CR 605.1a: one with a target, and a loyalty ability, is no mana ability, wherever its choice stands.
    if !body.targets.is_empty() || super::parts::loyalty(cost) {
        return Ok(None);
    }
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
/// per-type abilities of a "could produce" body, or of one of "any colour among"
/// some objects (CR 106.5): when no permanent could make any of the types the split has, the activation is still legal and adds no
/// mana. Its body adds zero of each type, which is what the leg reads
/// (`gx_prog::spell_legs::COULD_NONE`); `None` for any other ability.
fn none(cost: &Cost, limits: &gx_ir::ability::Limits, split: &[(Body, u8)]) -> Option<Part> {
    use gx_ir::ability::ActCond;
    use gx_ir::effect::Effect;
    // A hybrid cost splits into halves, each its own cost: not built.
    if !matches!(
        limits.cond,
        Some(ActCond::CouldProduce(_) | ActCond::ColourAmong { .. })
    ) || halves(cost).len() != 1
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
        .find(|e| matches!(e, Effect::AddMana(_) | Effect::AddManaMarked(..)));
    *at.ok_or_else(refused)? = Effect::AddMana(types);
    Ok(Some((cost.clone(), body, gx_prog::spell::IDENTITY_NONE)))
}

/// Whether `body` is the one [`none`] or [`no_colour`] makes: it adds zero of every type it names.
pub fn is_none(body: &Body) -> bool {
    use gx_ir::effect::Effect;
    matches!(body.effects.as_slice(), [Effect::AddMana(v)] if !v.is_empty() && v.iter().all(|&(_, n)| n == 0))
}
