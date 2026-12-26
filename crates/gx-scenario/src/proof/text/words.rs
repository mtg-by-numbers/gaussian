//! Words beyond the first forms: other numbers, sets of objects, changes and keyword actions.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Act, Change, Cond, Filt, Many, Note, Num, Op, Past, Sel, Who};
use super::{body, colour, cond, filt, index, num, object, only, player, sel, tag, variant, who};
use crate::template::face::{arr_at, str_at};
use gx_front::json::Value;

/// The result number an instruction has when nothing refers to it.
const NONE: i64 = u32::MAX as i64;

/// The number of a result.
pub(super) fn result(v: &Value) -> Option<u32> {
    u32::try_from(v.int()?).ok()
}

/// What an instruction does, kept under its result number when it has one.
pub(super) fn noted(ops: Vec<Op>, r: Option<&Value>) -> Option<Vec<Op>> {
    let r = r?.int()?;
    Some(if r == NONE {
        ops
    } else {
        vec![Op::Noted(u32::try_from(r).ok()?, ops)]
    })
}

/// A counter's name as the rules write it: `ChargeCounter` is `charge`.
pub fn kind(v: &Value) -> Option<String> {
    Some(match variant(v)? {
        ("PowerToughness", x) => match x.arr()? {
            [a, b] => format!("{:+}/{:+}", a.int()?, b.int()?),
            _ => return None,
        },
        ("Named", n) => {
            let mut out = String::new();
            for c in n.str()?.strip_suffix("Counter")?.chars() {
                if c.is_ascii_uppercase() && !out.is_empty() {
                    out.push('-');
                }
                out.push(c.to_ascii_lowercase());
            }
            out
        }
        _ => return None,
    })
}

/// A kind that may be left out: any counter.
fn some_kind(v: Option<&Value>) -> Option<Option<String>> {
    match v {
        None | Some(Value::Null) => Some(None),
        Some(k) => kind(k).map(Some),
    }
}

/// How many objects a choice takes.
pub(super) fn many(v: &Value) -> Option<Many> {
    let (k, n) = variant(v)?;
    Some(match k {
        "AnyNumber" => Many::Any,
        "UpTo" => Many::UpTo(num(n)?),
        "Exactly" | "AsManyAsCan" => Many::Can(num(n)?),
        _ => return None,
    })
}

pub(super) fn number(k: &str, a: &Value) -> Option<Num> {
    if k == "CastX" {
        return (object(a)? == Sel::This).then_some(Num::X);
    }
    let boxed = |k: &str| sel(a.get(k)?).map(Box::new);
    Some(match k {
        "CountPlayers" => Num::Players(who(a)?),
        "CountDistinct" => {
            only(a, &["objects", "property"])?;
            let p = str_at(a, &["property"])?;
            let known = ["CardTypes", "Colors", "Names", "Powers", "BasicLandTypes"];
            known.contains(&p).then_some(())?;
            Num::Distinct(p.into(), boxed("objects")?)
        }
        "CountManaSymbols" => {
            only(a, &["colors", "objects"])?;
            let cs = arr_at(a, &["colors"])?.iter().map(colour);
            Num::Symbols(cs.collect::<Option<_>>()?, boxed("objects")?)
        }
        "CountCounters" => {
            only(a, &["information", "kind", "recipients"])?;
            let kind = some_kind(a.get("kind"))?;
            match tag(a.get("recipients")?)? {
                ("Objects", o) => Num::On(kind, Box::new(sel(o)?)),
                ("Players", p) => Num::Has(kind?, who(p)?),
                _ => return None,
            }
        }
        "BoundValue" => Num::Named(index(a)?),
        "Divide" => {
            only(a, &["denominator", "numerator", "rounding"])?;
            let Num::Is(by) = num(a.get("denominator")?)? else {
                return None;
            };
            let up = match str_at(a, &["rounding"])? {
                "Up" => true,
                "Down" => false,
                _ => return None,
            };
            Num::Part(Box::new(num(a.get("numerator")?)?), by, up)
        }
        "PlayerNumber" => {
            only(a, &["number", "player"])?;
            (str_at(a, &["number"])? == "Life").then_some(())?;
            Num::Life(player(a.get("player")?)?)
        }
        "EventHistory" => {
            only(a, &["event", "measure", "window"])?;
            (str_at(a, &["window"])? == "ThisTurn").then_some(())?;
            let total = match str_at(a, &["measure"])? {
                "Occurrences" => false,
                "TotalAmount" => true,
                _ => return None,
            };
            Num::Past(past(a.get("event")?)?, total)
        }
        "PartySize" => Num::Party(player(a)?),
        _ => return None,
    })
}

