//! `gx-front::lower::history::another`: "if you've cast another spell this turn" and "if another
//! creature entered this turn", said of the object the ability is about: a history of objects with
//! the clause "not this one".
//!
//! The turn's tallies know no object, so the ability is lowered without the clause where the count
//! says the same:
//! - the source's own cost or permission to be cast: it is not cast yet (CR 601.2f, 601.2i), so the
//!   casts so far are the casts of others;
//! - the event's own object, when its event is certainly one of those the history counts: "N others"
//!   is N + 1 in all (CR 603.4). Your cast of this spell is one of your casts; an object that entered
//!   under a player's control is one of the same kind that entered under it. An amount of the "others"
//!   its ability counts is one less than all of them (CR 608.2h);
//! - the source of an ability that triggers from the battlefield as a step begins, when the history
//!   counts what died: it is there, so what died was another object (CR 400.7), and one that died
//!   stays counted when the condition is asked again (CR 603.4).
//!
//! Every other "another" keeps the clause and its refusal. The card is looked at without marking a
//! member as read (#3536): only what the lowering of the copy reads, and the clause left out, are.

use super::super::Refusal;
use super::super::lanes::Answer;
use crate::fields;
use crate::json::Value;
use gx_ir::ability::Ability;

/// The ability `a` lowered without the clause, or `None` when it has none that can go.
pub(in crate::lower) fn ability(a: &Value) -> Answer<Ability> {
    let Some((copy, gone)) = without(a, true) else {
        return of_another_zone(a)
            .then(|| Err(super::super::shape("another died, of a card elsewhere")));
    };
    let since = fields::mark();
    let res: Result<_, Refusal> = super::super::ability::ability(&copy);
    if res.is_ok() {
        fields::read_rewritten(since, a, &copy);
        gone.iter().for_each(|g| g.credit(since));
    }
    Some(res)
}

/// `a` works in a zone of its own and asks for another that died, which only a permanent on the
/// battlefield is sure not to be (CR 113.6b, 400.7): the card itself may have died this turn.
fn of_another_zone(a: &Value) -> bool {
    let Some(inner) = dig(a, &["args", "ability"]) else {
        return false;
    };
    match text(a, &["kind"]) {
        Some("WithPresentation") => of_another_zone(inner),
        Some("Scoped") => without(inner, true).is_some() && without(inner, false).is_none(),
        _ => false,
    }
}

/// A clause left out of the objects `of`, which the copy reads as `read`.
struct Gone<'a> {
    of: &'a Value,
    read: Value,
    clause: &'a Value,
    /// The history as it was and as the copy reads it, where the copy holds it at another place.
    moved: Option<(&'a Value, Value)>,
}

impl Gone<'_> {
    /// Credits the clauses beside the one left out, whose places in the copy moved, and that one.
    fn credit(&self, since: fields::Mark) {
        let copies = match items(&self.read) {
            Some(v) => v,
            None => std::slice::from_ref(&self.read),
        };
        if let Some((was, now)) = &self.moved {
            fields::read_rewritten(since, was, now);
        }
        let kept = items(self.of).unwrap_or(&[]).iter();
        for (o, c) in kept.filter(|o| !std::ptr::eq(*o, self.clause)).zip(copies) {
            fields::read_rewritten(since, o, c);
        }
        fields::consume(
            self.clause,
            "CR 601.2f, 603.4: the count is taken with the object itself in mind",
        );
    }
}

/// The step of a path into a list of one item.
const ONE: &str = "0";

/// The member at `path` in `v`, not marked as read.
fn dig<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(v, |v, k| match v {
        Value::Obj(m) => m.iter().find(|(n, _)| n == k).map(|(_, x)| x),
        // The one item of a list of one.
        Value::Arr(a) if *k == ONE && a.len() == 1 => a.first(),
        _ => None,
    })
}

/// `v` with the member at `path` replaced by `new`.
fn put(v: &Value, path: &[&str], new: Value) -> Option<Value> {
    let Some((k, rest)) = path.split_first() else {
        return Some(new);
    };
    let inner = put(dig(v, &[*k])?, rest, new)?;
    let Value::Obj(m) = v else {
        return Some(Value::Arr(vec![inner]));
    };
    let mut m = m.clone();
    m.iter_mut().find(|(n, _)| n == k)?.1 = inner;
    Some(Value::Obj(m))
}

fn text<'a>(v: &'a Value, path: &[&str]) -> Option<&'a str> {
    match dig(v, path)? {
        Value::Str(s) => Some(s),
        _ => None,
    }
}

fn is(v: &Value, kind: &str) -> bool {
    text(v, &["kind"]) == Some(kind)
}

fn node(kind: &str, args: Option<Value>) -> Value {
    let kind = ("kind".to_owned(), Value::Str(kind.to_owned()));
    Value::Obj(
        [kind]
            .into_iter()
            .chain(args.map(|a| ("args".to_owned(), a)))
            .collect(),
    )
}

