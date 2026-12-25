//! `gx-compile::filter::dnf`: the disjunctive form of a filter, and the
//! multi-type peel a target spec reads (`Target.types`, CR 115.1).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_ir::filter::{CardType, Filter};
use gx_prog::filter::{self as pf, atom, cmp};

use super::clause::clause;
use super::{Dnf, Lit, Refusal, Scratch, Site, Subtypes, literal, type_bit, word};

const MAX_WORK: usize = 32;

/// Card-type bitmask of a pure card-type disjunction (`Type` or nested `AnyOf`
/// of types), `None` if any branch names anything else.
fn type_mask(f: &Filter) -> Option<u16> {
    match f {
        Filter::Type(t) => Some(1u16 << type_bit(*t)),
        Filter::AnyOf(v) if !v.is_empty() => v
            .iter()
            .try_fold(0u16, |acc, x| type_mask(x).map(|m| acc | m)),
        _ => None,
    }
}

/// Peels one multi-type card-type disjunction out of `f` into a `Target.types`
/// bitmask (CR 115.1), returning `(types_mask, remainder)`. Single-type filters
/// stay in the filter so existing layouts are unchanged.
pub fn peel_types(f: &Filter) -> (u16, Filter) {
    if let Some(m) = type_mask(f).filter(|m| m.count_ones() > 1) {
        return (m, Filter::Any);
    }
    let Filter::AllOf(v) = f else {
        return (0, f.clone());
    };
    let best = v
        .iter()
        .enumerate()
        .filter_map(|(i, x)| type_mask(x).filter(|m| m.count_ones() > 1).map(|m| (i, m)))
        .max_by_key(|&(_, m)| m.count_ones());
    let Some((idx, mask)) = best else {
        return (0, f.clone());
    };
    let rest: Vec<Filter> = v
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != idx)
        .map(|(_, x)| x.clone())
        .collect();
    let rem = match rest.len() {
        0 => Filter::Any,
        1 => rest.into_iter().next().unwrap_or(Filter::Any),
        _ => Filter::AllOf(rest),
    };
    (mask, rem)
}

/// The six permanent card types (CR 110.4a).
const PERM_TYPES: u16 = (1 << type_bit(CardType::Artifact))
    | (1 << type_bit(CardType::Battle))
    | (1 << type_bit(CardType::Creature))
    | (1 << type_bit(CardType::Enchantment))
    | (1 << type_bit(CardType::Land))
    | (1 << type_bit(CardType::Planeswalker));

/// Whether `v` (an `AnyOf` list) contains all six permanent card types
/// (CR 110.4a), returning the remaining extra branches so the six types can
/// fold to one [`atom::TYPE_ANY`] check over [`PERM_TYPES`].
fn six_permanent_types(v: &[Filter]) -> Option<Vec<Filter>> {
    let mut seen = 0u16;
    let mut other = Vec::new();
    for x in v {
        if let Filter::Type(t) = *x
            && (1u16 << type_bit(t)) & PERM_TYPES != 0
        {
            seen |= 1u16 << type_bit(t);
        } else {
            other.push(x.clone());
        }
    }
    (seen == PERM_TYPES).then_some(other)
}

/// Whether `v` (an `AnyOf` list) contains all five colours W, U, B, R, G
/// (CR 105.2: equivalent to `!Colourless` alongside any extra branches).
fn five_colours(v: &[Filter]) -> Option<Vec<Filter>> {
    let mut seen = 0u8;
    let mut other = Vec::new();
    for x in v {
        if let Filter::Colour(c) = *x {
            seen |= 1u8 << (c as u8);
        } else {
            other.push(x.clone());
        }
    }
    if seen == 0x1f {
        other.push(Filter::Not(Box::new(Filter::Colourless)));
        Some(other)
    } else {
        None
    }
}

