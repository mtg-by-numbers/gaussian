//! `gx-front::lower::lanes::fam_results`: what an earlier instruction moved, read in any
//! place an object set can stand (CR 608.2c, 400.7).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | a moved set `T` (`Transition`, `TransitionWhere`, `Recorded`) inside `InZone { zone, .. }`, `Matching { filter, .. }` or `Zone { scope, filter: AllOf[.., InSet(T)] }`, in any nesting | `ObjSet::MovedWhere(i, AllOf[Zone(z), filter..])`: the objects effect `i` moved, each tested where it is now | 608.2c, 400.7j |
//! | the same `T` whose mover is an instruction of the arm of an `If` or of the `Optional` the read is in, or that ended before it | the same, `i` the index of that `If` or `Optional` | 608.2c, 608.2d |
//! | `InZone { zone: z, objects: One(Target(i)) }`, read by the first instruction of a body whose target `i` is chosen in `z` | `ObjSet::One(Target(i))`: a target that left `z` is illegal | 608.2b |
//! | `Discarded` in a trigger on its own card's discard | `ObjRef::Source` | 702.29c, 109.2 |
//!
//! [`resolve`] marks `T` with the mover's effect index; [`read`] turns the node around a marked
//! `T` into the set. `m1_thisway` finds the reads, asks [`resolve`] for each node no other
//! reader took, and asks [`read`] first when it lowers a set.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::m1_thisway::{EFFECT, Swap, atoms, index, lowered_copy, map_node, with};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{Refusal, args, kind, results, shape};
use gx_ir::ability::Ability;
use gx_ir::filter::{Filter, ObjSet, Zone};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["ObjectFilter::InSet", "ObjectRef::Discarded"];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    ..Hooks::NONE
};

/// The member a moved set [`resolve`] marked carries beside [`EFFECT`].
const FAM: &str = "read_where";

/// A read of a moved set: the set `T` itself, the zones and the filters around it.
struct Read<'a> {
    of: &'a Value,
    zones: Vec<&'a str>,
    tests: Vec<&'a Value>,
}

/// Whether `v` is a moved set, marked or not.
fn is_moved(v: &Value) -> bool {
    match kind(v) {
        Some("Transition" | "TransitionWhere") => args(v).get("result").is_some(),
        Some("Recorded") => args(v).int().is_some(),
        _ => false,
    }
}

/// The result id a moved set names.
fn result(t: &Value) -> Option<i64> {
    args(t).get("result").and_then(Value::int).or_else(|| args(t).int())
}

/// The read node `v` is, when it holds a moved set in a place this lane reads.
fn parse(v: &Value) -> Option<Read<'_>> {
    let a = args(v);
    match kind(v)? {
        "InZone" => {
            let mut r = parse(a.get("objects")?)?;
            r.zones.push(a.get("zone").and_then(Value::str)?);
            Some(r)
        }
        "Matching" => {
            let mut r = parse(a.get("objects")?)?;
            r.tests.push(a.get("filter")?);
            Some(r)
        }
        // CR 608.2c: "the creature cards exiled this way": a zone's cards that are in the
        // moved set are the moved objects still there, read from the set and never by a scan.
        "Zone" => {
            let scope = a.get("scope")?;
            let zone = match scope.get("Shared").and_then(Value::str) {
                Some(z) => z,
                None => {
                    let p = scope.get("Players")?;
                    // Every player's: whose zone it is adds no test (a card is its owner's).
                    (p.get("players").and_then(kind) == Some("All")).then_some(())?;
                    p.get("zone").and_then(Value::str)?
                }
            };
            let want = if zone == "Battlefield" { "Permanent" } else { "Card" };
            (a.get("kind").and_then(Value::str) == Some(want)).then_some(())?;
            let f = a.get("filter")?;
            let member = |x: &&Value| kind(x) == Some("InSet") && is_moved(args(x));
            let all = atoms(f);
            let mut sets = all.iter().copied().filter(member);
            let (Some(set), None) = (sets.next(), sets.next()) else {
                return None;
            };
            let mut r = parse(args(set))?;
            r.zones.push(zone);
            r.tests.extend(all.into_iter().filter(|x| !member(x)));
            Some(r)
        }
        _ => is_moved(v).then(|| {
            let mut zones = Vec::new();
            zones.extend(a.get("to").and_then(Value::str));
            // A set narrowed by where its objects came from is not read.
            if a.get("from").is_some_and(|f| !matches!(f, Value::Null)) {
                zones.push("from");
            }
            Read { of: v, zones, tests: Vec::new() }
        }),
    }
}

