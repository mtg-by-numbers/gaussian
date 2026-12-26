//! Secondary typed-text readers: numbers, object sets, characteristic changes, and keyword actions.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Act, Change, Cond, Filt, Many, Note, Num, Op, Past, Sel, Who};
use super::{body, colour, filt, index, num, object, only, player, sel, tag, variant, who};
use crate::template::face::{arr_at, str_at};
use gx_front::json::Value;

const UNUSED: i64 = 0x8000_0000;

pub(super) fn result(v: &Value) -> Option<u32> {
    u32::try_from(v.int()?).ok()
}

pub(super) fn noted(ops: Vec<Op>, r: Option<&Value>) -> Option<Vec<Op>> {
    let r = r?.int()?;
    Some(if r >= UNUSED {
        ops
    } else {
        vec![Op::Noted(u32::try_from(r).ok()?, ops)]
    })
}

pub fn kind(v: &Value) -> Option<String> {
    Some(match variant(v)? {
        ("PowerToughness", x) => match x.arr()? {
            [a, b] => format!("{:+}/{:+}", a.int()?, b.int()?),
            _ => return None,
        },
        ("Named", n) => crate::proof::board::word(n.str()?.strip_suffix("Counter")?),
        _ => return None,
    })
}

fn some_kind(v: Option<&Value>) -> Option<Option<String>> {
    match v {
        None | Some(Value::Null) => Some(None),
        Some(k) => kind(k).map(Some),
    }
}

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
    Some(match k {
        "CastX" => (object(a)? == Sel::This).then_some(Num::X)?,
        "CountDistinct" => {
            only(a, &["objects", "property"])?;
            let p = str_at(a, &["property"])?;
            ["CardTypes", "Colors", "BasicLandTypes"]
                .contains(&p)
                .then_some(())?;
            Num::Distinct(p.into(), Box::new(sel(a.get("objects")?)?))
        }
        "CountManaSymbols" => {
            only(a, &["colors", "objects"])?;
            let cs = arr_at(a, &["colors"])?
                .iter()
                .map(colour)
                .collect::<Option<_>>()?;
            Num::Symbols(cs, Box::new(sel(a.get("objects")?)?))
        }
        "CountCounters" => {
            only(a, &["information", "kind", "recipients"])?;
            let ("Objects", o) = tag(a.get("recipients")?)? else {
                return None;
            };
            Num::On(some_kind(a.get("kind"))?, Box::new(sel(o)?))
        }
        "BoundValue" => Num::Named(index(a)?),
        "PlayerNumber" => {
            only(a, &["number", "player"])?;
            (str_at(a, &["number"])? == "Life").then_some(())?;
            Num::Life(player(a.get("player")?)?)
        }
        "EventHistory" => event_history(a)?,
        _ => return None,
    })
}

fn event_history(a: &Value) -> Option<Num> {
    only(a, &["event", "measure", "window"])?;
    (str_at(a, &["window"])? == "ThisTurn").then_some(())?;
    let total = match str_at(a, &["measure"])? {
        "Occurrences" => false,
        "TotalAmount" => true,
        _ => return None,
    };
    Some(Num::Past(past(a.get("event")?)?, total))
}

fn past(v: &Value) -> Option<Past> {
    Some(match variant(v)? {
        ("ZoneChange", e) => {
            only(e, &["from", "objects", "to"])?;
            let died = str_at(e, &["from"])? == "Battlefield" && str_at(e, &["to"])? == "Graveyard";
            died.then_some(())?;
            Past::Died(Box::new(filt(e.get("objects")?)?))
        }
        ("Player", e) => {
            only(e, &["event", "players"])?;
            let w = who(e.get("players")?)?;
            (str_at(e, &["event"])? == "GainsLife").then_some(Past::Gained(w))?
        }
        _ => return None,
    })
}

pub(super) fn one(k: &str, a: &Value) -> Option<Sel> {
    Some(match k {
        "Result" => {
            only(a, &["index", "phase", "result"])?;
            Sel::Nth(Box::new(moved(a)?), index(a.get("index")?)?)
        }
        "Query" => {
            only(a, &["index", "objects"])?;
            Sel::Nth(Box::new(sel(a.get("objects")?)?), index(a.get("index")?)?)
        }
        _ => return None,
    })
}

fn moved(a: &Value) -> Option<Sel> {
    let when = match str_at(a, &["phase"])? {
        "Before" => Note::Gone,
        "After" => Note::Come,
        _ => return None,
    };
    Some(Sel::Of(when, result(a.get("result")?)?))
}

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
    if k != "Counters" {
        return None;
    }
    only(a, &["comparison", "kind", "value"])?;
    Some(Filt::Counters(
        some_kind(a.get("kind"))?,
        str_at(a, &["comparison"])?.into(),
        num(a.get("value")?)?,
    ))
}

pub(super) fn condition(k: &str, a: &Value) -> Option<Cond> {
    Some(match k {
        "PaymentChosen" => Cond::Paid(result(a)?),
        "ObjectMatches" => {
            only(a, &["filter", "object"])?;
            let (k, x) = tag(a.get("filter")?)?;
            let ok =
                tag(a.get("object")?)?.0 == "Source" && k == "State" && x.str() == Some("Kicked");
            ok.then_some(Cond::Kicked)?
        }
        _ => return None,
    })
}

pub(super) fn each_player(a: &Value) -> Option<Op> {
    only(a, &["binding", "body", "players"])?;
    Some(Op::Each(
        who(a.get("players")?)?,
        index(a.get("binding")?)?,
        body(a.get("body")?)?,
    ))
}

