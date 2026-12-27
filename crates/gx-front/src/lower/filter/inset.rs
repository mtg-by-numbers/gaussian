//! `gx-front::lower::filter::inset`: compositional lowering for
//! `ObjectFilter::InSet` and `ObjectSet::Matching` (CR 109.2, 109.4, 608.2).
//!
//! - `ObjectFilter::InSet(s)` lowers membership in a finite or zone-described
//!   set (`One`, single-place `Targets`, non-variable `Union`, `Zone`,
//!   `InZone`, `Matching`) into an equivalent [`Filter`]. Variable-count target
//!   words (`xrun::RUN`, `m1_t4::big_word`) stay refused so a run of X targets
//!   is never collapsed to a single place (CR 107.3a, 601.2c).
//! - `ObjectSet::Matching { filter, objects }` intersects the inner [`ObjSet`]
//!   with `filter` via [`restrict_set`] over `Zone`, `MovedWhere`, and `Union`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{and, filter, in_zone_scope, object_kind, refuse, same_object, still_exiled, zone};
use crate::json::Value;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::filter::{Filter, ObjRef, ObjSet};

/// Membership test `x ∈ s` for an `ObjectFilter::InSet(s)` node `v` (CR 109.2, 608.2c).
pub(super) fn in_set(v: &Value, s: &Value) -> Result<Filter, Refusal> {
    if s.get(crate::lower::xrun::RUN).is_some() || crate::lower::lanes::m1_t4::big_word(s) {
        return refuse("ObjectFilter", v);
    }
    let a = args(s);
    match kind(s) {
        Some("One") => same_object(a),
        Some("Targets") => a
            .int()
            .and_then(|n| u8::try_from(n).ok())
            .map(|k| Filter::SameObject(ObjRef::Target(k)))
            .ok_or_else(|| shape("object targets")),
        Some("Union") => {
            let xs = a.arr().unwrap_or(&[]);
            if xs.is_empty() {
                return refuse("ObjectFilter", v);
            }
            let mut arms = Vec::with_capacity(xs.len());
            for x in xs {
                push_disjunct(&mut arms, in_set(v, x)?);
            }
            Ok(match arms.len() {
                1 => arms.pop().unwrap(),
                _ => Filter::AnyOf(arms),
            })
        }
        Some("Zone") => {
            let z = in_zone_scope(a.get("scope").unwrap_or(&Value::Null))?;
            let k = object_kind(a.get("kind").unwrap_or(&Value::Null))?;
            let f = filter(a.get("filter").unwrap_or(&Value::Null))?;
            Ok(and(z, and(k, f)))
        }
        Some("InZone") => {
            if let Some(all) = still_exiled(a) {
                return in_set(v, all);
            }
            let inner = in_set(v, a.get("objects").unwrap_or(&Value::Null))?;
            let z = Filter::Zone(zone(a.get("zone").and_then(Value::str))?);
            Ok(and(inner, z))
        }
        Some("Matching") => {
            let inner = in_set(v, a.get("objects").unwrap_or(&Value::Null))?;
            let pred = filter(a.get("filter").unwrap_or(&Value::Null))?;
            Ok(and(inner, pred))
        }
        _ => refuse("ObjectFilter", v),
    }
}

/// Flattens `AnyOf` arms produced by `ObjectFilter::InSet` while leaving every
/// other arm intact (CR 608.2c: allows `gx-compile::routine::members` to batch
/// multi-target sets such as `AnyOf([InSet(Targets(0)), InSet(Targets(1))])`).
pub(super) fn any_of(a: &Value) -> Result<Filter, Refusal> {
    let mut out = Vec::new();
    for x in a.arr().unwrap_or(&[]) {
        let lowered = filter(x)?;
        if kind(x) == Some("InSet") {
            push_disjunct(&mut out, lowered);
        } else {
            out.push(lowered);
        }
    }
    Ok(Filter::AnyOf(out))
}

fn push_disjunct(out: &mut Vec<Filter>, f: Filter) {
    match f {
        Filter::AnyOf(xs) => out.extend(xs),
        other => out.push(other),
    }
}

