//! `gx-front::lower::result_set`: the objects an earlier instruction moved or acted on, read
//! in any place an object set can stand (CR 608.2c, 400.7, 611.2c).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | a moved set `T` (`Transition`, `TransitionWhere`, `Recorded`) inside `InZone { zone, .. }`, `Matching { filter, .. }` or `Zone { scope, filter: AllOf[.., InSet(T)] }`, in any nesting | `ObjSet::MovedWhere(i, AllOf[Zone(z), filter..])`: the objects effect `i` moved, each tested where it is now | 608.2c, 400.7j |
//! | the same `T` whose mover is an instruction of the arm of an `If` or of the `Optional` the read is in, or that ended before it | the same, `i` the index of that `If` or `Optional` | 608.2c, 608.2d |
//! | the same, the `If` that of an action asked for just before it ("may have you draw; if they don't, you mill") | the same, `i` the index of the two together | 608.2c, 608.2d |
//! | `T` after an exile, returned by a `ReturnAfter` | `ObjSet::Moved(i)` | 610.3a, 608.2d |
//! | `T` a loop `ForEachObject` runs over | `ObjSet::Moved(i)`: its body reads whose each was | 608.2c, 608.2h |
//! | `Aggregate` over `T` before a sacrifice or a destroy | the number over `MovedBefore(i, ..)`: each as it last was | 608.2h |
//! | `InZone { zone: z, objects: One(Target(i)) }`, read by the first instruction of a body whose target `i` is chosen in `z` | `ObjSet::One(Target(i))`: a target that left `z` is illegal | 608.2b |
//! | `Selected(r)`, or a `Matching` over it, counted by an `If` after the `Search` `r` | `ObjSet::Moved(i)`, `MovedWhere(i, filter)`, `i` the search's index, or that of the one move of the found cards since | 701.23a, 608.2c, 400.7j |
//! | `Affected(r)`, `r` an earlier `CreateContinuousEffect` or `SetTapped` of the same body that lowers to one effect | `ObjSet::Affected(i)`, `i` that effect's index: the group fixed as the effect began | 608.2c, 611.2c |
//! | `Affected(r)`, or `CountObjects(Recorded(r))`, `r` an earlier `KeywordEach` of `Goad` | `ObjSet::Affected(i)`, its count | 608.2c, 701.15a |
//! | `CountObjects(Recorded(r))`, `r` a `KeywordEach` of `PhaseOut` of `Affected(q)`, `q` an earlier `SetTapped` | the count of `ObjSet::Affected(i)`, `i` the index of `q` | 608.2c, 702.26b |
//! | a moved set narrowed by the zone its mover took the objects `from` | the same set | 608.2c |
//! | `CountObjects` of permanents tested in the `Before` phase, the zone they went to named | `ObjSet::MovedWhere(i, ..)`: the compile tests each before it moves | 109.2, 608.2h |
//! | `Aggregate` over the cards a mover put in a named zone | the number over `MovedWhere(i, ..)` | 608.2h |
//! | `Transition { Before, r }`, `r` an earlier `SetTapped` of a zone set, read by a `PutCounters` or a "don't untap" for the next untap step | `ObjSet::Affected(i)` | 608.2c, 611.2c |
//! | `Performed(r)` or `CountersRemoved(r)`, `r` the one step before it in the same arm that has an amount, or that removes counters | `Expr::Performed(i)`, `i` the index of the `If` or `Optional` the arm is in, or of the loop whose body it is (what that player did) | 608.2c, 608.2d |
//! | `CountersPlaced { by: you, kind, objects }` after the one `PutCounters` of that kind on a zone's objects, its filter having the tests of `objects` | `Expr::Performed(i)`, `i` its index | 608.2c, 122.6 |
//! | `T` the cards of an earlier `Draw` of a fixed count by one player, named with no zone, by a filter or in the hand; revealed (`Reveal`) or discarded (`DiscardObjects`) | `ObjSet::Moved(i)`, `MovedWhere(i, ..)`; `Effect::Reveal`, `Discard::Objects` of it | 121.6c, 614.11b, 701.20a, 701.9a |
//! | `Zone { Stack, Spell, filter: AllOf[.., InSet(Affected(r))] }`, `r` an earlier `PlayCards` that casts | `ObjSet::MovedWhere(i, ..)`: the spells cast this way | 601.2a, 608.2c |
//! | `Discarded` in a trigger on its own card's discard | `ObjRef::Source` | 702.29c, 109.2 |
//!
//! [`resolve`] marks `T` with the mover's effect index; [`read`] turns the node around a marked
//! `T` into the set. `m1_thisway` finds the reads, asks [`resolve`] for each node no other
//! reader took, and asks [`read`] first when it lowers a set.
//!
//! `sb_affected` answers first for `Affected`: a set nothing in between can change is read again
//! by its description. [`body`] marks the reads of an overload's paid text (CR 702.96a). Any other
//! instruction named by `Affected` keeps its refusal, and `gx-compile::routine::affected`
//! refuses a group it does not keep.
//!
//! What an instruction of an arm moved, read in that arm or after it where no index names it, is
//! kept under an id of its own ([`kept`]).
//!
//! The object of a one-object choice (`Result`) is marked by `found_read`, which reads the
//! object a search found the same way.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

pub(in crate::lower) mod kept;

use super::lanes::Answer;
use super::lanes::entered_ref::ENTERED;
use super::lanes::m1_thisway::{
    EFFECT, REMOVERS, Swap, atoms, index, lowered_copy, map_node, with,
};
use super::lanes::m1p_delayed::HELD_SET;
use crate::json::Value;
use crate::lower::filter::set;
use crate::lower::results::{ARMS, Place, mover};
use crate::lower::{Refusal, args, kind, results, shape, untap_next};
use gx_ir::ability::Ability;
use gx_ir::discard::Discard;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjSet, Zone};

/// The member a moved set [`resolve`] marked carries beside [`EFFECT`]: whether a token may be
/// in it.
const FAM: &str = "read_where";

