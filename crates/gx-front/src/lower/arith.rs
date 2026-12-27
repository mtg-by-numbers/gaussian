//! `gx-front::lower::arith`: the arith lowering family: numbers computed from other numbers (CR 107.1).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `Multiply`, `Add`, `Subtract` | `Expr::Mul`, `Add`, `Sub` over two numbers | 107.1 |
//! | `Divide` | `Expr::Div`, `Rounding::Up` or `Down` (none given: down) | 107.1a |
//! | `Aggregate` of `Maximum` or `Sum` | `Expr::Most`, `Sum` over a set of a power, toughness or mana value | 208.1, 202.3 |
//! | `Aggregate` of `Minimum` | `Expr::Least` over battlefield permanents, the same characteristics | 208.1, 202.3 |
//! | `CountPlayers` of all players or the opponents of you | `Expr::Players` | 102.1 |
//! | `PlayerNumber` `Life` of a player the lowering names | `Expr::Life` | 119.1 |
//! | `CountPlayers` of `OpponentsAttackedBy` the ability's controller, `ThisTurn` | `Expr::OpponentsAttacked` | 508.6, 500.4 |
//! | `PlayerNumber` `CardsInHand` or `Permanents` of a player | `Value::Count` (`super::players::object_count`) | 402, 110.2 |
//! | `PartySize` of a player | `Expr::PartySize` | 700.8a, 700.8b |
//! | `PlayerNumber` `CommanderColorIdentity` of the ability's controller | `Expr::IdentityColours` | 903.4, 903.4f |
//! | `ObjectProperty` `CurrentOrLastKnown` of `Power`, `Toughness` or `ManaValue` of `Source`, `Target` or `Paid` (the object a cost sacrificed, CR 400.7j) | `Expr::Of` | 608.2h, 208.1, 202.3, 400.7j |
//! | `ObjectProperty` `CurrentOrLastKnown` of `Power`, `Toughness` or `ManaValue` of `EventSubject` | `Expr::Sum` over the one-member event group (also of a block pair's "that creature") | 603.2, 608.2h, 208.1, 202.3 |
//! | `ObjectProperty` `CurrentOrLastKnown` of `ColorCount` of `EventSubject`, `Source`, `Target`, `TargetBecame`, `Picked` or `Bound` ("the number of that spell's/creature's colors") | `Expr::Sum(Prop::ColorCount, EventGroup)` or `Expr::Of(Prop::ColorCount, o)` | 603.2, 105.2, 202.2, 608.2h |
//! | `ObjectProperty` `CurrentOrLastKnown` of `Power`, `Toughness` or `ManaValue` of `Query { index: 0, Transition }` an earlier sacrifice moved ("that creature's toughness") | `Expr::Sum` over `ObjSet::Moved(i)` (the compile reads it before the move) | 608.2c, 608.2h, 208.1, 202.3 |
//! | `ObjectProperty` `CurrentOrLastKnown` of `Power`, `Toughness` or `ManaValue` of a `Result` after an earlier move of one target (`ObjRef::TargetBecame`) | `Expr::Of` | 608.2c, 400.7, 208.1, 202.3 |
//! | `TimesKicked` of `Source` | `Value::Kicks` | 702.33d |
//! | `TimesResolvedThisTurn` | `Expr::TimesResolved` (this ability's resolutions this turn, now included) | 603.7h |
//! | `ConvokeCount` of `Source` | `Expr::ConvokeCount` (an entry's counter amount) | 702.51c |
//! | `ManaSpent` of `Source`, `EventSubject` or `Target` (`Count`, `DistinctColors`, `MaximumPerColor`) | `Expr::ManaSpent`, `ManaSpentColours`, `ManaSpentMaxColour` | 601.2h, 207.2c, 105.4 |
//! | `CountDistinct` of `Powers`, `BasicLandTypes`, `CardTypes` or `Colors` over a set | `Expr::Distinct` | 208.1, 305.6, 205.2a, 105.2 |
//! | `CountCounters` of `PoisonCounter` or `RadCounter` on `Players` (`CurrentOrLastKnown`) | `Expr::PlayerCounters` | 122.1f, 122.1i |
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
use super::lanes::m1_t4::raw;
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::arith::{DistinctProp, Expr, Round};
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
    "Expr::AmongPlayers",
    "Aggregation::Maximum",
    "Aggregation::Sum",
    "Aggregation::Minimum",
    "Expr::CountPlayers",
    "PlayerSet::OpponentsAttackedBy",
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
    "PaymentRef::Casting",
    "ObjectPhase::Before",
    "Expr::TimesKicked",
    "Expr::ConvokeCount",
    "Expr::TimesResolvedThisTurn",
    "Expr::ManaSpent",
    "SpentManaAggregation::Count",
    "SpentManaAggregation::DistinctColors",
    "SpentManaAggregation::MaximumPerColor",
    "Expr::CountDistinct",
    "Expr::PartySize",
    "DistinctProperty::Powers",
    "DistinctProperty::BasicLandTypes",
    "DistinctProperty::CardTypes",
    "DistinctProperty::Colors",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "arith/24";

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
    // CR 603.7h: the times this ability has resolved this turn, now included.
    if kind(v) == Some("TimesResolvedThisTurn") {
        return Some(Ok(Num::Expr(Box::new(Expr::TimesResolved))));
    }
    // CR 702.51c: the creatures that convoked this object's spell.
    if kind(v) == Some("ConvokeCount") {
        return Some(match kind(args(v)) {
            Some("Source") => Ok(Num::Expr(Box::new(Expr::ConvokeCount(ObjRef::Source)))),
            _ => Err("Expr::ConvokeCount".to_owned()),
        });
    }
    // CR 402, 110.2: a player's number that is a count of objects.
    if kind(v) == Some("PlayerNumber")
        && let Some(r) = super::players::object_count(args(v))
    {
        return Some(r);
    }
    let e = match kind(v)? {
        k @ ("Multiply" | "Add" | "Subtract") => pair(k, args(v)),
        "Divide" => divide(args(v)),
        "Aggregate" => aggregate(args(v))?,
        "AmongPlayers" => (super::mostlife::life_extreme(v)
            == Some((super::mostlife::Extreme::Min, super::mostlife::Scope::All)))
        .then_some(Ok(Expr::LowestLife))?,
        "Maximum" => maximum_of_most(args(v))?,
        "CountPlayers" if kind(args(v)) == Some("OpponentsAttackedBy") => {
            opponents_attacked(args(args(v)))
        }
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
        "ManaSpent" => Ok(mana_spent(args(v))?),
        "CountCounters" => player_counters(args(v)),
        "CountDistinct" => distinct(args(v))?,
        // CR 700.8: the size of a player's party.
        "PartySize" => player_ref(args(v)).map(Expr::PartySize),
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

/// CR 508.6, 500.4: `OpponentsAttackedBy` of the ability's controller this
/// turn is the number of different opponents it attacked. Another attacker or
/// another window refuses by the set's name, as does the set used as players
/// (`player_set`).
fn opponents_attacked(a: &Value) -> Result<Expr, Refusal> {
    let by = player_ref(a.get("attacker").unwrap_or(&Value::Null));
    match (by, a.get("window").and_then(Value::str)) {
        (Ok(PlayerRef::You), Some("ThisTurn")) => Ok(Expr::OpponentsAttacked(PlayerRef::You)),
        _ => Err("PlayerSet::OpponentsAttackedBy".to_owned()),
    }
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

/// `Aggregate`: the greatest, the least or the total of a characteristic over a set;
/// any other aggregation or property gives `None`.
fn aggregate(a: &Value) -> Option<Result<Expr, Refusal>> {
    let p = match a.get("property").and_then(Value::str)? {
        "Power" => Prop::Power,
        "Toughness" => Prop::Toughness,
        "ManaValue" => Prop::ManaValue,
        _ => return None,
    };
    let of: fn(Prop, ObjSet) -> Expr = match a.get("aggregation").and_then(Value::str)? {
        "Maximum" => Expr::Most,
        "Minimum" => Expr::Least,
        "Sum" => Expr::Sum,
        _ => return None,
    };
    Some(set(a.get("objects").unwrap_or(&Value::Null)).map(|s| of(p, s)))
}

/// `Maximum` of two `Aggregate(Maximum, P, set)` expressions of the same
/// property (CR 202.3: "the greatest mana value among permanents you control
/// and cards in your graveyard"): folded into `Expr::Most(P, Union[a, b])`.
/// Any other `Maximum` gives `None` and keeps its `Expr::Maximum` refusal.
fn maximum_of_most(a: &Value) -> Option<Result<Expr, Refusal>> {
    let [l, r] = a.arr()? else {
        return None;
    };
    if kind(l) != Some("Aggregate") || kind(r) != Some("Aggregate") {
        return None;
    }
    let (al, ar) = (args(l), args(r));
    if al.get("aggregation").and_then(Value::str) != Some("Maximum")
        || ar.get("aggregation").and_then(Value::str) != Some("Maximum")
    {
        return None;
    }
    let (pl, pr) = (
        al.get("property").and_then(Value::str)?,
        ar.get("property").and_then(Value::str)?,
    );
    if pl != pr {
        return None;
    }
    Some(match (aggregate(al)?, aggregate(ar)?) {
        (Ok(Expr::Most(p, sa)), Ok(Expr::Most(_, sb))) => {
            Ok(Expr::Most(p, ObjSet::Union(vec![sa, sb])))
        }
        (Err(e), _) | (_, Err(e)) => Err(e),
        _ => return None,
    })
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
    let object = a.get("object").unwrap_or(&Value::Null);
    let prop_name = a.get("property").and_then(Value::str)?;
    let p = match prop_name {
        "Power" => Prop::Power,
        "Toughness" => Prop::Toughness,
        "ManaValue" => Prop::ManaValue,
        // CR 105.2, 202.2: "the number of that spell's colors".
        "ColorCount" => Prop::ColorCount,
        _ => return None,
    };
    // CR 603.2, 608.2h: a single-event trigger's group has one member, and a
    // member that has left is read from its held image (`gx-core::exec::each`).
    if kind(object) == Some("EventSubject") {
        return Some(Expr::Sum(p, ObjSet::EventGroup));
    }
    // CR 509.3d, 603.2: "that creature" of a block pair is the same one-member group.
    if kind(object) == Some("BlockPair") && obj_ref(object).is_ok_and(|o| o == ObjRef::EventSubject)
    {
        return Some(Expr::Sum(p, ObjSet::EventGroup));
    }
    // CR 608.2c, 608.2h: "that creature", the one an earlier instruction of
    // the body moved (`m1_thisway` marks the `Transition`), as it last existed.
    // A moved object's capture does not carry a colour count.
    if p != Prop::ColorCount
        && let Some(s) = moved_one(a.get("object").unwrap_or(&Value::Null))
    {
        return Some(Expr::Sum(p, s));
    }
    // CR 607.2a: a card in exile linked to the ability's source ("the exiled card").
    if let Some(s) = linked_exiled_one(object) {
        return Some(Expr::Sum(p, s));
    }
    let o = match obj_ref(object).ok()? {
        // A paid object's leg carries only power, toughness or mana value.
        ObjRef::Paid(_) if p == Prop::ColorCount => return None,
        // `TargetBecame`: the object an earlier move of target `i` made (CR 400.7,
        // 608.2c); the compiler reads the register that move left.
        o @ (ObjRef::Source
        | ObjRef::Target(_)
        | ObjRef::Paid(_)
        | ObjRef::TargetBecame(_)
        | ObjRef::Exiled(_)
        | ObjRef::Picked(_)
        | ObjRef::Bound(_)) => o,
        // Neither is a routine operand: the source's card is a filter atom,
        // and no routine holds the object the source is attached to.
        ObjRef::AttachedToSource
        | ObjRef::AttachedToSourceLki
        | ObjRef::SourceCard
        | ObjRef::HostOfTarget(_)
        | ObjRef::HostOfSourceHost
        | ObjRef::HostOfBound(_) => return None,
        // M1L-19 (seam M1-IR2): not lowered here until that lane builds them.
        ObjRef::SourceBecame | ObjRef::EventDestination => return None,
        // SK-E1 (seam 12-04): read above as the one-member event group.
        ObjRef::EventSubject
        | ObjRef::EventSpellSoleTarget
        | ObjRef::Manifested(_)
        | ObjRef::Returned(_) => return None,
    };
    Some(Expr::Of(p, o))
}

/// `Query { index: 0, objects: Zone { kind: Card, scope: Shared(Exile), filter: ExiledWith(Source) } }`
/// lowered to the source's linked exile set (CR 607.2a).
fn linked_exiled_one(v: &Value) -> Option<ObjSet> {
    if raw(v, "kind")?.str() != Some("Query") {
        return None;
    }
    let qa = raw(v, "args")?;
    if raw(qa, "index")?.int() != Some(0) {
        return None;
    }
    let z = raw(qa, "objects")?;
    if raw(z, "kind")?.str() != Some("Zone") {
        return None;
    }
    let za = raw(z, "args")?;
    if raw(za, "kind")?.str() != Some("Card")
        || raw(raw(za, "scope")?, "Shared")?.str() != Some("Exile")
    {
        return None;
    }
    let f = raw(za, "filter")?;
    if raw(f, "kind")?.str() != Some("ExiledWith")
        || raw(raw(f, "args")?, "kind")?.str() != Some("Source")
    {
        return None;
    }
    // Matched: credit exact leaf fields read (#3536).
    let qa = args(v);
    let _ = qa.get("index");
    let z = qa.get("objects")?;
    let _ = kind(z);
    let za = args(z);
    let _ = za.get("kind");
    let _ = za.get("scope").and_then(|s| s.get("Shared"));
    let f = za.get("filter")?;
    let _ = kind(f);
    let _ = kind(args(f));
    Some(ObjSet::Zone {
        zone: gx_ir::filter::Zone::Exile,
        players: None,
        filter: gx_ir::filter::Filter::ExiledWith { link: 0 },
    })
}

/// `ManaSpent`: mana or distinct colours spent to cast `object` matching
/// `filter` (CR 601.2h, 207.2c, 105.4). Any other object reference (such as
/// `Candidate`), filter combination or aggregation gives `None`.
fn mana_spent(a: &Value) -> Option<Expr> {
    let obj = a.get("object")?;
    let o = match kind(obj)? {
        "Source" => ObjRef::Source,
        "EventSubject" => ObjRef::EventSubject,
        "Target" => match obj_ref(obj).ok()? {
            o @ ObjRef::Target(_) => o,
            _ => return None,
        },
        _ => return None,
    };
    let flt = a.get("filter")?;
    let snow = match flt.get("snow")? {
        Value::Bool(b) => *b,
        _ => return None,
    };
    let colors = flt.get("colors")?;
    let plain = matches!(colors, Value::Null) && !snow;
    let mask = match (colors, snow) {
        (Value::Null, false) => 0x3F,
        (Value::Null, true) => 0x40,
        (Value::Arr(cs), false) if !cs.is_empty() => {
            let mut m = 0u8;
            for c in cs {
                m |= match c.str()? {
                    "White" => 1 << 0,
                    "Blue" => 1 << 1,
                    "Black" => 1 << 2,
                    "Red" => 1 << 3,
                    "Green" => 1 << 4,
                    "Colorless" => 1 << 5,
                    _ => return None,
                };
            }
            m
        }
        _ => return None,
    };
    match a.get("aggregation").and_then(Value::str)? {
        "Count" => Some(Expr::ManaSpent(o, mask)),
        "DistinctColors" if plain => Some(Expr::ManaSpentColours(o)),
        "MaximumPerColor" if plain => Some(Expr::ManaSpentMaxColour(o)),
        _ => None,
    }
}

/// `CountDistinct`: how many different powers, basic land types, card types
/// or colours the objects have (CR 208.1, 305.6, 205.2a, 105.2). Any other
/// property (controllers, owners, creature types) gives `None`: its
/// refusal by kind.
fn distinct(a: &Value) -> Option<Result<Expr, Refusal>> {
    let p = match a.get("property").and_then(Value::str)? {
        "Powers" => DistinctProp::Powers,
        "BasicLandTypes" => DistinctProp::BasicLandTypes,
        "CardTypes" => DistinctProp::CardTypes,
        "Colors" | "Colours" => DistinctProp::Colours,
        "Names" => DistinctProp::Names,
        _ => return None,
    };
    Some(set(a.get("objects").unwrap_or(&Value::Null)).map(|s| Expr::Distinct(s, p)))
}

/// `CountCounters` on players (CR 122.1f): poison counters on a player or
/// summed across a player set.
fn player_counters(a: &Value) -> Result<Expr, Refusal> {
    if a.get("information").and_then(Value::str) != Some("CurrentOrLastKnown") {
        return Err(shape("counter information"));
    }
    let rec = a.get("recipients").unwrap_or(&Value::Null);
    if kind(rec) != Some("Players") {
        return Err(shape("counted counters' object"));
    }
    let k = match a.get("kind").unwrap_or(&Value::Null) {
        Value::Null => return Err(shape("player counter kind")),
        k => super::counter::kind(k)?,
    };
    use gx_ir::effect::Counter;
    if !matches!(k, Counter::Poison | Counter::Rad) {
        return Err(shape("player counter kind"));
    }
    Ok(Expr::PlayerCounters(k, player_set(args(rec))?))
}

/// `Moved(i)` when `v` is `Query { index: 0, objects: Transition }` whose
/// `Transition` the `m1_thisway` lane resolved to effect `i` (or an `Observed`
/// the `reveal_top` lane marked); `None` for any
/// other object or an unresolved reference (its kind keeps the refusal).
fn moved_one(v: &Value) -> Option<ObjSet> {
    let a = args(v);
    let objects = a.get("objects")?;
    if kind(v) != Some("Query")
        || a.get("index").and_then(Value::int) != Some(0)
        || !matches!(kind(objects), Some("Transition" | "Observed"))
    {
        return None;
    }
    match set(objects) {
        Ok(s @ ObjSet::Moved(_)) => Some(s),
        _ => None,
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