pub(super) fn change(s: &Sel, k: &str, x: &Value) -> Option<Op> {
    let c = match k {
        "SetController" => return Some(Op::Control(s.clone(), player(x)?)),
        "AddCardType" => Change::Type(x.str()?.into()),
        "Subtypes" => match variant(x)? {
            ("Add", l) => Change::Subtypes(super::words(Some(l))?, false),
            ("Replace", r) => match variant(r)? {
                ("Creature", l) => Change::Subtypes(super::words(Some(l))?, true),
                _ => return None,
            },
            _ => return None,
        },
        "Colors" => {
            only(x, &["colors", "mode"])?;
            let cs = arr_at(x, &["colors"])
                .unwrap_or(&[])
                .iter()
                .map(colour)
                .collect::<Option<_>>()?;
            let add = match str_at(x, &["mode"])? {
                "Set" => false,
                "Add" => true,
                _ => return None,
            };
            Change::Colours(cs, add)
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

pub(super) fn removes(a: &Value) -> Option<Vec<Op>> {
    only(a, &["removals"])?;
    arr_at(a, &["removals"])?
        .iter()
        .map(|r| {
            only(r, &["amount", "kind", "player", "recipients"])?;
            (player(r.get("player")?)? == Who::You).then_some(())?;
            let ("Objects", o) = tag(r.get("recipients")?)? else {
                return None;
            };
            let ("Count", n) = variant(r.get("amount")?)? else {
                return None;
            };
            Some(Op::Take(sel(o)?, some_kind(r.get("kind"))?, many(n)?))
        })
        .collect()
}

fn times_field(x: &Value, k: &str) -> Option<Num> {
    match x.get(k) {
        None | Some(Value::Null) => Some(Num::Is(1)),
        Some(n) => num(n),
    }
}

pub(super) fn action(a: &Value) -> Option<Vec<Op>> {
    only(a, &["action", "actor"])?;
    let (actor, (k, x)) = (who(a.get("actor")?)?, variant(a.get("action")?)?);
    if k == "BecomeMonarch" {
        return Some(vec![Op::Do(Act::Monarch(actor))]);
    }
    if k == "Connive" {
        only(x, &["amount", "object"])?;
        return Some(vec![Op::Do(Act::Connive(
            object(x.get("object")?)?,
            times_field(x, "amount")?,
        ))]);
    }
    (actor == Who::You).then_some(())?;
    if k == "GainEnergy" {
        return Some(vec![Op::Give(
            actor,
            "energy".into(),
            num(only(x, &["amount"])?.get("amount")?)?,
        )]);
    }
    Some(vec![Op::Do(you_act(k, x)?)])
}

fn you_act(k: &str, x: &Value) -> Option<Act> {
    Some(match k {
        "Investigate" => {
            Act::Investigate(only(x, &["times"]).and_then(|_| times_field(x, "times"))?)
        }
        "Proliferate" => {
            Act::Proliferate(only(x, &["times"]).and_then(|_| times_field(x, "times"))?)
        }
        "Fight" => {
            only(x, &["first", "second"])?;
            Act::Fight(object(x.get("first")?)?, object(x.get("second")?)?)
        }
        "TapOrUntap" => Act::TapOrUntap(object(only(x, &["object"])?.get("object")?)?),
        "Explore" => Act::Explore(object(only(x, &["object"])?.get("object")?)?),
        "Amass" => {
            only(x, &["amount", "creature_type"])?;
            Act::Amass(
                str_at(x, &["creature_type"])?.into(),
                num(x.get("amount")?)?,
            )
        }
        _ => return None,
    })
}

fn named_obj(v: &Value) -> Option<Option<Sel>> {
    match filt(v)? {
        Filt::Same(s) => Some(Some(*s)),
        Filt::Any => Some(None),
        _ => None,
    }
}

fn prevent_op(e: &Value, all: &Value, limit: (&str, &Value)) -> Option<Op> {
    (all.str()? == "All").then_some(())?;
    only(
        e,
        &[
            "grouping",
            "kind",
            "recipients",
            "source_kind",
            "sources",
            "subject",
        ],
    )?;
    (str_at(e, &["kind"])? == "Any").then_some(())?;
    let to = match variant(e.get("recipients")?)? {
        ("Target", t) if t.get("index")?.int()? == 0 => super::Aim::Target(index(t.get("slot")?)?),
        ("Players", w) => super::Aim::Players(who(w)?),
        ("Objects", o) => super::Aim::Objects(named_obj(o)??),
        _ => return None,
    };
    let n = match limit {
        ("TotalDamage", n) => Some(num(n)?),
        ("UntilExpired", _) => None,
        _ => return None,
    };
    Some(Op::Prevent(to, named_obj(e.get("sources")?)?, n))
}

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
    let ((event, e), limit) = (variant(a.get("event")?)?, variant(a.get("limit")?)?);
    Some(vec![match (event, change) {
        ("Damage", ("PreventDamage", all)) => prevent_op(e, all, limit)?,
        ("ZoneChange", ("SetDestination", to)) => {
            only(e, &["from", "objects", "to"])?;
            let ok = str_at(e, &["to"])? == "Graveyard"
                && limit.0 == "UntilExpired"
                && to.str()? == "Exile";
            ok.then_some(())?;
            Op::ExileInstead(named_obj(e.get("objects")?)??)
        }
        _ => return None,
    }])
}

pub(super) fn later(a: &Value) -> Option<Vec<Op>> {
    only(a, &["body", "event", "start"])?;
    let t = only(
        only(a.get("event")?, &["Turn"])?.get("Turn")?,
        &["players", "point"],
    )?;
    let ok = who(t.get("players")?)? == Who::All
        && str_at(t, &["point"])? == "EndStepBegins"
        && str_at(a, &["start"])? == "Immediately";
    ok.then_some(())?;
    Some(vec![Op::Later(body(a.get("body")?)?)])
}
