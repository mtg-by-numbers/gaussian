//! `gx-compile::routine::m1p_castcond`: a way to cast that counts only while a
//! condition holds, the condition beside its packed record (CR 601.2f, 118.9,
//! 601.3d): `casting::Rows::conds`, served as `Program::cast_extra`.
//!
//! The condition is a row the engine answers with no event
//! (`cond::OUTSIDE_TRIGGER`), asked for the caster as the spell is begun or its
//! cost determined. The card may then still be where it is cast from, so a
//! count of a zone off the battlefield leaves the card itself out (CR 601.2a).
//! Any other kind of condition refuses.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md#total-cost-6012f); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use crate::casting::{Rows, pips_of};
use crate::filter::{Refusal, Subtypes, zone_code};
use gx_ir::casting::Casting;
use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Value;
use gx_prog::casting::{self as prog, flag};
use gx_prog::filter::cmp;
use gx_prog::spell::{Cond as Row, cond};

/// Appends the record of `If(k, rule)` and its condition to `rows`; `why`, the
/// packed records' refusal, for a rule or a condition not read this way.
pub(crate) fn row(
    k: &Cond,
    rule: &Casting,
    st: &Subtypes,
    rows: &mut Rows,
    why: Refusal,
) -> Result<(), Refusal> {
    let has = |f: fn(&prog::Casting) -> bool| rows.records.iter().any(f);
    let record = match rule {
        Casting::ReduceSelf(pips) => prog::Casting {
            flags: flag::REDUCE,
            pips: pips_of(pips)?,
            ..Default::default()
        },
        // CR 118.9a: one alternative cost; the stage pays one leg a cast.
        Casting::AlternativeCost(c)
            if !rows
                .records
                .iter()
                .any(|r| r.alternative() || r.alt.kind != 0) =>
        {
            crate::casting::alternative(c, st)?
        }
        // Flash while the condition holds: the flash-for record with no surcharge.
        Casting::FlashFor(m) if m.is_empty() && !has(prog::Casting::flash_for) => prog::Casting {
            flags: flag::FLASH_FOR,
            ..Default::default()
        },
        _ => return Err(why),
    };
    let Some(c) = asked(k, st) else {
        return Err(why);
    };
    let at = u8::try_from(rows.records.len())
        .ok()
        .filter(|&n| usize::from(n) < prog::MAX_PER_FACE)
        .ok_or("engine:casting records")?;
    rows.records.push(record);
    rows.conds.push((at, c));
    Ok(())
}

/// The row asked for `k`, `None` when a cast cannot ask it.
fn asked(k: &Cond, st: &Subtypes) -> Option<Row> {
    let (k, apart) = without_source(k);
    let c = crate::replace::turn::repl_cond(&k, st, false).ok()?;
    let counts = c.kind == cond::COUNT;
    let field = 1u8 << zone_code(Zone::Battlefield);
    if counts && !apart && !c.filter.only_zone(field) {
        return None;
    }
    // Only the kinds a card of the release asks and a scenario proves. A
    // history tally is written only for a program known to read it, and a
    // condition about the card has no object before the cast.
    let read = matches!(
        c.kind,
        cond::COUNT | cond::OPP_COUNT | cond::ACTIVE | cond::LIFE
    );
    // "Zero or more" always holds: a lowering that lost its number.
    let always = c.kind != cond::ACTIVE && c.cmp == cmp::GE && c.value == 0;
    (read && !always).then_some(c)
}

/// `k` with the source left out of a count of a zone off the battlefield, and
/// whether it was.
fn without_source(k: &Cond) -> (Cond, bool) {
    match k {
        Cond::Not(x) => {
            let (x, apart) = without_source(x);
            (Cond::Not(Box::new(x)), apart)
        }
        Cond::Compare(Value::Count(set), op, n) => match &**set {
            ObjSet::Zone {
                zone,
                players,
                filter,
            } if *zone != Zone::Battlefield => {
                let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
                let set = ObjSet::Zone {
                    zone: *zone,
                    players: players.clone(),
                    filter: Filter::AllOf(vec![filter.clone(), other]),
                };
                (
                    Cond::Compare(Value::Count(Box::new(set)), *op, n.clone()),
                    true,
                )
            }
            _ => (k.clone(), false),
        },
        _ => (k.clone(), false),
    }
}