fn past(v: &Value) -> Option<Past> {
    let (k, e) = variant(v)?;
    Some(match k {
        "ZoneChange" => {
            only(e, &["from", "objects", "to"])?;
            let died = str_at(e, &["from"])? == "Battlefield" && str_at(e, &["to"])? == "Graveyard";
            died.then_some(Past::Died(Box::new(filt(e.get("objects")?)?)))?
        }
        "Object" => {
            only(e, &["event", "objects"])?;
            (str_at(e, &["event"])? == "LeavesBattlefield").then_some(())?;
            match filt(e.get("objects")?)? {
                Filt::Controlled(w) => Past::Left(w),
                _ => return None,
            }
        }
        "Player" => {
            only(e, &["event", "players"])?;
            let w = who(e.get("players")?)?;
            match str_at(e, &["event"])? {
                "GainsLife" => Past::Gained(w),
                "LosesLife" => Past::Lost(w),
                _ => return None,
            }
        }
        _ => return None,
    })
}

/// One object a result or a list names.
pub(super) fn one(k: &str, a: &Value) -> Option<Sel> {
    let place = || index(a.get("index")?);
    Some(match k {
        "Result" => {
            only(a, &["index", "phase", "result"])?;
            Sel::Nth(Box::new(moved(a)?), place()?)
        }
        "Query" => {
            only(a, &["index", "objects"])?;
            Sel::Nth(Box::new(sel(a.get("objects")?)?), place()?)
        }
        _ => return None,
    })
}

/// The objects a result moved, before or after it.
fn moved(a: &Value) -> Option<Sel> {
    let when = match str_at(a, &["phase"])? {
        "Before" => Note::Gone,
        "After" => Note::Come,
        _ => return None,
    };
    Some(Sel::Of(when, result(a.get("result")?)?))
}

/// The sets of objects other than a target word, a zone or one object.
pub(super) fn set(k: &str, a: &Value) -> Option<Sel> {
    let list = |k: &str| sel(a.get(k)?).map(Box::new);
    Some(match k {
        "Selected" => Sel::Of(Note::Chosen, result(a)?),
        "Observed" => Sel::Of(Note::Seen, result(a)?),
        "Created" => Sel::Of(Note::Made, result(a)?),
        "Transition" => {
            only(a, &["phase", "result"])?;
            moved(a)?
        }
        "Matching" => {
            only(a, &["filter", "objects"])?;
            Sel::Which(list("objects")?, filt(a.get("filter")?)?)
        }
        "Difference" => {
            only(a, &["excluding", "objects"])?;
            Sel::Less(list("objects")?, list("excluding")?)
        }
        "InZone" => {
            only(a, &["objects", "zone"])?;
            Sel::Still(list("objects")?, str_at(a, &["zone"])?.into())
        }
        "Union" => Sel::Union(a.arr()?.iter().map(sel).collect::<Option<_>>()?),
        "Take" => {
            only(a, &["count", "from", "objects"])?;
            (str_at(a, &["from"])? == "Top").then_some(())?;
            let Sel::Deck(w, Filt::Any) = sel(a.get("objects")?)? else {
                return None;
            };
            Sel::Top(w, Box::new(num(a.get("count")?)?))
        }
        _ => return None,
    })
}

pub(super) fn quality(k: &str, a: &Value) -> Option<Filt> {
    Some(match k {
        "Counters" => {
            only(a, &["comparison", "kind", "value"])?;
            let c = str_at(a, &["comparison"])?.into();
            Filt::Counters(some_kind(a.get("kind"))?, c, num(a.get("value")?)?)
        }
        "State" if ["Equipped", "Enchanted"].iter().any(|w| a.str() == Some(w)) => Filt::Attached,
        _ => return None,
    })
}

