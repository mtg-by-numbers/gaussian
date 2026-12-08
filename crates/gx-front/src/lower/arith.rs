//! `gx-front::lower::arith`: the arith lowering family: numbers computed from other numbers (CR 107.1).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `Multiply`, `Add`, `Subtract` | `Expr::Mul`, `Add`, `Sub` over two numbers | 107.1 |
//! | `Divide` | `Expr::Div`, `Rounding::Up` or `Down` (none given: down) | 107.1a |
//! | `Aggregate` of `Maximum` or `Sum` | `Expr::Most`, `Sum` over a set of a power, toughness or mana value | 208.1, 202.3 |
//! | `CountPlayers` of all players or the opponents of you | `Expr::Players` | 102.1 |
//! | `PlayerNumber` `Life` of a player the lowering names | `Expr::Life` | 119.1 |
//! | `PlayerNumber` `CommanderColorIdentity` of the ability's controller | `Expr::IdentityColours` | 903.4, 903.4f |
//! | `ObjectProperty` `CurrentOrLastKnown` of `Power`, `Toughness` or `ManaValue` of `Source`, `Target` or `Paid` (the object a cost sacrificed, CR 400.7j) | `Expr::Of` | 608.2h, 208.1, 202.3, 400.7j |
//! | `ObjectProperty` `CurrentOrLastKnown` of `Power`, `Toughness` or `ManaValue` of `EventSubject` | `Expr::Sum` over the one-member event group | 603.2, 608.2h, 208.1, 202.3 |
//! | `ObjectProperty` `CurrentOrLastKnown` of `ColorCount` of `EventSubject` ("the number of that spell's colors"; no other object) | `Expr::Sum(Prop::ColorCount, EventGroup)` | 603.2, 105.2, 202.2 |
//! | `ObjectProperty` `CurrentOrLastKnown` of `Power`, `Toughness` or `ManaValue` of `Query { index: 0, Transition }` an earlier sacrifice moved ("that creature's toughness") | `Expr::Sum` over `ObjSet::Moved(i)` (the compile reads it before the move) | 608.2c, 608.2h, 208.1, 202.3 |
//! | `TimesKicked` of `Source` | `Value::Kicks` | 702.33d |
//! | `ManaSpent` (`Count`, `DistinctColors`, `MaximumPerColor`) of `Source`, `Target` or `EventSubject` | `Expr::ManaSpent`, `ManaSpentColours`, `ManaSpentMaxColour` | 601.2h, 207.2c, 105.4 |
//!
//! Operands lower through `super::filter::number`, so a number nests; a
//! tree deeper than [`DEPTH`] refuses `shape:expression depth`. Any other
//! `Expr::` kind, and a set or player this family does not take, give
//! `None`: today's refusal by the kind.
//!
//! CR 400.7j: the object an activated cost moved is the `Query`
//! `CostObjects{component: [k], payment: Activation, phase: Before, view:
//! Inputs}`, whose four kinds this family registers so the census does not
//! refuse the card by its kind scan; `Paid` is read only as a property.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{number as operand, obj_ref, player_ref, player_set, set};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::arith::{Expr, Round};
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet, Prop};
use gx_ir::value::Value as Num;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "Expr::Multiply",
    "Expr::Add",
    "Expr::Subtract",
    "Expr::Divide",
    "Rounding::Down",
    "Rounding::Up",
    "Expr::Aggregate",
    "Aggregation::Maximum",
    "Aggregation::Sum",
    "Expr::CountPlayers",
    "Expr::PlayerNumber",
    "PlayerNumber::Life",
    "PlayerNumber::CommanderColorIdentity",
    "Operation::BindValue",
    "Expr::BoundValue",
    "Expr::ObjectProperty",
    "Information::CurrentOrLastKnown",
    // CR 400.7j: "the creature this cost sacrificed" is a query over the
    // activation's own cost parts, read as `ObjRef::Paid`.
    "ObjectSet::CostObjects",
    "CostObjectView::Inputs",
    "PaymentRef::Activation",
    "ObjectPhase::Before",
    "Expr::TimesKicked",
    "Expr::ManaSpent",
    "SpentManaAggregation::Count",
    "SpentManaAggregation::DistinctColors",
    "SpentManaAggregation::MaximumPerColor",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "arith/11";

/// The deepest nesting of computed numbers a card may use.
pub const DEPTH: usize = 4;

/// Lowers an `Effect` instruction whose operation is `BindValue` (CR 608.2h).
pub fn bind_value(a: &Value) -> Result<Effect, Refusal> {
    let id = a
        .get("result")
        .and_then(Value::int)
        .and_then(|n| u8::try_from(n).ok())
        .ok_or_else(|| shape("bound value id"))?;
    let val = a
        .get("operation")
        .map(args)
        .and_then(|o| o.get("value"))
        .unwrap_or(&Value::Null);
    Ok(Effect::BindValue(id, operand(val)?))
}