/// The member that says that each is read as it last was before the move (CR 608.2h).
const LAST: &str = "as_it_left";

/// In place of a zone in a [`Read`]: the text says where the objects came from.
const FROM: &str = "from";

/// The member of a set of picks that says that all of them are cards, none a permanent.
pub(in crate::lower) const CARDS: &str = "all_cards";

/// A read of a moved set: the set `T` itself, the zones and the filters around it.
struct Read<'a> {
    of: &'a Value,
    zones: Vec<&'a str>,
    tests: Vec<&'a Value>,
    /// Whose hand or graveyard the text names: the objects' owner (CR 400.3).
    owner: Option<&'a Value>,
    /// The text says "card": a token is none (CR 108.2b).
    card: bool,
}

impl<'a> Read<'a> {
    /// Adds the zone the text names, and whose it is: a card's owner's (CR 400.3). `None` when it
    /// names another player already, or a player's permanents, who controls them.
    fn within(&mut self, zone: &'a str, who: Option<&'a Value>) -> Option<()> {
        let one = who.filter(|w| kind(w) != Some("All"));
        if matches!((self.owner, one), (Some(a), Some(b)) if a != b)
            || (one.is_some() && zone == "Battlefield")
        {
            return None;
        }
        self.owner = self.owner.or(one);
        self.zones.push(zone);
        Some(())
    }
}

/// Whether `v` is a moved set, marked or not.
fn is_moved(v: &Value) -> bool {
    match kind(v) {
        Some("Transition" | "TransitionWhere") => args(v).get("result").is_some(),
        Some("Recorded") => args(v).int().is_some(),
        // Marked by [`found`] only: any other is a player's pick.
        Some("Selected") => v.get(EFFECT).is_some(),
        _ => false,
    }
}

/// The result id a moved set names.
fn result(t: &Value) -> Option<i64> {
    args(t)
        .get("result")
        .and_then(Value::int)
        .or_else(|| args(t).int())
}

/// The read node `v` is, when it holds a moved set in a place this file reads.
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
            // "Put into a graveyard this way", "creature cards exiled this way": the zone is a test
            // like the node's own, and whose it is says whose the cards are (CR 400.3).
            for f in atoms(a.get("filter")?) {
                let own = args(f).get("Players").filter(|_| kind(f) == Some("InZone"));
                let shared = args(f).get("Shared").filter(|_| kind(f) == Some("InZone"));
                match own.or(shared) {
                    // Wrong lowering (scenario mutant): what was moved is read, wherever it went.
                    Some(_) if crate::toggle::on("earlier-died-anywhere") => {}
                    Some(p) => {
                        let zone = p.str().or_else(|| p.get("zone").and_then(Value::str));
                        r.within(zone?, p.get("players"))?;
                    }
                    None => r.tests.push(f),
                }
            }
            Some(r)
        }
        // CR 608.2c: "the creature cards exiled this way": a zone's cards that are in the
        // moved set are the moved objects still there, read from the set and never by a scan.
        "Zone" => {
            let scope = a.get("scope")?;
            let (zone, owner) = match scope.get("Shared").and_then(Value::str) {
                Some(z) => (z, None),
                None => {
                    let p = scope.get("Players")?;
                    (p.get("zone").and_then(Value::str)?, p.get("players"))
                }
            };
            let want = match zone {
                "Battlefield" => "Permanent",
                "Stack" => "Spell",
                _ => "Card",
            };
            (a.get("kind").and_then(Value::str) == Some(want)).then_some(())?;
            let f = a.get("filter")?;
            let member = |x: &&Value| kind(x) == Some("InSet") && is_moved(args(x));
            let all = atoms(f);
            let mut sets = all.iter().copied().filter(member);
            let (Some(set), None) = (sets.next(), sets.next()) else {
                return None;
            };
            let mut r = parse(args(set))?;
            r.within(zone, owner)?;
            r.card |= want == "Card";
            r.tests.extend(all.into_iter().filter(|x| !member(x)));
            Some(r)
        }
        _ => is_moved(v).then(|| {
            let mut zones = Vec::new();
            zones.extend(a.get("to").and_then(Value::str));
            // A set narrowed by where its objects came from is not read.
            if a.get("from").is_some_and(|f| !matches!(f, Value::Null)) {
                zones.push(FROM);
            }
            Read {
                of: v,
                zones,
                tests: Vec::new(),
                owner: None,
                card: false,
            }
        }),
    }
}