pub(super) fn condition(k: &str, a: &Value) -> Option<Cond> {
    Some(match k {
        "PaymentChosen" => Cond::Paid(result(a)?),
        "ObjectMatches" => {
            only(a, &["filter", "object"])?;
            let (k, x) = tag(a.get("filter")?)?;
            let source = tag(a.get("object")?)?.0 == "Source";
            (source && k == "State" && x.str() == Some("Kicked")).then_some(Cond::Kicked)?
        }
        "PlayerIsActive" => Cond::TurnOf(player(a)?),
        "ExistsPlayer" => {
            only(a, &["binding", "condition", "players"])?;
            let c = Box::new(cond(a.get("condition")?)?);
            Cond::Exists(who(a.get("players")?)?, index(a.get("binding")?)?, c)
        }
        _ => return None,
    })
}

/// `For each player`: the body once for each, in turn order (CR 101.4).
pub(super) fn each_player(a: &Value) -> Option<Op> {
    only(a, &["binding", "body", "players"])?;
    Some(Op::Each(
        who(a.get("players")?)?,
        index(a.get("binding")?)?,
        body(a.get("body")?)?,
    ))
}

/// A change besides a pump and a keyword.
pub(super) fn change(s: &Sel, k: &str, x: &Value) -> Option<Op> {
    let names = |v: &Value| super::words(Some(v));
    let c = match k {
        "SetController" => return Some(Op::Control(s.clone(), player(x)?)),
        "AddCardType" => Change::Type(x.str()?.into()),
        "Subtypes" => match variant(x)? {
            ("Add", l) => Change::Subtypes(names(l)?, false),
            ("Replace", r) => match variant(r)? {
                ("Creature", l) => Change::Subtypes(names(l)?, true),
                _ => return None,
            },
            _ => return None,
        },
        "Colors" => {
            only(x, &["colors", "mode"])?;
            // No colour at all: the list is left out.
            let cs = arr_at(x, &["colors"]).unwrap_or(&[]).iter().map(colour);
            let add = match str_at(x, &["mode"])? {
                "Set" => false,
                "Add" => true,
                _ => return None,
            };
            Change::Colours(cs.collect::<Option<_>>()?, add)
        }
        "SetBasePowerToughness" => {
            only(x, &["power", "toughness"])?;
            Change::Size(num(x.get("power")?)?, num(x.get("toughness")?)?)
        }
        "LosesAbility" => {
            let ("Term", t) = tag(x)? else { return None };
            only(t, &["family", "form"])?;
            (str_at(t, &["family"])? == "CheckHasable").then_some(())?;
            let f = str_at(t, &["form"])?;
            (!f.starts_with("Any")).then(|| Change::Without(f.into()))?
        }
        _ => return None,
    };
    Some(Op::Become(s.clone(), c))
}

/// Takes counters from objects.
pub(super) fn removes(a: &Value) -> Option<Vec<Op>> {
    only(a, &["removals"])?;
    let one = |r: &Value| {
        only(r, &["amount", "kind", "player", "recipients"])?;
        (player(r.get("player")?)? == Who::You).then_some(())?;
        let ("Objects", o) = tag(r.get("recipients")?)? else {
            return None;
        };
        let ("Count", n) = variant(r.get("amount")?)? else {
            return None;
        };
        Some(Op::Take(sel(o)?, some_kind(r.get("kind"))?, many(n)?))
    };
    arr_at(a, &["removals"])?.iter().map(one).collect()
}

