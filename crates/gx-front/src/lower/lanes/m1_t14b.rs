//! `gx-front::lower::lanes::m1_t14b`: the M1T-14b lane's lowering.
//!
//! A static pump whose power and toughness are both the greatest mana value
//! among the controller's commanders in the command zone and on the
//! battlefield (CR 613.4c, 202.3, 903.3) lowers here, because the shared
//! static path takes only a constant or one count ([`lower::statics`]). The
//! release spells the amount as an `Aggregate` of `Maximum` over a two-arm
//! `Union` (to g0.22.0) or over `AnyZone` of "a commander you own" (from
//! g0.22.4, which lowers to the same two arms); this lane answers only those shapes, lowers each arm through
//! the shared filter lowering, and hands the rest of the ability to
//! [`super::super::statics::scope`]. Every other static keeps today's
//! lowering and refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::change::Change;
use gx_ir::filter::{Filter, ObjSet, Prop, Relation, Zone};
use gx_ir::statics::StaticAbility;
use gx_ir::value::Value as Num;

/// The parser kinds this lane lowers (joined to `lower::lowered`). Every kind
/// it meets is already lowered by a family; this lane adds one *shape* of
/// `Ability::Static`, not a new kind.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    ability: Some(static_commander_mv),
    ..Hooks::NONE
};

/// A static ability whose one change is a pump of the greatest mana value
/// among its controller's commanders, in the command zone or on the
/// battlefield (CR 613.4c, 202.3, 903.3). `None` for every other shape, which
/// keeps the shared lowering.
fn static_commander_mv(a: &Value) -> Answer<Ability> {
    let mut s = a;
    while super::super::kind(s) == Some("WithPresentation") {
        s = super::super::args(s).get("ability")?;
    }
    if super::super::kind(s) != Some("Static") {
        return None;
    }
    let x = super::super::args(s);
    if super::super::kind(x) != Some("Ordinary") {
        return None;
    }
    super::super::statics::check_keys(x, &["kind", "affected", "changes"]).ok()?;
    let [c] = x.get("changes")?.arr()? else {
        return None;
    };
    if super::super::kind(c) != Some("Pump") {
        return None;
    }
    let ca = super::super::args(c);
    let (p, t) = (
        commander_mv(ca.get("power")?)?,
        commander_mv(ca.get("toughness")?)?,
    );
    if p != t {
        return None;
    }
    let scope = super::super::statics::scope(x.get("affected")?).ok()?;
    Some(Ok(Ability::Static(StaticAbility {
        scope,
        changes: vec![Change::PumpExpr {
            power: p,
            toughness: t,
        }],
        cond: None,
    })))
}

/// The `Expr::Most` of mana value over the command-zone and battlefield
/// commander sets, when `v` is exactly that `Aggregate`; `None` for every
/// other set or aggregation.
fn commander_mv(v: &Value) -> Option<Num> {
    if super::super::kind(v) != Some("Aggregate") {
        return None;
    }
    let a = super::super::args(v);
    if a.get("aggregation").and_then(Value::str) != Some("Maximum")
        || a.get("property").and_then(Value::str) != Some("ManaValue")
    {
        return None;
    }
    let arms = commander_arms(a.get("objects")?)?;
    Some(Num::Expr(Box::new(Expr::Most(
        Prop::ManaValue,
        ObjSet::Union(arms),
    ))))
}

/// The two arms of the release's `Union`: one command-zone set of commanders
/// its controller owns and one battlefield set of the same. Any other union,
/// order, or filter is `None`.
fn commander_arms(v: &Value) -> Option<Vec<ObjSet>> {
    if super::super::kind(v) == Some("AnyZone") {
        return any_zone_arms(super::super::args(v));
    }
    if super::super::kind(v) != Some("Union") {
        return None;
    }
    let [a, b] = super::super::args(v).arr()? else {
        return None;
    };
    let (a, b) = (
        super::super::filter::set(a).ok()?,
        super::super::filter::set(b).ok()?,
    );
    let (za, zb) = (commander_zone(&a)?, commander_zone(&b)?);
    if !((za == Zone::Command && zb == Zone::Battlefield)
        || (za == Zone::Battlefield && zb == Zone::Command))
    {
        return None;
    }
    Some(vec![a, b])
}

/// "Your commanders" in every zone, as the release reads it from g0.22.4
/// (`AnyZone` of "a commander you own"): the same two arms, which
/// `gx-compile`'s count reads as the commanders wherever they are (CR 903.3,
/// 903.3e). Any other filter is `None`.
fn any_zone_arms(f: &Value) -> Option<Vec<ObjSet>> {
    let filter = super::super::filter::filter(f).ok()?;
    let mut has = (false, false);
    if !commander_filter(&filter, &mut has) || has != (true, true) {
        return None;
    }
    Some(
        [Zone::Command, Zone::Battlefield]
            .into_iter()
            .map(|zone| ObjSet::Zone {
                zone,
                players: None,
                filter: filter.clone(),
            })
            .collect(),
    )
}

/// The zone a commander set names, when its filter is "a commander you own"
/// and it is a card or a permanent in the command zone or on the battlefield.
fn commander_zone(s: &ObjSet) -> Option<Zone> {
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = s
    else {
        return None;
    };
    if players.is_some() || !matches!(zone, Zone::Command | Zone::Battlefield) {
        return None;
    }
    let mut has = (false, false);
    if !commander_filter(filter, &mut has) || has != (true, true) {
        return None;
    }
    Some(*zone)
}

/// Folds one conjunction of a commander set's filter into "is a commander"
/// and "is owned by the ability's controller"; `Card` and `Permanent` name
/// the zone's object kind and carry no further test.
fn commander_filter(f: &Filter, has: &mut (bool, bool)) -> bool {
    match f {
        Filter::AllOf(v) => v.iter().all(|x| commander_filter(x, has)),
        Filter::Commander => {
            has.0 = true;
            true
        }
        Filter::Owner(Relation::You) => {
            has.1 = true;
            true
        }
        Filter::Card | Filter::Permanent => true,
        _ => false,
    }
}