/// The set `v` names when [`resolve`] marked the moved set in it.
pub(in crate::lower) fn read(v: &Value) -> Answer<ObjSet> {
    if kind(v) == Some("Affected")
        && v.get(EFFECT).is_some()
        && v.get(super::results::HOW).is_none()
    {
        return Some(index(v).map(ObjSet::Affected));
    }
    let r = parse(v)?;
    let tokens = *r.of.get(FAM)? == Value::Bool(true);
    Some((|| {
        let i = index(r.of)?;
        let mut fs = Vec::new();
        for z in &r.zones {
            let z = Filter::Zone(zone(z)?);
            if !fs.contains(&z) {
                fs.push(z);
            }
        }
        let whose = r.owner.map(crate::lower::filter::owned_by);
        let tests = r.tests.iter().map(|f| crate::lower::filter::filter(f));
        for f in whose.into_iter().chain(tests) {
            match f? {
                Filter::Any => {}
                Filter::AllOf(v) => fs.extend(v),
                f => fs.push(f),
            }
        }
        // CR 109.2, 608.2c, 614.6: `TransitionWhere { phase: After, to: z }` over a move of
        // permanents tests the card where it arrived, not the permanent before the move.
        // Wrong lowering (scenario mutant): drops `Filter::Card` so the test runs as a permanent.
        let card_after = tokens
            && kind(r.of) == Some("TransitionWhere")
            && args(r.of).get("phase").and_then(Value::str) == Some("After")
            && r.zones.iter().any(|z| *z != "Battlefield")
            && !crate::toggle::on("moved-after-card-tested-as-permanent");
        if card_after {
            fs.push(Filter::Card);
        } else if r.card && tokens {
            fs.push(Filter::Not(Box::new(Filter::Token)));
        }
        if r.of.get(LAST).is_some() {
            let all = if fs.is_empty() {
                Filter::Any
            } else {
                Filter::AllOf(fs)
            };
            return Ok(ObjSet::MovedBefore(i, Box::new(all)));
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
        "Stack" => Ok(Zone::Stack),
        "Library" => Ok(Zone::Library),
        _ => Err(shape("moved set zone")),
    }
}

/// Whether `v` is a moved set only this file reads, not marked yet.
pub(in crate::lower) fn is_read(v: &Value) -> bool {
    (kind(v) == Some("TransitionWhere") && is_moved(v) && v.get(EFFECT).is_none())
        || is_affected(v)
        || recorded_count(v).is_some()
        || of_selected(v).is_some()
}

/// The unmarked `Selected(r)` that `v` counts or filters, and `r`.
fn of_selected(v: &Value) -> Option<(&Value, i64)> {
    let of = match kind(v)? {
        "Matching" => args(v).get("objects")?,
        "CountObjects" => args(v),
        _ => return None,
    };
    let new = kind(of) == Some("Selected") && of.get(EFFECT).is_none();
    Some((of, args(of).int().filter(|_| new)?))
}

/// The index in `list` of the instruction that left the cards `n` tests, and whether it is a
/// move: the search `r`, or the one move of all it found. `n` stands in the condition of one
/// `If` of `list`, with nothing between but that move and reveals.
fn finder(list: &[Value], n: &Value, r: i64) -> Option<(usize, bool)> {
    let op = |x: &Value, k: &str| {
        let op = args(x)
            .get("operation")
            .filter(|_| kind(x) == Some("Effect"))?;
        (kind(op) == Some(k)).then(|| args(op).clone())
    };
    let tests =
        |x: &Value| kind(x) == Some("If") && args(x).get("condition").is_some_and(|c| holds(c, n));
    let all = |a: Value| {
        a.get("objects")
            .is_some_and(|o| kind(o) == Some("Selected") && args(o).int() == Some(r))
    };
    let searched = list.iter().position(|x| {
        args(x).get("result").and_then(Value::int) == Some(r) && op(x, "Search").is_some()
    })?;
    let read = list.iter().position(tests)?;
    if read <= searched || list.iter().filter(|x| tests(x)).count() != 1 {
        return None;
    }
    let mut moved = None;
    for (i, x) in list.iter().enumerate().take(read).skip(searched + 1) {
        if moved.is_none() && op(x, "Move").is_some_and(all) {
            moved = Some(i);
        } else if op(x, "Reveal").is_none() {
            return None;
        }
    }
    Some((moved.unwrap_or(searched), moved.is_some()))
}

/// The marked copy of `n`, the cards a search found, counted by an `If` after it: they are where
/// the search found them, or where the one move since put them (CR 701.23a, 608.2c, 400.7j).
/// `None` when they may be elsewhere, or `r` is a player's pick.
fn found(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    let Some((of, r)) = of_selected(n) else {
        return Ok(None);
    };
    let Some(x) = ins.get(j) else { return Ok(None) };
    // In a "may", what the search left is named by the index of the `Optional`.
    let body = args(x).get("body").filter(|_| kind(x) == Some("Optional"));
    let body = body
        .and_then(|b| b.get("instructions"))
        .and_then(Value::arr);
    let inner = finder(body.unwrap_or(&[]), n, r);
    let at = match (finder(&ins[..=j], n, r), inner) {
        (Some((at, _)), _) => at,
        (None, Some((_, false))) => j,
        _ => return Ok(None),
    };
    let Ok(at) = results::start(&ins[..at]) else {
        return Ok(None);
    };
    let at = i64::try_from(at).map_err(|_| shape("this way source"))?;
    let of = with(&with(of, EFFECT, Value::Int(at)), FAM, Value::Bool(false));
    Ok(Some(if kind(n) == Some("Matching") {
        with(n, "args", with(args(n), "objects", of))
    } else {
        with(n, "args", of)
    }))
}

/// Whether `v` is an `Affected` set not marked yet. The object `Affected` of an effect's own
/// change has no argument and is not one.
fn is_affected(v: &Value) -> bool {
    kind(v) == Some("Affected") && args(v).int().is_some() && v.get(EFFECT).is_none()
}

/// The result `r` of `CountObjects(Recorded(r))`, all that an instruction acted on.
fn recorded_count(v: &Value) -> Option<i64> {
    let of =
        Some(args(v)).filter(|o| kind(v) == Some("CountObjects") && o.get(EFFECT).is_none())?;
    args(of).int().filter(|_| kind(of) == Some("Recorded"))
}

/// The result of the earlier step whose group the operation `op` has phase out, all of it.
fn phased_group(op: &Value) -> Option<i64> {
    op.get("action")?.get("PhaseOut")?;
    let of = op.get("objects").filter(|o| kind(o) == Some("Affected"))?;
    args(of).int()
}

/// The marked copy of the `Affected` set `n`, or of the count `n` of those goaded, read by
/// instruction `j` of `ins`.
pub(in crate::lower) fn affected(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    let goads = |a: &Value| a.get("action").is_some_and(|x| x.get("Goad").is_some());
    if let Some(r) = recorded_count(n) {
        // CR 701.15d: a creature you had goaded is goaded again, to no effect, and counts.
        let by = mover(ins, j, r, &["KeywordEach"])?;
        // CR 702.26b, 610.4: all of an earlier step's group phase out, so it is their number.
        let by = match by.and_then(|(_, op)| phased_group(op)) {
            Some(group) => mover(ins, j, group, &["SetTapped"])?,
            None => by.filter(|(_, op)| goads(op)),
        };
        return Ok(by.map(|(at, _)| {
            let set = with(args(n), "kind", Value::Str("Affected".into()));
            with(n, "args", with(&set, EFFECT, Value::Int(at)))
        }));
    }
    // "Those permanents" of a prevention: all the effect was for, whatever became of them (CR 611.2c).
    if kind(n) == Some("InSet")
        && kind(args(n)) == Some("Recorded")
        && let Some(r) = args(args(n)).int()
        && let Some((at, _)) = mover(ins, j, r, &["CreateContinuousEffect"])?
    {
        let set = with(args(n), "kind", Value::Str("Affected".into()));
        return Ok(Some(with(n, "args", with(&set, EFFECT, Value::Int(at)))));
    }
    let Some(r) = args(n).int().filter(|_| is_affected(n)) else {
        return Ok(None);
    };
    let acts = &["CreateContinuousEffect", "SetTapped", "KeywordEach"];
    let by = mover(ins, j, r, acts)?.filter(|(_, op)| op.get("action").is_none() || goads(op));
    Ok(by.map(|(at, _)| with(n, EFFECT, Value::Int(at))))
}

/// The instruction of result `r`, one of `kinds`, in the arm of `x` that node `n` is read in, when
/// it is the only one of them before the read.
fn arm_step<'a>(x: &'a Value, n: &Value, r: i64, kinds: &[&str]) -> Option<&'a Value> {
    if !matches!(kind(x), Some("If" | "Optional" | "ForEachPlayer")) {
        return None;
    }
    ARMS.iter().find_map(|arm| {
        let list = args(x)
            .get(arm)
            .and_then(|b| b.get("instructions"))
            .and_then(Value::arr)?;
        let at = list.iter().position(|i| holds(i, n))?;
        if let Some(op) = arm_step(&list[at], n, r, kinds) {
            return Some(op);
        }
        let mut steps = list[..at].iter().filter_map(|i| {
            let op = args(i)
                .get("operation")
                .filter(|_| kind(i) == Some("Effect"))?;
            kinds.contains(&kind(op)?).then_some((i, op))
        });
        let (i, op) = steps.next()?;
        let named = args(i).get("result").and_then(Value::int) == Some(r);
        (named && steps.next().is_none()).then_some(op)
    })
}

/// The marked copy of `n`, read in instruction `j` of `ins`: the group an earlier `SetTapped` acted
/// on ("those creatures", CR 608.2c), or the amount an earlier step of the same arm did. A step of an
/// arm is named by the index of the `If`, `Optional` or loop it is in, as in [`producer`].
fn acted(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    // "Those creatures don't untap", "a counter on each of those creatures": all the instruction
    // named, tapped already or not. A count or a choice reads "tapped this way" (CR 701.26a).
    let group = match kind(n) {
        Some("Performed" | "CountersRemoved") => None,
        Some("PutCounters") => Some(n),
        Some("CreateContinuousEffect") if untap_next::lasts_to_next_untap(args(n)) => Some(n),
        _ => return Ok(None),
    };
    let Some(x) = ins.get(j) else { return Ok(None) };
    let index = |of: &[Value]| -> Result<Option<Value>, Refusal> {
        let Ok(at) = results::start(of) else {
            return Ok(None);
        };
        let at = i64::try_from(at).map_err(|_| shape("this way source"))?;
        Ok(Some(Value::Int(at)))
    };
    let Some(group) = group else {
        let Some(r) = args(n).int().filter(|_| n.get(EFFECT).is_none()) else {
            return Ok(None);
        };
        let did = match kind(n) {
            Some("CountersRemoved") => REMOVERS,
            _ => AMOUNTS,
        };
        if arm_step(x, n, r, did).is_none() {
            return Ok(None);
        }
        return Ok(index(&ins[..j])?.map(|at| with(n, EFFECT, at)));
    };
    map_node(group, &mut |t| {
        let a = args(t);
        let before = a.get("phase").and_then(Value::str) == Some("Before");
        let r = a.get("result").and_then(Value::int);
        let Some(r) = r.filter(|_| kind(t) == Some("Transition") && before) else {
            return Ok(None);
        };
        let at = match arm_step(x, n, r, &["SetTapped"]) {
            Some(op) if taps_zone(op) => index(&ins[..j])?,
            Some(_) => None,
            None => mover(ins, j, r, &["SetTapped"])?
                .filter(|(_, op)| args_tap_zone(op))
                .map(|(at, _)| Value::Int(at)),
        };
        let name = Value::Str("Affected".into());
        Ok(at.map(|at| with(&with(t, "kind", name), EFFECT, at)))
    })
}

/// The marked copy of `n`, the counters you put on objects of a filter this way (CR 608.2c, 122.6),
/// read by instruction `j` of `ins`: what the one instruction before it that is about counters did,
/// when it puts those counters and its own filter has every test of `n`'s.
fn placed(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    fn counters(v: &Value) -> bool {
        match v {
            Value::Obj(m) => {
                let own = v.get("operation").and_then(kind);
                own.is_some_and(|k| k.contains("Counters")) || m.iter().any(|(_, x)| counters(x))
            }
            Value::Arr(xs) => xs.iter().any(counters),
            _ => false,
        }
    }
    if kind(n) != Some("CountersPlaced") || n.get(EFFECT).is_some() {
        return Ok(None);
    }
    let mut about = (0..j).filter(|&i| counters(&ins[i]));
    let (Some(i), None) = (about.next(), about.next()) else {
        return Ok(None);
    };
    let op = args(&ins[i]).get("operation").unwrap_or(&Value::Null);
    let (Some("PutCounters"), Some([one])) =
        (kind(op), args(op).get("placements").and_then(Value::arr))
    else {
        return Ok(None);
    };
    let on = one.get("recipients").map_or(&Value::Null, args);
    let has = atoms(args(on).get("filter").unwrap_or(&Value::Null));
    let asked = atoms(args(n).get("objects").unwrap_or(&Value::Null));
    let same = kind(on) == Some("Zone")
        && args(n).get("by").and_then(kind) == Some("AbilityController")
        && args(n).get("kind") == one.get("kind")
        && asked.iter().all(|a| has.contains(a));
    if !same {
        return Ok(None);
    }
    let at = results::index(&ins[..i], &ins[..=i])?;
    Ok(at.map(|at| with(n, EFFECT, Value::Int(at))))
}

/// The instructions whose amount a later step of their arm reads as `Performed`.
const AMOUNTS: &[&str] = &[
    "LoseLife",
    "GainLife",
    "Draw",
    "PayAnyAmount",
    "PutCounters",
];

/// Whether `op` taps a set of permanents on the battlefield.
fn taps_zone(op: &Value) -> bool {
    kind(op) == Some("SetTapped") && args_tap_zone(args(op))
}

/// [`taps_zone`] of a `SetTapped`'s arguments.
fn args_tap_zone(a: &Value) -> bool {
    a.get("tapped") == Some(&Value::Bool(true)) && a.get("objects").and_then(kind) == Some("Zone")
}

/// The body `b` of a paid branch (an overload's text) with the `Affected` reads of its own
/// earlier instructions marked; `None` when it holds none.
pub(in crate::lower) fn body(b: &Value) -> Swap<Value> {
    let ins = b.get("instructions").and_then(Value::arr).unwrap_or(&[]);
    let mut out = ins.to_vec();
    let mut changed = false;
    for (j, x) in out.iter_mut().enumerate() {
        let mut read = |n: &Value| match super::results::resolve(ins, j, n)? {
            None => affected(ins, j, n),
            marked => Ok(marked),
        };
        if let Some(new) = map_node(x, &mut read)? {
            *x = new;
            changed = true;
        }
    }
    Ok(changed.then(|| with(b, "instructions", Value::Arr(out))))
}

/// The operations whose moved objects are read, and how each names its objects.
const MOVERS: &[&str] = &[
    "Mill",
    "Surveil",
    "Discard",
    "Destroy",
    "Sacrifice",
    "Move",
    "Draw",
];

/// Whether `op` taps what each player of an offer picked (CR 701.26a).
fn offered_tap(op: &Value) -> bool {
    kind(op) == Some("SetTapped")
        && args(op)
            .get(crate::lower::players::willing::TAPPED)
            .is_some()
}

/// Whether the objects of `op` are read: a mover, a draw only of a fixed count by one player
/// (CR 121.6c).
fn leaves(op: &Value) -> bool {
    let (n, who) = (args(op).get("amount"), args(op).get("players"));
    match kind(op) {
        Some("Draw") => {
            who.and_then(kind) == Some("One")
                && n.is_some_and(|n| kind(n) == Some("Constant") && args(n).int() >= Some(1))
        }
        Some("PlayCards") => casts(args(op)),
        Some("SetTapped") => offered_tap(op),
        Some("Counter") => crate::lower::lanes::m1_thisway::exiles(args(op)),
        k => k.is_some_and(|k| MOVERS.contains(&k)),
    }
}

/// How many instructions of `v` can leave a moved set for a later one, outside the
/// bodies that resolve on their own (a trigger it creates, an ability it grants).
fn leavers(v: &Value) -> usize {
    match v {
        Value::Obj(m) => {
            if matches!(
                kind(v),
                Some("ReflexiveTrigger" | "CreateDelayedTrigger" | "CreateTrigger")
            ) {
                return 0;
            }
            let own = kind(v) == Some("Effect")
                && kind(args(v).get("operation").unwrap_or(&Value::Null)).is_some_and(|k| {
                    let op = args(v).get("operation").unwrap_or(&Value::Null);
                    MOVERS.contains(&k)
                        || offered_tap(op)
                        || (k == "Counter" && crate::lower::lanes::m1_thisway::exiles(args(op)))
                        || matches!(k, "Search" | "LookAt" | "Reveal" | "RevealUntil" | "Scry")
                });
            usize::from(own) + m.iter().map(|(_, x)| leavers(x)).sum::<usize>()
        }
        Value::Arr(xs) => xs.iter().map(leavers).sum(),
        _ => 0,
    }
}

/// How many instructions leave a set before the one that reads `n` in the same arm of `x`;
/// `None` when none reads it.
fn left_before(x: &Value, n: &Value) -> Option<usize> {
    if !matches!(kind(x), Some("If" | "Optional")) {
        return Some(0);
    }
    for arm in ARMS {
        let mut left = 0;
        let list = args(x)
            .get(arm)
            .and_then(|b| b.get("instructions"))
            .and_then(Value::arr);
        for i in list.unwrap_or(&[]) {
            if holds(i, n) {
                return Some(left + left_before(i, n).unwrap_or(0));
            }
            left += leavers(i);
        }
    }
    None
}

/// Whether `ins[j]` is the "if they do" or "if they don't" of the action asked for before it, the
/// two one effect (CR 608.2c, 608.2d), and what that action moves is no part of what `n` reads.
fn after_payment(ins: &[Value], j: usize, n: &Value) -> bool {
    let a = args(&ins[j]);
    let no = match a.get("condition").and_then(kind) {
        Some("Not") => "then",
        _ => "otherwise",
    };
    j > 0
        && super::lanes::pay_by_doing::pair(ins, j - 1).is_some_and(|p| p.0 == 2)
        && (leavers(&ins[j - 1]) == 0 || a.get(no).is_some_and(|x| holds(x, n)))
}

/// Whether `n` stands anywhere in `v`.
fn holds(v: &Value, n: &Value) -> bool {
    v == n
        || match v {
            Value::Obj(m) => m.iter().any(|(_, x)| holds(x, n)),
            Value::Arr(xs) => xs.iter().any(|x| holds(x, n)),
            _ => false,
        }
}

/// The effect index and the operation of the instruction that `r` names, before position `j`
/// of `ins` or (`within`) inside `ins[j]` itself.
///
/// An instruction inside an arm has no index of its own: what it moved is named by the
/// index of the `If` or `Optional` it is in, which names one set only when nothing else in
/// it leaves one, or nothing else before the read `n` in the same arm.
pub(in crate::lower) fn producer<'a>(
    ins: &'a [Value],
    j: usize,
    n: &Value,
    r: i64,
) -> Result<Option<(i64, &'a Value)>, Refusal> {
    let upto = (j + 1).min(ins.len());
    let Some(m) = results::made(&ins[..upto], r).filter(|m| leaves(m.op)) else {
        return Ok(None);
    };
    let (nested, within) = (m.place != Place::Alone, m.at == j);
    let one = if within {
        left_before(&ins[j], n) == Some(1)
    } else {
        leavers(&ins[m.at]) == 1
    };
    if (nested && !one) || (!nested && within) {
        return Ok(None);
    }
    let inside = within.then(|| usize::from(after_payment(ins, j, n)));
    // A prefix that does not lower by itself is another lane's (a look and its take are one
    // effect): that lane reads its own results.
    let at = results::effect_of(ins, &m, inside).ok().flatten();
    Ok(at.map(|at| (at, m.op)))
}