/// Whether `a` (the arguments of `ObjectSet::Zone`) is `Zone { Shared(Stack),
/// Spell, filter: InSet(run_word) }`, where `run_word` is an `xrun` target word
/// (CR 601.2c, 608.2b): returns `ObjSet::RunWord` directly so variable-count
/// spell-exile words resolve with per-target legality recheck.
pub(super) fn stack_run_word(a: &Value) -> bool {
    let f = a.get("filter").unwrap_or(&Value::Null);
    a.get("scope")
        .and_then(|s| s.get("Shared"))
        .and_then(Value::str)
        == Some("Stack")
        && a.get("kind").and_then(Value::str) == Some("Spell")
        && kind(f) == Some("InSet")
        && args(f).get(crate::lower::xrun::RUN).is_some()
}

/// Whether `f` asks only about an object's present characteristics or status,
/// never about past events ("attacked this turn", "dealt damage this turn",
/// "entered this turn"). A zone scan cannot answer past-event filters for
/// objects that have already left the zone (CR 508.1a, 608.2i).
pub(super) fn present_state_only(f: &Value) -> bool {
    match kind(f) {
        Some("AllOf" | "AnyOf") => args(f)
            .arr()
            .is_some_and(|xs| xs.iter().all(present_state_only)),
        Some("Not") => present_state_only(args(f)),
        Some("Condition" | "History" | "ArrivedThisTurn" | "DamagedBy") | None => false,
        Some(_) => true,
    }
}

/// Restricts a lowered [`ObjSet`] to members also passing `pred` (CR 109.2,
/// 608.2c): exact for zone sets, post-move filtered sets, and unions of them.
/// Returns `None` for sets whose IR carries no post-filter (e.g. `Created`,
/// `One`, pre-move `Moved`).
pub(super) fn restrict_set(s: ObjSet, pred: Filter) -> Option<ObjSet> {
    match s {
        ObjSet::Zone {
            zone,
            players,
            filter: zf,
        } => Some(ObjSet::Zone {
            zone,
            players,
            filter: and(zf, pred),
        }),
        ObjSet::MovedWhere(i, f0) => Some(ObjSet::MovedWhere(i, Box::new(and(*f0, pred)))),
        ObjSet::Union(arms) => arms
            .into_iter()
            .map(|arm| restrict_set(arm, pred.clone()))
            .collect::<Option<Vec<_>>>()
            .map(ObjSet::Union),
        _ => None,
    }
}