/// The set `v` names when [`resolve`] marked the moved set in it.
pub(super) fn read(v: &Value) -> Answer<ObjSet> {
    let r = parse(v)?;
    r.of.get(FAM)?;
    Some((|| {
        let i = index(r.of)?;
        let mut fs = Vec::new();
        for z in &r.zones {
            let z = Filter::Zone(zone(z)?);
            if !fs.contains(&z) {
                fs.push(z);
            }
        }
        for f in &r.tests {
            match crate::lower::filter::filter(f)? {
                Filter::Any => {}
                Filter::AllOf(v) => fs.extend(v),
                f => fs.push(f),
            }
        }
        Ok(match (fs.pop(), fs.is_empty()) {
            (None, _) => ObjSet::Moved(i),
            (Some(f), true) => ObjSet::MovedWhere(i, Box::new(f)),
            (Some(f), false) => {
                fs.push(f);
                ObjSet::MovedWhere(i, Box::new(Filter::AllOf(fs)))
            }
        })
    })())
}

/// A zone a moved object is found in.
fn zone(z: &str) -> Result<Zone, Refusal> {
    match z {
        "Battlefield" => Ok(Zone::Battlefield),
        "Graveyard" => Ok(Zone::Graveyard),
        "Exile" => Ok(Zone::Exile),
        "Hand" => Ok(Zone::Hand),
        _ => Err(shape("moved set zone")),
    }
}

/// Whether `v` is a moved set only this lane reads, not marked yet.
pub(super) fn is_read(v: &Value) -> bool {
    kind(v) == Some("TransitionWhere") && is_moved(v) && v.get(EFFECT).is_none()
}

/// The operations whose moved objects are read, and how each names its objects.
const MOVERS: &[&str] = &["Mill", "Discard", "Destroy", "Sacrifice", "Move"];

/// How many instructions of `v` can leave a moved set for a later one, outside the
/// bodies that resolve on their own (a trigger it creates, an ability it grants).
fn leavers(v: &Value) -> usize {
    match v {
        Value::Obj(m) => {
            if matches!(kind(v), Some("ReflexiveTrigger" | "CreateDelayedTrigger" | "CreateTrigger")) {
                return 0;
            }
            let own = kind(v) == Some("Effect")
                && kind(args(v).get("operation").unwrap_or(&Value::Null)).is_some_and(|k| {
                    MOVERS.contains(&k) || matches!(k, "Draw" | "Search" | "LookAt" | "Reveal" | "RevealUntil" | "Surveil" | "Scry")
                });
            usize::from(own) + m.iter().map(|(_, x)| leavers(x)).sum::<usize>()
        }
        Value::Arr(xs) => xs.iter().map(leavers).sum(),
        _ => 0,
    }
}

/// The instruction of `x`, or of the arms in it, with result `r`, when its operation is a
/// mover: its operation. A trigger's own body is not entered.
fn find(x: &Value, r: i64) -> Option<&Value> {
    let a = args(x);
    if kind(x) == Some("Effect") {
        let op = a.get("operation")?;
        return (a.get("result").and_then(Value::int) == Some(r)).then_some(op);
    }
    // A loop's body runs once for each player or object: no pass's set is the instruction's.
    if !matches!(kind(x), Some("If" | "Optional")) {
        return None;
    }
    ["body", "then", "otherwise"].iter().find_map(|arm| {
        let ins = a.get(arm)?.get("instructions").and_then(Value::arr)?;
        ins.iter().find_map(|i| find(i, r))
    })
}

/// The effect index and the operation of the instruction that `r` names, before position `j`
/// of `ins` or (`within`) inside `ins[j]` itself.
///
/// An instruction inside an arm has no index of its own: what it moved is named by the
/// index of the `If` or `Optional` it is in, which names one set only when nothing else in
/// it leaves one.
fn producer(ins: &[Value], j: usize, r: i64) -> Result<Option<(i64, &Value)>, Refusal> {
    let upto = (j + 1).min(ins.len());
    let Some(i) = ins[..upto].iter().position(|x| find(x, r).is_some()) else {
        return Ok(None);
    };
    let Some(op) = find(&ins[i], r).filter(|o| kind(o).is_some_and(|k| MOVERS.contains(&k))) else {
        return Ok(None);
    };
    let nested = kind(&ins[i]) != Some("Effect");
    if (nested && leavers(&ins[i]) != 1) || (!nested && i == j) {
        return Ok(None);
    }
    // A prefix that does not lower by itself is another lane's (a look and its take are one
    // effect): that lane reads its own results.
    let Ok(at) = results::start(&ins[..i]) else {
        return Ok(None);
    };
    if i < j && results::start(&ins[..=i]) != Ok(at + 1) {
        return Ok(None);
    }
    Ok(Some((i64::try_from(at).map_err(|_| shape("this way source"))?, op)))
}