/// The members of the `AllOf` `v`.
fn items(v: &Value) -> Option<&[Value]> {
    match dig(v, &["args"]) {
        Some(Value::Arr(a)) if is(v, "AllOf") => Some(a),
        _ => None,
    }
}

/// `v` is `outer(inner(who))`, such as `ControlledBy(One(EventSubject))`.
fn says(v: &Value, outer: &str, inner: &str, who: &str) -> bool {
    is(v, outer)
        && text(v, &["args", "kind"]) == Some(inner)
        && text(v, &["args", "args", "kind"]) == Some(who)
}

/// The objects `of` without their clause "not `who`".
fn strip<'a>(of: &'a Value, who: &str) -> Option<Gone<'a>> {
    let not = |v: &&Value| says(v, "Not", "SameObject", who);
    if not(&of) {
        return Some(Gone {
            of,
            read: node("Any", None),
            clause: of,
            moved: None,
        });
    }
    let all = items(of)?;
    let clause = all.iter().find(not)?;
    let mut rest: Vec<Value> = all
        .iter()
        .filter(|x| !std::ptr::eq(*x, clause))
        .cloned()
        .collect();
    let read = match rest.len() {
        1 => rest.remove(0),
        _ => node("AllOf", Some(Value::Arr(rest))),
    };
    Some(Gone {
        of,
        read,
        clause,
        moved: None,
    })
}

/// The path from a `Compare` to the history on its left side, and in it to the objects counted.
const LEFT: [&str; 3] = ["args", "left", "args"];
const CASTS: [&str; 6] = ["args", "left", "args", "event", "Spell", "spells"];
const ENTRIES: [&str; 6] = ["args", "left", "args", "event", "ZoneChange", "objects"];
/// The path from a triggered ability to the number of counters its one instruction puts.
const COUNTERS: [&str; 9] = [
    "args",
    "body",
    "instructions",
    ONE,
    "args",
    "operation",
    "args",
    "placements",
    ONE,
];
/// The path from a history to the objects whose moves it counts.
const MOVED: [&str; 4] = ["args", "event", "ZoneChange", "objects"];

/// The history of this turn's events that the `Compare` `c` tests.
fn tested(c: &Value) -> Option<&Value> {
    let h = dig(c, &LEFT).filter(|_| {
        is(c, "Compare") && text(c, &["args", "left", "kind"]) == Some("EventHistory")
    })?;
    this_turn(h).then_some(h)
}

/// The history `h` counts what happened this turn.
fn this_turn(h: &Value) -> bool {
    text(h, &["measure"]) == Some("Occurrences") && text(h, &["window"]) == Some("ThisTurn")
}

/// `a` and what is left out of it; `there` while it is an ability of a permanent on the battlefield.
fn without(a: &Value, there: bool) -> Option<(Value, Vec<Gone<'_>>)> {
    match text(a, &["kind"])? {
        k @ ("WithPresentation" | "Scoped") => {
            let inner = ["args", "ability"];
            let (copy, gone) = without(dig(a, &inner)?, there && k != "Scoped")?;
            Some((put(a, &inner, copy)?, gone))
        }
        "Casting" => {
            let at = ["args", "If", "condition"];
            let c = dig(a, &at)?;
            let mut gone = Vec::new();
            let read = match items(c) {
                Some(all) => {
                    let all = all.iter().map(|c| before_cast(c, &mut gone)).collect();
                    node("AllOf", Some(Value::Arr(all)))
                }
                None => before_cast(c, &mut gone),
            };
            (!gone.is_empty()).then_some(())?;
            Some((put(a, &at, read)?, gone))
        }
        "Triggered" => {
            let at = ["args", "intervening_if"];
            let event = dig(a, &["args", "event"])?;
            let c = dig(a, &at).unwrap_or(&Value::Null);
            if let Some((c, gone)) =
                one_more(event, c).or_else(|| other_deaths(event, c).filter(|_| there))
            {
                return Some((put(a, &at, c)?, vec![gone]));
            }
            others_less_one(a, event)
        }
        _ => None,
    }
}

/// The condition `c` of the source's own casting: a count of other spells cast is one of all of
/// them. Where a spell was cast from is no part of the count (CR 601.2a).
fn before_cast<'a>(c: &'a Value, gone: &mut Vec<Gone<'a>>) -> Value {
    let read = || {
        let cast = text(tested(c)?, &["event", "Spell", "event"]) == Some("Cast");
        let g = strip(dig(c, &CASTS)?, "Source")?;
        let kind = is(&g.read, "Any") || is(&g.read, "Not") || is(&g.read, "AnyOf");
        (cast && kind).then_some((put(c, &CASTS, g.read.clone())?, g))
    };
    match read() {
        Some((copy, g)) => {
            gone.push(g);
            copy
        }
        None => c.clone(),
    }
}