/// The number an `Expr` `v` lowers to, or `None` for today's refusal by
/// its `Expr::` kind (`super::filter::number`, its last arm).
pub fn number(v: &Value) -> Option<Result<Num, Refusal>> {
    if kind(v) == Some("BoundValue") {
        return Some(
            args(v)
                .int()
                .and_then(|n| u8::try_from(n).ok())
                .map(Num::Bound)
                .ok_or_else(|| shape("bound value id")),
        );
    }
    // CR 702.33d: the number of times this object was kicked.
    if kind(v) == Some("TimesKicked") {
        return Some(match kind(args(v)) {
            Some("Source") => Ok(Num::Kicks),
            _ => Err("Expr::TimesKicked".to_owned()),
        });
    }
    let e = match kind(v)? {
        k @ ("Multiply" | "Add" | "Subtract") => pair(k, args(v)),
        "Divide" => divide(args(v)),
        "Aggregate" => aggregate(args(v))?,
        "CountPlayers" => match player_set(args(v)) {
            Ok(p @ (PlayerSet::All | PlayerSet::Opponents(gx_ir::filter::PlayerRef::You))) => {
                Ok(Expr::Players(p))
            }
            _ => return None,
        },
        "PlayerNumber" => {
            let a = args(v);
            let p = a.get("player").unwrap_or(&Value::Null);
            match a.get("number").and_then(Value::str) {
                // CR 903.4, 903.4f: the cost pays one life per colour in the
                // activator's commanders' colour identity, so only the
                // activator itself is this family's.
                Some("CommanderColorIdentity") => {
                    if player_ref(p).ok()? != PlayerRef::You {
                        return None;
                    }
                    Ok(Expr::IdentityColours(PlayerRef::You))
                }
                Some("Life") => Ok(Expr::Life(player_ref(p).ok()?)),
                _ => return None,
            }
        }
        "ObjectProperty" => Ok(object_property(args(v))?),
        "ManaSpent" => mana_spent(args(v)),
        _ => return None,
    };
    Some(e.and_then(|e| {
        let n = Num::Expr(Box::new(e));
        if depth(&n) > DEPTH {
            Err(shape("expression depth"))
        } else {
            Ok(n)
        }
    }))
}

/// `Multiply`, `Add` or `Subtract` of two numbers.
fn pair(k: &str, a: &Value) -> Result<Expr, Refusal> {
    let [l, r] = a.arr().unwrap_or(&[]) else {
        return Err(shape("operands"));
    };
    let (l, r) = (operand(l)?, operand(r)?);
    Ok(match k {
        "Multiply" => Expr::Mul(l, r),
        "Add" => Expr::Add(l, r),
        _ => Expr::Sub(l, r),
    })
}

/// `Divide`: numerator over denominator, rounded as the text says (CR 107.1a).
fn divide(a: &Value) -> Result<Expr, Refusal> {
    let round = match a.get("rounding") {
        None | Some(Value::Null) => Round::Down,
        Some(r) => match r.str() {
            Some("Down") => Round::Down,
            Some("Up") => Round::Up,
            other => return Err(format!("Rounding::{}", other.unwrap_or("?"))),
        },
    };
    let n = operand(a.get("numerator").unwrap_or(&Value::Null))?;
    let d = operand(a.get("denominator").unwrap_or(&Value::Null))?;
    Ok(Expr::Div(n, d, round))
}

/// `Aggregate`: the greatest or the total of a characteristic over a set;
/// any other aggregation or property gives `None`.
fn aggregate(a: &Value) -> Option<Result<Expr, Refusal>> {
    let p = match a.get("property").and_then(Value::str)? {
        "Power" => Prop::Power,
        "Toughness" => Prop::Toughness,
        "ManaValue" => Prop::ManaValue,
        _ => return None,
    };
    let most = match a.get("aggregation").and_then(Value::str)? {
        "Maximum" => true,
        "Sum" => false,
        _ => return None,
    };
    Some(set(a.get("objects").unwrap_or(&Value::Null)).map(|s| {
        if most {
            Expr::Most(p, s)
        } else {
            Expr::Sum(p, s)
        }
    }))
}