/// Whether the cards `op` moved were in no zone where their characteristics could differ
/// from the ones they have now (CR 400.7j): not permanents, not "one target".
fn cards_only(op: &Value) -> bool {
    let from = args(op).get("objects").unwrap_or(&Value::Null);
    match kind(op) {
        Some("Mill" | "Discard") => true,
        Some("Move") => {
            kind(from) == Some("Take")
                || (kind(from) == Some("Zone")
                    && args(from).get("scope").and_then(|s| s.get("Players")).is_some()
                    && args(from).get("kind").and_then(Value::str) == Some("Card"))
        }
        _ => false,
    }
}

/// The zone mover `op` sends its objects to; `None` for a library, where none is found.
fn sent_to(op: &Value) -> Option<&'static str> {
    if kind(op) != Some("Move") {
        return Some("Graveyard");
    }
    let d = args(op).get("destination")?;
    let to = [
        ("Exile", "Exile"),
        ("OwnersHand", "Hand"),
        ("OwnersGraveyard", "Graveyard"),
        ("Battlefield", "Battlefield"),
    ];
    to.iter().find(|(k, _)| d.get(k).is_some()).map(|&(_, z)| z)
}

/// The operations that act on the objects themselves, and read no property of them.
const ACTS: &[&str] = &["ChooseObjects", "Move", "SetTapped"];

/// The set a node reads as objects, not as the characteristics they have or had: what an
/// [`ACTS`] operation acts on, or what `CountObjects` counts.
fn acted_on(n: &Value) -> Option<&Value> {
    match kind(n)? {
        "CountObjects" => Some(args(n)),
        k if ACTS.contains(&k) => args(n).get("objects"),
        _ => None,
    }
}

/// The marked copy of node `n`, read by instruction `j` of `ins`: a moved set, alone or with the
/// zone and the tests around it. `by_place` is the readers asked first, node by node.
/// `Ok(None)` leaves the node for its own refusal.
pub(super) fn resolve(
    ins: &[Value],
    j: usize,
    n: &Value,
    by_place: fn(&[Value], usize, &Value) -> Swap<Value>,
) -> Swap<Value> {
    // CR 608.2h, 400.7j: a characteristic of a permanent that moved is its last known one in
    // the "before" phase and the new object's in the "after" phase. The set form does not
    // say which, so a read that is no act on the objects takes only cards that have one.
    let (v, act) = match acted_on(n) {
        Some(v) => (v, true),
        None => (n, false),
    };
    let Some(r) = parse(v) else { return Ok(None) };
    if r.of.get(EFFECT).is_some() {
        return Ok(None);
    }
    let Some(id) = result(r.of) else { return Ok(None) };
    let Some((at, op)) = producer(ins, j, id)? else {
        return Ok(None);
    };
    let before = args(r.of).get("phase").and_then(Value::str) == Some("Before");
    let to = sent_to(op);
    let whole = r.tests.is_empty() && r.zones.is_empty();
    // An object is looked for only where the move sent it: anywhere else it is no longer the
    // object the text means (CR 400.7j).
    let fits = if whole {
        // A permanent that a move made is acted on; how many it made is not read (it may have
        // left as itself and entered as another object, CR 608.2h).
        act && (to != Some("Battlefield") || (!before && kind(n) != Some("CountObjects")))
    } else {
        r.zones.iter().all(|z| Some(*z) == to)
            && (cards_only(op) || (act && !before && !r.zones.is_empty()))
    };
    if !fits || (act && map_node(v, &mut |x| by_place(ins, j, x))?.is_some()) {
        return Ok(None);
    }
    let marked = with(&with(r.of, EFFECT, Value::Int(at)), FAM, Value::Bool(true));
    map_node(n, &mut |x| Ok(std::ptr::eq(x, r.of).then(|| marked.clone())))
}