/// Whether `v` is an `ObjectSet::Union` or an `ObjectSet::Matching` wrapping
/// one, so `count_objects` can distribute and sum disjoint zones.
pub(super) fn is_union_set(v: &Value) -> bool {
    match kind(v) {
        Some("Union") => true,
        Some("Matching") => is_union_set(args(v).get("objects").unwrap_or(&Value::Null)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use crate::json::parse;
    use crate::lower::filter::{filter, set, set_list};
    use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Relation, Zone};

    fn parse_v(s: &str) -> crate::json::Value {
        parse(s.as_bytes()).expect("valid json")
    }

    #[test]
    fn inset_lowers_one_targets_union_zone_matching_and_refuses_xrun() {
        let one = parse_v(r#"{"kind":"InSet","args":{"kind":"One","args":{"kind":"Source"}}}"#);
        assert_eq!(filter(&one).unwrap(), Filter::SameObject(ObjRef::Source));

        let tgt = parse_v(r#"{"kind":"InSet","args":{"kind":"Targets","args":1}}"#);
        assert_eq!(filter(&tgt).unwrap(), Filter::SameObject(ObjRef::Target(1)));

        let union = parse_v(
            r#"{"kind":"AnyOf","args":[
                {"kind":"InSet","args":{"kind":"Union","args":[
                    {"kind":"Targets","args":0},{"kind":"Targets","args":1}
                ]}},
                {"kind":"InSet","args":{"kind":"Targets","args":2}}
            ]}"#,
        );
        assert_eq!(
            filter(&union).unwrap(),
            Filter::AnyOf(vec![
                Filter::SameObject(ObjRef::Target(0)),
                Filter::SameObject(ObjRef::Target(1)),
                Filter::SameObject(ObjRef::Target(2)),
            ])
        );

        let zone = parse_v(
            r#"{"kind":"InSet","args":{"kind":"Zone","args":{
                "scope":{"Players":{"zone":"Graveyard","players":{"kind":"One","args":{"kind":"AbilityController"}}}},
                "kind":"Card",
                "filter":{"kind":"CardType","args":"Artifact"}
            }}}"#,
        );
        assert_eq!(
            filter(&zone).unwrap(),
            Filter::AllOf(vec![
                Filter::Zone(Zone::Graveyard),
                Filter::Owner(Relation::You),
                Filter::AllOf(vec![Filter::Card, Filter::Type(CardType::Artifact)]),
            ])
        );

        let xrun = parse_v(
            r#"{"kind":"InSet","args":{"kind":"Union","args":[{"kind":"Targets","args":0}],"x_run_word":true}}"#,
        );
        assert_eq!(filter(&xrun).unwrap_err(), "ObjectFilter::InSet");

        let big = parse_v(
            r#"{"kind":"InSet","args":{"kind":"Union","args":[{"kind":"Targets","args":0}],"up_to_set":true}}"#,
        );
        assert_eq!(filter(&big).unwrap_err(), "ObjectFilter::InSet");
    }

    #[test]
    fn matching_intersects_zone_and_distributes_over_union() {
        let m = parse_v(
            r#"{"kind":"Matching","args":{
                "filter":{"kind":"Blocking"},
                "objects":{"kind":"Zone","args":{
                    "scope":{"Shared":"Battlefield"},
                    "kind":"Permanent",
                    "filter":{"kind":"CardType","args":"Creature"}
                }}
            }}"#,
        );
        assert_eq!(
            set(&m).unwrap(),
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::AllOf(vec![
                    Filter::Permanent,
                    Filter::Type(CardType::Creature),
                    Filter::Blocking,
                ]),
            }
        );

        let mu = parse_v(
            r#"{"kind":"Matching","args":{
                "filter":{"kind":"CardType","args":"Artifact"},
                "objects":{"kind":"Union","args":[
                    {"kind":"Zone","args":{"scope":{"Shared":"Battlefield"},"kind":"Permanent","filter":{"kind":"Any"}}},
                    {"kind":"Zone","args":{"scope":{"Shared":"Exile"},"kind":"Card","filter":{"kind":"Any"}}}
                ]}
            }}"#,
        );
        let mut out = Vec::new();
        set_list(&mu, &mut out).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(
            out[0],
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Artifact)]),
            }
        );
        assert_eq!(
            out[1],
            ObjSet::Zone {
                zone: Zone::Exile,
                players: None,
                filter: Filter::AllOf(vec![Filter::Card, Filter::Type(CardType::Artifact)]),
            }
        );

        let created = parse_v(
            r#"{"kind":"Matching","args":{
                "filter":{"kind":"CardType","args":"Creature"},
                "objects":{"kind":"Created","args":0}
            }}"#,
        );
        assert_eq!(set(&created).unwrap_err(), "ObjectSet::Matching");

        let history = parse_v(
            r#"{"kind":"Matching","args":{
                "filter":{"kind":"Condition","args":{"kind":"Compare","args":{
                    "left":{"kind":"EventHistory","args":{"event":{"Object":{"event":"Attacks",
                        "objects":{"kind":"SameObject","args":{"kind":"Candidate"}}}},
                        "measure":"Occurrences","window":"ThisTurn"}},
                    "test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}
                }}},
                "objects":{"kind":"Zone","args":{
                    "scope":{"Shared":"Battlefield"},
                    "kind":"Permanent",
                    "filter":{"kind":"CardType","args":"Creature"}
                }}
            }}"#,
        );
        assert_eq!(set(&history).unwrap_err(), "ObjectSet::Matching");
    }

    #[test]
    fn stack_run_word_lowers_to_run_word() {
        let s = parse_v(
            r#"{"kind":"Zone","args":{
                "scope":{"Shared":"Stack"},
                "kind":"Spell",
                "filter":{"kind":"InSet","args":{
                    "kind":"Union",
                    "args":[{"kind":"Targets","args":0}],
                    "x_run_word":true
                }}
            }}"#,
        );
        assert_eq!(set(&s).unwrap(), ObjSet::RunWord);
    }
}