/// The result id of the choice or the search whose objects mover `op` moves.
fn picked(op: &Value) -> Option<i64> {
    let o = args(op)
        .get("objects")
        .filter(|_| kind(op) == Some("Move"))?;
    args(o).int().filter(|_| kind(o) == Some("Selected"))
}

/// Whether `op` moved at most one object, one that an earlier instruction of `ins[..=j]`
/// chose: the object its `Result` names.
pub(in crate::lower) fn moved_one_choice(ins: &[Value], j: usize, op: &Value) -> bool {
    let Some(s) = picked(op) else { return false };
    let upto = (j + 1).min(ins.len());
    let Some(by) = results::made(&ins[..upto], s).map(|m| m.op) else {
        return false;
    };
    let counts = match (kind(by), args(by).get("choices").and_then(Value::arr)) {
        (Some("Search"), Some([c])) => c,
        _ => args(by),
    };
    let one = |k: &str| {
        let n = counts.get("count").and_then(|c| c.get(k));
        n.is_some_and(|n| kind(n) == Some("Constant") && args(n).int() == Some(1))
    };
    matches!(kind(by), Some("ChooseObjects" | "Search"))
        && ["UpTo", "AsManyAsCan", "Exactly"].iter().any(|k| one(k))
}

/// Whether the choice `s` among `ins` picks cards of a player's zone: no token is among them.
fn picks_cards(ins: &[Value], s: i64) -> bool {
    results::made(ins, s).is_some_and(|m| {
        kind(m.op) == Some("ChooseObjects") && args(m.op).get("objects").is_some_and(all_cards)
    })
}

