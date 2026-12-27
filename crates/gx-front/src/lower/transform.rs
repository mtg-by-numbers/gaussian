//! `gx-front::lower::transform`: "transform this", "convert this", "whenever
//! this transforms" and "transformed".
//!
//! CR 701.27a: to transform a permanent is to turn it over to its other face.
//! CR 701.28a: to convert a permanent is likewise to turn it over to its
//! other face. CR 712.6: the two faces are separate sets of characteristics.
//! The instruction's object lowers when it is the source, a target or the
//! trigger's event subject; any other object (`Result`, `Damage`) keeps its
//! `ObjectRef::` refusal by name (M1L-19). A field of the node besides
//! `object`, or an actor other than the ability's controller, refuses by shape.
//! "Transformed" lowers to [`Filter::Transformed`] (the permanent's back face is up, CR 701.27a); "enters
//! transformed" (`BattlefieldState`) and `TransformsInto` stay refused.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::filter::{obj_ref, player_set};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::effect::Counter;
use gx_ir::effect::Effect;
use gx_ir::filter::{Designation, Filter, KeywordFamily, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::value::{Cmp, Value as Num};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The effect a `KeywordAction` `act` of `Transform` or `Convert` lowers to,
/// or `None` for any other action. `a` is the `Operation::Keyword` args.
pub fn action(a: &Value) -> Option<Result<Effect, Refusal>> {
    let act = field(a, "action");
    let (node, make): (&Value, fn(ObjSet) -> Effect) =
        match (act.get("Transform"), act.get("Convert")) {
            (Some(n), _) => (n, Effect::Transform),
            (_, Some(n)) => (n, Effect::Convert),
            _ => return None,
        };
    Some(lower(a, node, make))
}

fn lower(a: &Value, node: &Value, make: fn(ObjSet) -> Effect) -> Result<Effect, Refusal> {
    if node
        .obj()
        .is_none_or(|m| m.iter().any(|(k, _)| k != "object"))
    {
        return Err(shape("transform fields"));
    }
    if player_set(field(a, "actor"))? != PlayerSet::One(PlayerRef::You) {
        return Err(shape("transform actor"));
    }
    let object = field(node, "object");
    // CR 603.2: the object a trigger fired for, as a one-member event group.
    if kind(object) == Some("EventSubject") {
        return Ok(make(ObjSet::EventGroup));
    }
    Ok(make(ObjSet::One(obj_ref(object)?)))
}

/// The filter an `ObjectFilter::State` atom `v` lowers to, or `None` for any
/// other state (a permanent whose back face is up, CR 701.27a; face down,
/// CR 708.2, 406.3; equipped, CR 301.5; enchanted, CR 303.4).
pub fn state(v: &Value) -> Option<Filter> {
    let marked = |d| Some(Filter::Designated(d));
    match args(v).str() {
        // fam-state-condition
        Some("Monstrous") => marked(Designation::Monstrous),
        Some("Renowned") => marked(Designation::Renowned),
        Some("Suspected") => marked(Designation::Suspected),
        Some("Prepared") => marked(Designation::Prepared),
        // CR 702.33d: an optional cost was paid, and what the face offers is a kicker; no face
        // that has another such option beside a kicker lowers.
        Some("Kicked") => Some(Filter::AllOf(vec![
            Filter::Designated(Designation::PaidOption),
            Filter::HasFamily(KeywordFamily::Kicker),
        ])),
        Some("Blocked") => Some(Filter::Blocked),
        Some("Goaded") => Some(Filter::Goaded),
        Some("PowerBelowToughness") => Some(Filter::PowerVsToughness(Cmp::Lt)),
        Some("PowerEqualsToughness") => Some(Filter::PowerVsToughness(Cmp::Eq)),
        Some("HasX") => Some(Filter::HasFamily(KeywordFamily::HasX)),
        Some("HasAdventure") => Some(Filter::HasFamily(KeywordFamily::Adventure)),
        // CR 702.62b: in exile, with suspend and with a time counter.
        Some("Suspended") => Some(Filter::AllOf(vec![
            Filter::Zone(Zone::Exile),
            Filter::HasFamily(KeywordFamily::Suspend),
            Filter::Counters {
                kind: super::lanes::m1_l25::counter_id(Counter::Time),
                cmp: Cmp::Ge,
                value: Num::Fixed(1),
            },
        ])),
        Some("Transformed") => Some(Filter::Transformed),
        Some("FaceDown") => Some(Filter::FaceDown),
        Some("Equipped") => Some(Filter::Equipped),
        Some("Enchanted") => Some(Filter::Enchanted),
        Some("Unblocked") => Some(Filter::Unblocked),
        Some("HadToAttack") => Some(Filter::HadToAttack),
        _ => None,
    }
}

/// An `ObjectFilter::History` atom `v`: "was activated this turn" (CR 700.10)
/// or "that convoked it / this spell" (CR 702.51c); or an
/// `ObjectFilter::ArrivedThisTurn` atom ([`arrived`]).
pub fn history(v: &Value) -> Option<Filter> {
    let a = args(v);
    if kind(v) == Some("ArrivedThisTurn") {
        return arrived(a);
    }
    let ev = a.get("event")?;
    let win = a.get("window").and_then(Value::str)?;
    if ev.str() == Some("AbilityActivated") && win == "ThisTurn" {
        return Some(Filter::ActivatedThisTurn);
    }
    if win == "ThisGame"
        && let Some(who) = ev.get("Convoked")
    {
        let is_src = match kind(who) {
            Some("Source") => true,
            Some("EventSubject") => super::evsubj::self_enter(),
            _ => false,
        };
        if is_src {
            return Some(Filter::ConvokedSource);
        }
    }
    None
}

/// "Put into a graveyard from the battlefield / from a library / from anywhere
/// this turn" (CR 400.7, 404.1, 500.4): any other `from` is `None`, the
/// arrival code (`gx_state::facts::arrived`) folding the other zones together.
fn arrived(a: &Value) -> Option<Filter> {
    let from = a.get("from")?;
    match from.str() {
        _ if from.is_null() => Some(Filter::ArrivedThisTurn(None)),
        Some("Battlefield") => Some(Filter::ArrivedThisTurn(Some(Zone::Battlefield))),
        Some("Library") => Some(Filter::ArrivedThisTurn(Some(Zone::Library))),
        _ => None,
    }
}