/// `ObjectProperty`: one object's power, toughness, mana value or number of
/// colours (CR 105.2), current or
/// last known (CR 608.2h, 208.1, 202.3); any other information, property or
/// object reference gives `None`. The object a trigger fired for is read as
/// the total over its one-member event group (CR 603.2).
fn object_property(a: &Value) -> Option<Expr> {
    if a.get("information").and_then(Value::str) != Some("CurrentOrLastKnown") {
        return None;
    }
    let p = match a.get("property").and_then(Value::str)? {
        "Power" => Prop::Power,
        "Toughness" => Prop::Toughness,
        "ManaValue" => Prop::ManaValue,
        // CR 105.2, 202.2: "the number of that spell's colors".
        "ColorCount" => Prop::ColorCount,
        _ => return None,
    };
    // CR 603.2, 608.2h: a single-event trigger's group has one member, and a
    // member that has left is read from its held image (`gx-core::exec::each`).
    if kind(a.get("object").unwrap_or(&Value::Null)) == Some("EventSubject") {
        return Some(Expr::Sum(p, ObjSet::EventGroup));
    }
    // A colour count is read by `GET` of the event's object alone: neither a
    // moved object's capture nor a paid object's leg carries one.
    if p == Prop::ColorCount {
        return None;
    }
    // CR 608.2c, 608.2h: "that creature", the one an earlier instruction of
    // the body moved (`m1_thisway` marks the `Transition`), as it last existed.
    if let Some(s) = moved_one(a.get("object").unwrap_or(&Value::Null)) {
        return Some(Expr::Sum(p, s));
    }
    let o = match obj_ref(a.get("object").unwrap_or(&Value::Null)).ok()? {
        o @ (ObjRef::Source | ObjRef::Target(_) | ObjRef::Paid(_)) => o,
        // Neither is a routine operand: the source's card is a filter atom,
        // and no routine holds the object the source is attached to.
        ObjRef::AttachedToSource | ObjRef::AttachedToSourceLki | ObjRef::SourceCard => return None,
        // M1L-19 (seam M1-IR2): not lowered here until that lane builds them.
        ObjRef::TargetBecame(_) | ObjRef::SourceBecame | ObjRef::EventDestination => return None,
        // SK-E1 (seam 12-04): read above as the one-member event group.
        ObjRef::EventSubject => return None,
    };
    Some(Expr::Of(p, o))
}

/// `Moved(i)` when `v` is `Query { index: 0, objects: Transition }` whose
/// `Transition` the `m1_thisway` lane resolved to effect `i`; `None` for any
/// other object or an unresolved reference (its kind keeps the refusal).
fn moved_one(v: &Value) -> Option<ObjSet> {
    let a = args(v);
    let objects = a.get("objects")?;
    if kind(v) != Some("Query")
        || a.get("index").and_then(Value::int) != Some(0)
        || kind(objects) != Some("Transition")
    {
        return None;
    }
    match set(objects) {
        Ok(s @ ObjSet::Moved(_)) => Some(s),
        _ => None,
    }
}

/// `ManaSpent`: mana spent to cast an object (CR 601.2h, 207.2c, 105.4).
fn mana_spent(a: &Value) -> Result<Expr, Refusal> {
    let obj_v = a.get("object").unwrap_or(&Value::Null);
    let obj = if kind(obj_v) == Some("EventSubject") {
        ObjRef::EventSubject
    } else {
        match obj_ref(obj_v)? {
            o @ (ObjRef::Source | ObjRef::Target(_)) => o,
            _ => return Err(shape("mana spent object")),
        }
    };
    let flt = a.get("filter").unwrap_or(&Value::Null);
    let snow = match flt.get("snow") {
        Some(Value::Bool(b)) => *b,
        _ => return Err(shape("mana spent filter")),
    };
    let colors = match flt.get("colors").unwrap_or(&Value::Null) {
        Value::Null => None,
        Value::Arr(list) => {
            let mut mask = 0u8;
            for c in list {
                let bit = match c.str() {
                    Some("White") => 1 << 0,
                    Some("Blue") => 1 << 1,
                    Some("Black") => 1 << 2,
                    Some("Red") => 1 << 3,
                    Some("Green") => 1 << 4,
                    Some("Colorless") => 1 << 5,
                    _ => return Err(shape("mana spent color")),
                };
                mask |= bit;
            }
            Some(mask)
        }
        _ => return Err(shape("mana spent filter")),
    };
    match a.get("aggregation").and_then(Value::str) {
        Some("Count") => {
            if snow && colors.is_some() {
                return Err(shape("mana spent snow color"));
            }
            let mask = colors.unwrap_or(0x3F) | if snow { 0x40 } else { 0 };
            Ok(Expr::ManaSpent(obj, mask))
        }
        Some("DistinctColors") => {
            if snow || colors.is_some() {
                return Err(shape("mana spent filter"));
            }
            Ok(Expr::ManaSpentColours(obj))
        }
        Some("MaximumPerColor") => {
            if snow || colors.is_some() {
                return Err(shape("mana spent filter"));
            }
            Ok(Expr::ManaSpentMaxColour(obj))
        }
        other => Err(format!("SpentManaAggregation::{}", other.unwrap_or("?"))),
    }
}

/// The nesting of computed numbers in `n`: 0 for a plain number.
fn depth(n: &Num) -> usize {
    let Num::Expr(e) = n else { return 0 };
    1 + match &**e {
        Expr::Mul(a, b) | Expr::Add(a, b) | Expr::Sub(a, b) | Expr::Div(a, b, _) => {
            depth(a).max(depth(b))
        }
        _ => 0,
    }
}