/// Whether every object of the set `v` is a card no permanent: of a player's zone, or one that was
/// looked at or revealed (CR 108.2b, 400.1, 701.20a).
fn all_cards(v: &Value) -> bool {
    match kind(v) {
        Some("Take" | "Observed") => true,
        Some("Matching" | "InZone") => args(v).get("objects").is_some_and(all_cards),
        _ => player_cards(v) || v.get(CARDS).is_some() || super::lanes::shown_set::shown(v),
    }
}

/// Whether `v` is a set of cards in a zone of some player (CR 108.2b, 400.1).
pub(in crate::lower) fn player_cards(v: &Value) -> bool {
    let a = args(v);
    kind(v) == Some("Zone")
        && a.get("scope").and_then(|s| s.get("Players")).is_some()
        && a.get("kind").and_then(Value::str) == Some("Card")
}

/// Whether the cards `op` moved were in no zone where their characteristics could differ
/// from the ones they have now (CR 400.7j): not permanents, not "one target".
fn cards_only(op: &Value) -> bool {
    let from = args(op).get("objects").unwrap_or(&Value::Null);
    match kind(op) {
        Some("Mill" | "Surveil" | "Discard" | "DiscardObjects" | "Draw" | "PlayCards") => true,
        Some("Move") => all_cards(from),
        _ => false,
    }
}