/// An ability whose text names an object by where it must still be, or the discarded card
/// of its own discard trigger: lowered from a copy that names the object itself.
fn ability(a: &Value) -> Answer<Ability> {
    let copy = plain(a)?;
    Some(lowered_copy(a, &copy))
}

/// `v` with each read of [`ability`] replaced by the object it is; `None` when it has none.
fn plain(v: &Value) -> Option<Value> {
    if let Some(new) = own_discard(v).or_else(|| first_read(v)) {
        return Some(plain(&new).unwrap_or(new));
    }
    match v {
        Value::Obj(m) => {
            let mut out: Option<Vec<(String, Value)>> = None;
            for (i, (_, x)) in m.iter().enumerate() {
                if let Some(new) = plain(x) {
                    out.get_or_insert_with(|| m.clone())[i].1 = new;
                }
            }
            out.map(Value::Obj)
        }
        Value::Arr(xs) => {
            let mut out: Option<Vec<Value>> = None;
            for (i, x) in xs.iter().enumerate() {
                if let Some(new) = plain(x) {
                    out.get_or_insert_with(|| xs.clone())[i] = new;
                }
            }
            out.map(Value::Arr)
        }
        _ => None,
    }
}

/// A trigger on its own card's discard ("when you cycle this card") whose body says "it
/// deals damage": the discarded card is the ability's source (CR 109.2, 702.29c).
fn own_discard(v: &Value) -> Option<Value> {
    if kind(v) != Some("Triggered") {
        return None;
    }
    let a = args(v);
    let d = a.get("event")?.get("Discard")?;
    let own = matches!(d.get("source_only"), Some(Value::Bool(true)))
        && d.get("grouping").and_then(Value::str) == Some("Card");
    let body = a.get("body").filter(|_| own)?;
    let new = map_node_all(body, &|x| {
        (kind(x) == Some("Discarded")).then(|| Value::Obj(vec![("kind".into(), Value::Str("Source".into()))]))
    })?;
    Some(with(v, "args", with(a, "body", new)))
}

/// A body (with its announcement) whose first instruction reads `InZone { One(Target), z }` of a
/// target chosen in `z`: the target itself, since one that left `z` is illegal (CR 608.2b).
fn first_read(v: &Value) -> Option<Value> {
    let targets = v.get("announcement")?.get("targets").and_then(Value::arr)?;
    let body = v.get("body")?;
    let ins = body.get("instructions").and_then(Value::arr)?;
    let new = map_node_all(ins.first().filter(|x| kind(x) == Some("Effect"))?, &|x| {
        let a = args(x);
        let one = a.get("objects").filter(|o| kind(x) == Some("InZone") && kind(o) == Some("One"))?;
        let t = Some(args(one)).filter(|t| kind(t) == Some("Target"))?;
        let slot = args(t).get("slot").and_then(Value::int)?;
        let spec = targets.iter().find(|s| s.get("slot").and_then(Value::int) == Some(slot))?;
        let zones = spec.get("kind")?.get("Object")?.get("zones").and_then(Value::arr)?;
        let same = zones.len() == 1 && zones[0].str() == a.get("zone").and_then(Value::str);
        same.then(|| one.clone())
    })?;
    let mut ins = ins.to_vec();
    ins[0] = new;
    Some(with(v, "body", with(body, "instructions", Value::Arr(ins))))
}

/// `v` with every node `f` answers for replaced, nested bodies too; `None` when none is.
fn map_node_all(v: &Value, f: &dyn Fn(&Value) -> Option<Value>) -> Option<Value> {
    if let Some(new) = f(v) {
        crate::fields::read(v);
        return Some(new);
    }
    match v {
        Value::Obj(m) => {
            let mut out: Option<Vec<(String, Value)>> = None;
            for (i, (_, x)) in m.iter().enumerate() {
                if let Some(new) = map_node_all(x, f) {
                    out.get_or_insert_with(|| m.clone())[i].1 = new;
                }
            }
            out.map(Value::Obj)
        }
        Value::Arr(xs) => {
            let mut out: Option<Vec<Value>> = None;
            for (i, x) in xs.iter().enumerate() {
                if let Some(new) = map_node_all(x, f) {
                    out.get_or_insert_with(|| xs.clone())[i] = new;
                }
            }
            out.map(Value::Arr)
        }
        _ => None,
    }
}