/// The intervening "if" `c` of a trigger on `event`: N others is N + 1 with the event's own object.
fn one_more<'a>(event: &Value, c: &'a Value) -> Option<(Value, Gone<'a>)> {
    let h = tested(c)?;
    let own = own_cast(event, h);
    if !own && !entered_alike(event, h) {
        return None;
    }
    let path = if own { &CASTS } else { &ENTRIES };
    let gone = strip(dig(c, path)?, "EventSubject")?;
    let (test, value) = (
        ["args", "test", "args"],
        ["args", "test", "args", "value", "args"],
    );
    let t = dig(c, &test)?;
    let at_least = matches!(text(t, &["comparison"]), Some("GreaterOrEqual" | "Greater"));
    let Some(Value::Int(n @ 0..)) = dig(c, &value) else {
        return None;
    };
    if !at_least || text(t, &["value", "kind"]) != Some("Constant") {
        return None;
    }
    let more = put(c, &value, Value::Int(n.checked_add(1)?))?;
    Some((put(&more, path, gone.read.clone())?, gone))
}

/// The intervening "if" `c` of a trigger on the beginning of a step: N or more others that died.
/// The source is on the battlefield as the step begins, so none of those is the source.
fn other_deaths<'a>(event: &Value, c: &'a Value) -> Option<(Value, Gone<'a>)> {
    let z = dig(tested(c)?, &["event", "ZoneChange"])?;
    let died = text(z, &["from"]) == Some("Battlefield") && text(z, &["to"]) == Some("Graveyard");
    let step = text(event, &["Turn", "point"]).is_some();
    let t = dig(c, &["args", "test", "args"])?;
    let at_least = matches!(text(t, &["comparison"]), Some("GreaterOrEqual" | "Greater"));
    if !died || !step || !at_least || text(t, &["value", "kind"]) != Some("Constant") {
        return None;
    }
    let gone = strip(dig(c, &ENTRIES)?, "Source")?;
    Some((put(c, &ENTRIES, gone.read.clone())?, gone))
}

/// The triggered ability `a` on `event` whose one instruction puts a counter for each other object
/// of the event's kind that entered: all of them, less the event's own.
fn others_less_one<'a>(a: &'a Value, event: &Value) -> Option<(Value, Vec<Gone<'a>>)> {
    let at = [&COUNTERS[..], &["amount"]].concat();
    let n = dig(a, &at)?;
    let h = dig(n, &["args"]).filter(|h| is(n, "EventHistory") && this_turn(h))?;
    if !entered_alike(event, h) {
        return None;
    }
    let mut gone = strip(dig(n, &MOVED)?, "EventSubject")?;
    let all = put(n, &MOVED, gone.read.clone())?;
    let one = node("Constant", Some(Value::Int(1)));
    let less = node("Subtract", Some(Value::Arr(vec![all.clone(), one])));
    gone.moved = Some((n, all));
    // Wrong lowering (CR 608.2h): the object that entered counts itself.
    let less = match crate::toggle::on("others-count-the-object-itself") {
        true => put(n, &MOVED, gone.read.clone())?,
        false => less,
    };
    Some((put(a, &at, less)?, vec![gone]))
}

/// The spells of the event `v`, when it is a cast of yours.
fn yours(v: &Value) -> Option<&Value> {
    let s = dig(v, &["Spell"])?;
    let one = text(s, &["players", "kind"]) == Some("One");
    let you = text(s, &["players", "args", "kind"]) == Some("AbilityController");
    (one && you && text(s, &["event"]) == Some("Cast")).then(|| dig(s, &["spells"]))?
}

/// `event` is your cast of the source, and `h` counts your other casts of any spell.
fn own_cast(event: &Value, h: &Value) -> bool {
    let this = |s: &Value| is(s, "SameObject") && text(s, &["args", "kind"]) == Some("Source");
    let others = |s: &Value| says(s, "Not", "SameObject", "EventSubject");
    yours(event).is_some_and(this) && dig(h, &["event"]).and_then(yours).is_some_and(others)
}

/// `event` is an object entering under a player's control, and `h` counts the others of exactly
/// that kind that entered under that player's.
fn entered_alike(event: &Value, h: &Value) -> bool {
    let read = || {
        let (e, z) = (dig(event, &["Player"])?, dig(h, &["event", "ZoneChange"])?);
        let entry = text(e, &["event"]) == Some("EntersUnderControl")
            && dig(z, &["from"]) == Some(&Value::Null)
            && text(z, &["to"]) == Some("Battlefield");
        let of = dig(e, &["objects"])?;
        let all = items(of).unwrap_or(std::slice::from_ref(of));
        let of: Vec<_> = all.iter().filter(|v| !is(v, "ControlledBy")).collect();
        // "Under that player's control", or under the control the event itself asks for.
        let whose = |v: &Value| says(v, "ControlledBy", "One", "EventSubject");
        let same = |v: &Value| is(v, "ControlledBy") && all.contains(v);
        let theirs = |v: &Value| whose(v) || same(v);
        let not = |v: &Value| says(v, "Not", "SameObject", "EventSubject");
        let counted = items(dig(z, &["objects"])?)?;
        let kind: Vec<_> = counted.iter().filter(|v| !theirs(v) && !not(v)).collect();
        Some(entry && counted.iter().any(theirs) && !kind.is_empty() && of == kind)
    };
    read().unwrap_or(false)
}