/// The zone mover `op` sends its objects to; `None` for a library, where none is found ([`in_library`]).
fn sent_to(op: &Value) -> Option<&'static str> {
    match kind(op) {
        Some("Move" | "Counter") => {}
        Some("Draw") => return Some("Hand"),
        Some("PlayCards") => return Some("Stack"),
        _ => return Some("Graveyard"),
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
const ACTS: &[&str] = &["ChooseObjects", "Move", "SetTapped", "ReturnAfter"];

/// The set a node reads as objects, not as the characteristics they have or had: what an
/// [`ACTS`] operation acts on, what counters are put on, or what `CountObjects` counts.
fn acted_on(n: &Value) -> Option<&Value> {
    // What a continuous effect applies to.
    if let Some(v) = n.get("Objects") {
        return Some(v);
    }
    // What a player may play for a time (CR 601.3).
    if let Some(v) = n.get("PlayPermission").and_then(|p| p.get("cards")) {
        return Some(v);
    }
    // What a token is made a copy of (CR 707.2).
    if let Some(v) = n.get("CopyEach").and_then(|c| c.get("objects")) {
        return Some(v);
    }
    match kind(n)? {
        "CountObjects" | "Objects" => Some(args(n)),
        // What is put face down (CR 701.40a, 701.58a).
        "Manifest" => args(n).get("source")?.get("Cards"),
        // What a player may play (CR 608.2g).
        "PlayCards" => args(n).get("cards"),
        // What a loop runs over: its body reads whose each was (CR 608.2h).
        "ForEachObject" => args(n).get("objects"),
        k if ACTS.contains(&k) => args(n).get("objects"),
        _ => None,
    }
}

/// The set node `n` reads, and whether it acts on the objects or counts them. The number an
/// `Aggregate` takes of each is a property of them.
fn names(n: &Value) -> (&Value, bool) {
    match acted_on(n) {
        Some(v) => (v, true),
        None if kind(n) == Some("Aggregate") => (args(n).get("objects").unwrap_or(n), false),
        None => (n, false),
    }
}

/// The zone every object that mover `op` of `ins` moved was in, when the text says it.
fn came_from<'a>(ins: &'a [Value], op: &'a Value) -> Option<&'a str> {
    if matches!(kind(op), Some("Destroy" | "Sacrifice")) {
        return Some("Battlefield");
    }
    // CR 701.17a, 701.25a.
    if matches!(kind(op), Some("Mill" | "Surveil")) {
        return Some("Library");
    }
    let by = picked(op).and_then(|s| results::made(ins, s).map(|m| m.op));
    let mut of = args(by.unwrap_or(op)).get("objects")?;
    loop {
        let a = args(of);
        match kind(of)? {
            "InZone" | HELD_SET => return a.get("zone").and_then(Value::str),
            "Zone" => {
                let scope = a.get("scope")?;
                let own = || scope.get("Players")?.get("zone").and_then(Value::str);
                return scope.get("Shared").and_then(Value::str).or_else(own);
            }
            "Take" | "Matching" => of = a.get("objects")?,
            _ => return None,
        }
    }
}

/// Whether read `r` is of the moved set itself: no zone, no test.
fn whole(r: &Read<'_>) -> bool {
    r.tests.is_empty() && r.zones.is_empty()
}

/// The library that mover `op` puts its objects into, where node `n` asks by `r` only how many got there: a
/// card there is no object a later step finds, and nothing says what it is (CR 400.7, 400.7j).
fn in_library(n: &Value, r: &Read<'_>, op: &Value) -> Option<&'static str> {
    let put = kind(op) == Some("Move") && args(op).get("destination")?.get("Library").is_some();
    let asked = kind(n) == Some("CountObjects") && r.tests.is_empty() && !r.zones.is_empty();
    (put && asked).then_some("Library")
}

/// Whether read `r` of what mover `op` moved, in node `n`, names those objects. `act`: `n` acts on
/// them and reads no property of them. `cards`: no permanent was among them.
fn fits(n: &Value, r: &Read<'_>, op: &Value, act: bool, cards: bool) -> bool {
    let Some(before) = super::before(args(r.of)) else {
        return false;
    };
    let to = sent_to(op).or_else(|| in_library(n, r, op));
    let whole = whole(r);
    // An object is looked for only where the move sent it: anywhere else it is no longer the
    // object the text means (CR 400.7j).
    if kind(op) == Some("Draw") {
        // The cards drawn are named as cards in hand, whatever is said of them (CR 121.6c).
        !before && r.zones.iter().all(|z| Some(*z) == to)
    } else if was_summed(n, r, op) {
        true
    } else if whole {
        // A permanent that a move made is acted on; how many it made is not read (it may have
        // left as itself and entered as another object, CR 608.2h).
        // A destroyed or sacrificed card is moved on only by a text that says where it is: a
        // replacement may have sent it to another zone (CR 614.6).
        let strayed = kind(n) == Some("Move") && matches!(kind(op), Some("Destroy" | "Sacrifice"));
        // What a card is does not change as it moves, so a number of it is read where it went.
        (act || (cards && to != Some("Battlefield")))
            && !strayed
            && (to != Some("Battlefield") || (!before && kind(n) != Some("CountObjects")))
    } else if before && !act && r.zones.is_empty() && kind(op) == Some("Sacrifice") {
        // How many of the permanents sacrificed this way were a Forest: each is tested as it last
        // was (CR 608.2h).
        kind(n) == Some("CountObjects") || kind(n) == Some("Matching")
    } else {
        // "The greatest power among creature cards put into your graveyard this way": each is read
        // where the move put it (CR 608.2h).
        let there = act || kind(n) == Some("Aggregate");
        // How many permanents of a kind it moved there: the compile tests each as it last was on
        // the battlefield (CR 109.2, 608.2h), whichever phase the text says. A loop over them reads
        // whose each last was, whichever phase too.
        let either = matches!(kind(n), Some("CountObjects" | "ForEachObject"));
        let there = there && (!before || either);
        r.zones.iter().all(|z| Some(*z) == to) && (cards || (there && !r.zones.is_empty()))
    }
}

/// Whether `n` is a sum over permanents destroyed or sacrificed, each as it last was: "their total
/// power" (CR 608.2h).
fn was_summed(n: &Value, r: &Read<'_>, op: &Value) -> bool {
    kind(n) == Some("Aggregate")
        && r.zones.is_empty()
        && super::before(args(r.of)) == Some(true)
        && matches!(kind(op), Some("Destroy" | "Sacrifice"))
}

/// The moved set `of` of the read `r` in node `n`, marked with the index or the id `at` of what `op`
/// moved.
fn mark(n: &Value, r: &Read<'_>, of: &Value, op: &Value, (at, cards): (i64, bool)) -> Value {
    let of = with(of, EFFECT, Value::Int(at));
    // The arrivals counters are put on are collected as they enter (CR 400.7).
    if whole(r) && sent_to(op) == Some("Battlefield") && kind(n) == Some("Objects") {
        return with(&of, ENTERED, Value::Bool(true));
    }
    let of = with(&of, FAM, Value::Bool(!cards));
    if was_summed(n, r, op) {
        return with(&of, LAST, Value::Bool(true));
    }
    of
}

/// `n` with "the spells cast this way" named as what the earlier `PlayCards` of `ins[..j]` did: the spells it
/// put onto the stack, as they are there (CR 601.2a, 608.2c, 608.2g).
fn cast_there(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    let zone = args(names(n).0);
    let shared = zone.get("scope").and_then(|s| s.get("Shared"));
    if shared.and_then(Value::str) != Some("Stack") {
        return Ok(None);
    }
    map_node(n, &mut |x| {
        let Some(r) = args(x).int().filter(|_| is_affected(x)) else {
            return Ok(None);
        };
        let by = mover(ins, j, r, &["PlayCards"])?.filter(|(_, op)| casts(op));
        Ok(by.map(|_| {
            let of = [
                ("phase", Value::Str("After".into())),
                ("result", Value::Int(r)),
            ];
            let of = of.map(|(k, v)| (k.to_owned(), v));
            let x = with(x, "kind", Value::Str("Transition".into()));
            with(&x, "args", Value::Obj(of.into()))
        }))
    })
}

/// Whether a `PlayCards` of the arguments `a` casts each card, and plays no land.
fn casts(a: &Value) -> bool {
    a.get("action").and_then(Value::str) == Some("CastSpell")
}

/// The marked copy of node `n`, read by instruction `j` of `ins`: a moved set, alone or with the
/// zone and the tests around it. `by_place` is the readers asked first, node by node.
/// `Ok(None)` leaves the node for its own refusal.
pub(in crate::lower) fn resolve(
    ins: &[Value],
    j: usize,
    n: &Value,
    by_place: fn(&[Value], usize, &Value) -> Swap<Value>,
) -> Swap<Value> {
    if let Some(m) = found(ins, j, n)?
        .or(acted(ins, j, n)?)
        .or(placed(ins, j, n)?)
    {
        return Ok(Some(m));
    }
    if let Some(new) = cast_there(ins, j, n)? {
        return resolve(ins, j, &new, by_place);
    }
    one_of_several(ins, j, n)?;
    // CR 608.2h, 400.7j: a characteristic of a permanent that moved is its last known one in
    // the "before" phase and the new object's in the "after" phase. The set form does not
    // say which, so a read that is no act on the objects takes only cards that have one.
    let (v, act) = names(n);
    let Some(mut r) = parse(v) else {
        return Ok(None);
    };
    if r.of.get(EFFECT).is_some() {
        return Ok(None);
    }
    let Some(id) = result(r.of) else {
        return Ok(None);
    };
    let Some((at, op)) = producer(ins, j, n, id)? else {
        return Ok(None);
    };
    let cards = cards_only(op)
        || picked(op).is_some_and(|s| picks_cards(ins, s))
        || super::thisway_lki::moves_target_cards(op);
    let from = args(r.of).get("from").and_then(Value::str);
    if from.is_some_and(|z| {
        came_from(ins, op) == Some(z) || super::thisway_lki::moves_target_cards_from(op, &[z])
    }) {
        r.zones.retain(|z| *z != FROM);
    }
    if !fits(n, &r, op, act, cards)
        || (!std::ptr::eq(v, n) && map_node(v, &mut |x| by_place(ins, j, x))?.is_some())
    {
        return Ok(None);
    }
    // Where they came from is no test any more: the mover took them from there.
    let of = match args(r.of).get("from") {
        Some(_) => with(r.of, "args", with(args(r.of), "from", Value::Null)),
        None => r.of.clone(),
    };
    let marked = mark(n, &r, &of, op, (at, cards));
    map_node(
        n,
        &mut |x| Ok(std::ptr::eq(x, r.of).then(|| marked.clone())),
    )
}

/// Refuses `n` when it is the first object of what several players sacrificed or discarded: the
/// reading does not say whose of them the text means (CR 608.2c).
fn one_of_several(ins: &[Value], j: usize, n: &Value) -> Result<(), Refusal> {
    let of = args(n)
        .get("objects")
        .filter(|o| kind(n) == Some("Query") && is_moved(o));
    let Some(id) = of.filter(|o| o.get(EFFECT).is_none()).and_then(result) else {
        return Ok(());
    };
    match producer(ins, j, n, id)? {
        Some((_, op))
            if matches!(kind(op), Some("Sacrifice" | "Discard"))
                && args(op).get("players").and_then(kind) != Some("One") =>
        {
            Err(shape("this way one of several"))
        }
        _ => Ok(()),
    }
}

/// `Reveal` and `DiscardObjects` of a set an earlier instruction left: the cards drawn, or what
/// a player kept of a pick (`pick_set`); `None` for any other set (CR 701.20a, 701.9a).
pub(in crate::lower) fn effect(k: &str, a: &Value) -> Answer<Effect> {
    let objects = a.get("objects")?;
    let left = parse(objects).is_some_and(|r| r.of.get(FAM).is_some());
    match k {
        "Reveal" if left => Some(set(objects).map(Effect::Reveal)),
        "DiscardObjects" if left || kind(objects) == Some("KeptSet") => {
            Some(set(objects).map(|s| Effect::Discard(Box::new(Discard::Objects(s)))))
        }
        _ => None,
    }
}

/// An ability whose text names an object by where it must still be, or the discarded card
/// of its own discard trigger: lowered from a copy that names the object itself.
pub(in crate::lower) fn ability(a: &Value) -> Answer<Ability> {
    // The move itself refuses it by name (`ability::move_to`).
    if moves_discarded(a) {
        return None;
    }
    let copy = plain(a)?;
    Some(lowered_copy(a, &copy))
}

/// Whether `v` is a trigger on discarded cards that moves them. The reading does not say that
/// they must still be in the graveyard, and a replacement may have put them elsewhere (CR 614.6),
/// where they are not the cards the text means (CR 400.7).
fn moves_discarded(v: &Value) -> bool {
    fn moves(v: &Value) -> bool {
        match v {
            Value::Obj(m) => {
                (kind(v) == Some("Move")
                    && args(v).get("objects").and_then(kind) == Some("EventGroup"))
                    || m.iter().any(|(_, x)| moves(x))
            }
            Value::Arr(xs) => xs.iter().any(moves),
            _ => false,
        }
    }
    let a = args(v);
    kind(v) == Some("Triggered")
        && a.get("event").is_some_and(|e| e.get("Discard").is_some())
        && a.get("body").is_some_and(moves)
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
        (kind(x) == Some("Discarded"))
            .then(|| Value::Obj(vec![("kind".into(), Value::Str("Source".into()))]))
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
        let one = a
            .get("objects")
            .filter(|o| kind(x) == Some("InZone") && kind(o) == Some("One"))?;
        let t = Some(args(one)).filter(|t| kind(t) == Some("Target"))?;
        let slot = args(t).get("slot").and_then(Value::int)?;
        let spec = targets
            .iter()
            .find(|s| s.get("slot").and_then(Value::int) == Some(slot))?;
        let zones = spec
            .get("kind")?
            .get("Object")?
            .get("zones")
            .and_then(Value::arr)?;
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