fn product(a: Dnf, b: Dnf) -> Result<Dnf, Refusal> {
    let mut out = Vec::new();
    for x in &a {
        for y in &b {
            let mut c = x.clone();
            c.extend_from_slice(y);
            if clause(&c)?.is_none() {
                continue;
            }
            out.push(c);
            if out.len() > MAX_WORK {
                return Err("compile:filter clauses".into());
            }
        }
    }
    Ok(out)
}

/// The literal for a set of `Subtype` arms: `EQ` any of them, `NE` none.
fn subtype_set(
    subs: &[Filter],
    neg: bool,
    st: &Subtypes,
    sx: &Scratch<'_>,
) -> Result<Lit, Refusal> {
    let mut ids = Vec::new();
    for x in subs {
        if let Filter::Subtype(n) = x {
            ids.push(st.id(n)?);
        }
    }
    ids.sort_unstable();
    ids.dedup();
    if ids.len() > pf::MAX_SUBS {
        return Err("compile:filter subtypes".into());
    }
    let mut all = sx.sets.borrow_mut();
    let at = all.iter().position(|s| *s == ids).unwrap_or_else(|| {
        all.push(ids);
        all.len() - 1
    });
    Ok(Lit::Atom(
        atom::SUBTYPE_IN,
        if neg { cmp::NE } else { cmp::EQ },
        at as i16,
    ))
}

pub(super) fn dnf(
    f: &Filter,
    neg: bool,
    site: Site,
    st: &Subtypes,
    sx: &Scratch<'_>,
) -> Result<Dnf, Refusal> {
    let conj = |v: &[Filter]| -> Result<Dnf, Refusal> {
        let mut acc: Dnf = vec![Vec::new()];
        for x in v {
            acc = product(acc, dnf(x, neg, site, st, sx)?)?;
        }
        Ok(acc)
    };
    let disj = |v: &[Filter]| -> Result<Dnf, Refusal> {
        if !neg {
            let mut work = five_colours(v);
            let slice = work.as_deref().unwrap_or(v);
            let mut acc: Dnf = Vec::new();
            if let Some(other) = six_permanent_types(slice) {
                acc.push(vec![Lit::Atom(atom::TYPE_ANY, cmp::EQ, PERM_TYPES as i16)]);
                work = Some(other);
            }
            if let Some(folded) = work {
                for x in &folded {
                    acc.extend(dnf(x, false, site, st, sx)?);
                }
                return Ok(acc);
            }
        }
        let mut acc: Dnf = Vec::new();
        for x in v {
            acc.extend(dnf(x, neg, site, st, sx)?);
        }
        Ok(acc)
    };
    Ok(match f {
        Filter::Any if neg => Vec::new(),
        Filter::Any => vec![Vec::new()],
        Filter::Not(x) => dnf(x, !neg, site, st, sx)?,
        Filter::AllOf(v) if neg => disj(v)?,
        Filter::AllOf(v) => conj(v)?,
        // CR 205.3: two or more subtypes fold to one set atom; the rest stay arms.
        Filter::AnyOf(v) if v.iter().filter(|x| matches!(x, Filter::Subtype(_))).count() > 1 => {
            let (subs, rest): (Vec<_>, Vec<_>) = word::cut(v)
                .iter()
                .cloned()
                .partition(|x| matches!(x, Filter::Subtype(_)));
            let lit = vec![subtype_set(&subs, neg, st, sx)?];
            if neg {
                product(vec![lit], conj(&rest)?)?
            } else {
                let mut acc = vec![lit];
                acc.extend(disj(&rest)?);
                acc
            }
        }
        Filter::AnyOf(v) if neg => conj(&word::cut(v))?,
        Filter::AnyOf(v) => disj(&word::cut(v))?,
        // CR 113.7: the source of an ability on the stack matches the inner filter.
        Filter::AbilityOf(_) if neg => return Err("engine:not an ability of filter".into()),
        Filter::AbilityOf(x) => product(
            vec![super::stack::of_source()],
            dnf(x, false, site, st, sx)?,
        )?,
        other => vec![vec![literal(other, neg, site, st, sx)?]],
    })
}