/// A keyword action of the ability's controller, as the rules define it.
pub(super) fn action(a: &Value) -> Option<Vec<Op>> {
    only(a, &["action", "actor"])?;
    let actor = who(a.get("actor")?)?;
    let (k, x) = variant(a.get("action")?)?;
    let times = |k: &str| match x.get(k) {
        None | Some(Value::Null) => Some(Num::Is(1)),
        Some(n) => num(n),
    };
    let act = match k {
        "WinGame" => Act::Win(actor),
        "BecomeMonarch" => Act::Monarch(actor),
        // The actor of a connive is the controller of the creature: read with the object.
        "Connive" => {
            only(x, &["amount", "object"])?;
            Act::Connive(object(x.get("object")?)?, times("amount")?)
        }
        _ if actor != Who::You => return None,
        // "You get {E}" (CR 107.14).
        "GainEnergy" => {
            let n = num(only(x, &["amount"])?.get("amount")?)?;
            return Some(vec![Op::Give(actor, "energy".into(), n)]);
        }
        "Investigate" => Act::Investigate(only(x, &["times"]).and_then(|_| times("times"))?),
        "Proliferate" => Act::Proliferate(only(x, &["times"]).and_then(|_| times("times"))?),
        "Fight" => {
            only(x, &["first", "second"])?;
            Act::Fight(object(x.get("first")?)?, object(x.get("second")?)?)
        }
        "TapOrUntap" => Act::TapOrUntap(object(only(x, &["object"])?.get("object")?)?),
        "Explore" => Act::Explore(object(only(x, &["object"])?.get("object")?)?),
        "Populate" => only(x, &[]).map(|_| Act::Populate)?,
        "Monstrosity" => Act::Monstrosity(num(only(x, &["amount"])?.get("amount")?)?),
        "Amass" => {
            only(x, &["amount", "creature_type"])?;
            let t = str_at(x, &["creature_type"])?;
            Act::Amass(t.into(), num(x.get("amount")?)?)
        }
        _ => return None,
    };
    Some(vec![Op::Do(act)])
}

/// A replacement that lasts for the turn: damage that is prevented, or a card exiled where it
/// would go to a graveyard.
pub(super) fn replaces(a: &Value) -> Option<Vec<Op>> {
    only(a, &["body", "duration", "event", "limit"])?;
    (str_at(a, &["duration"])? == "EndOfTurn").then_some(())?;
    let [i] = arr_at(a, &["body", "instructions"])? else {
        return None;
    };
    let ("Effect", i) = tag(i)? else { return None };
    let ("ModifyEvent", m) = tag(only(i, &["operation", "result"])?.get("operation")?)? else {
        return None;
    };
    let change = variant(only(m, &["change"])?.get("change")?)?;
    let (event, e) = variant(a.get("event")?)?;
    let limit = variant(a.get("limit")?)?;
    // "It": the set a filter for one object names.
    let named = |v: &Value| match filt(v)? {
        Filt::Same(s) => Some(Some(*s)),
        Filt::Any => Some(None),
        _ => None,
    };
    let op = match (event, change) {
        ("Damage", ("PreventDamage", all)) => {
            (all.str()? == "All").then_some(())?;
            let known = "grouping kind recipients source_kind sources subject";
            only(e, &known.split(' ').collect::<Vec<_>>())?;
            // Damage in combat only is not dealt in these cases.
            (str_at(e, &["kind"])? == "Any").then_some(())?;
            let to = match variant(e.get("recipients")?)? {
                ("Target", t) if t.get("index")?.int()? == 0 => {
                    super::Aim::Target(index(t.get("slot")?)?)
                }
                ("Players", w) => super::Aim::Players(who(w)?),
                ("Objects", o) => super::Aim::Objects(named(o)??),
                _ => return None,
            };
            let n = match limit {
                ("TotalDamage", n) => Some(num(n)?),
                ("UntilExpired", _) => None,
                _ => return None,
            };
            Op::Prevent(to, named(e.get("sources")?)?, n)
        }
        ("ZoneChange", ("SetDestination", to)) => {
            only(e, &["from", "objects", "to"])?;
            let dies = str_at(e, &["to"])? == "Graveyard" && limit.0 == "UntilExpired";
            (dies && to.str()? == "Exile").then_some(())?;
            Op::ExileInstead(named(e.get("objects")?)??)
        }
        _ => return None,
    };
    Some(vec![op])
}

/// A trigger that waits for a step.
pub(super) fn later(a: &Value) -> Option<Vec<Op>> {
    only(a, &["body", "event", "start"])?;
    let t = only(
        only(a.get("event")?, &["Turn"])?.get("Turn")?,
        &["players", "point"],
    )?;
    (who(t.get("players")?)? == Who::All).then_some(())?;
    let end = match (str_at(t, &["point"])?, str_at(a, &["start"])?) {
        ("EndStepBegins", "Immediately") => true,
        ("UpkeepBegins", "NextTurn") => false,
        _ => return None,
    };
    Some(vec![Op::Later(end, body(a.get("body")?)?)])
}
