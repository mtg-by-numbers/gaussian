//! `gx-front::lower::statics::tree`: a static's condition made of others (CR 611.3a, 608.2c):
//! "and", "or", "exactly", "no more than", and a condition asked of some player of a group.
//! Each part is lowered by [`super::cond`] itself, a player of a group standing as the
//! ability's controller, so a condition read alone is read here too.
//!
//! [`super::cond`] asks this module last, for a condition it has no single gate for.

use super::cond::cond;
use super::{keys_are, negate};
use crate::fields;
use crate::json::Value;
use crate::lower::{Refusal, args, kind};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::statics::{StaticAbility, StaticCond};

/// The conditions of an "and" or an "or", each lowered; the first refusal stands.
pub(super) fn list(c: &Value, s: &StaticAbility) -> Result<StaticCond, Refusal> {
    let of = args(c).arr().unwrap_or(&[]);
    let of = of
        .iter()
        .map(|x| cond(x, s))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(if kind(c) == Some("AllOf") {
        StaticCond::All(of)
    } else {
        StaticCond::Any(of)
    })
}

/// The negation of `inner` where no gate says it alone; `None` when `inner` does not lower, or
/// is the city's blessing, whose negation only attack and block rules read (`cond`).
pub(super) fn negated(inner: &Value, s: &StaticAbility) -> Option<StaticCond> {
    match cond(inner, s).ok()? {
        StaticCond::CitysBlessing => None,
        c => Some(negate(c)),
    }
}

/// A condition asked of some opponent, or of some player (CR 102.2, 109.4). `None` for another
/// group, and when what is asked names the ability's controller beside the player.
pub(super) fn some_player(c: &Value, s: &StaticAbility) -> Option<StaticCond> {
    let a = args(c);
    if !keys_are(a, &["binding", "condition", "players"]) {
        return None;
    }
    some(a.get("players")?, a, s)
}

/// The group `players` names, seen from the ability's controller.
fn group(players: &Value) -> Option<PlayerSet> {
    match kind(players)? {
        "All" => Some(PlayerSet::All),
        "OpponentsOf" if kind(args(players)) == Some("AbilityController") => {
            Some(PlayerSet::Opponents(PlayerRef::You))
        }
        _ => None,
    }
}

/// The condition of the binder `a` (`binding`, `condition`) asked of some player of `players`.
fn some(players: &Value, a: &Value, s: &StaticAbility) -> Option<StaticCond> {
    let set = group(players)?;
    let (of, b) = (a.get("condition")?, a.get("binding")?.int()?);
    let mut named = Vec::new();
    let asked = asked_of(of, b, &mut named)?;
    let c = rewritten(of, &asked, s)?;
    named.into_iter().for_each(fields::read);
    Some(StaticCond::SomePlayer(set, Box::new(c)))
}

/// What `copy`, `of` rewritten, lowers to; what was read of the copy counts as read of `of`.
fn rewritten(of: &Value, copy: &Value, s: &StaticAbility) -> Option<StaticCond> {
    let since = fields::mark();
    let c = cond(copy, s).ok()?;
    fields::read_rewritten(since, of, copy);
    Some(c)
}

/// `v` with the player bound as `b` standing as the ability's controller; `None` when the
/// controller is named in it already. The numbers of the binding go into `named`. The look reads
/// no member: the lowering that follows does.
fn asked_of<'a>(v: &'a Value, b: i64, named: &mut Vec<&'a Value>) -> Option<Value> {
    Some(match v {
        Value::Arr(xs) => {
            let xs = xs.iter().map(|x| asked_of(x, b, named));
            Value::Arr(xs.collect::<Option<_>>()?)
        }
        Value::Obj(xs) => {
            let of = |k: &str| xs.iter().find(|x| x.0 == k).map(|x| &x.1);
            match (of("kind"), of("args")) {
                (Some(Value::Str(k)), _) if k == "AbilityController" => return None,
                (Some(Value::Str(k)), Some(n)) if k == "Bound" && n.int() == Some(b) => {
                    named.push(n);
                    let you = Value::Str("AbilityController".into());
                    return Some(Value::Obj(vec![("kind".into(), you)]));
                }
                _ => {}
            }
            let xs = xs
                .iter()
                .map(|(k, x)| Some((k.clone(), asked_of(x, b, named)?)));
            Value::Obj(xs.collect::<Option<_>>()?)
        }
        x => x.clone(),
    })
}

/// A number compared with a constant in a way no gate has, said by gates of "at least": "at
/// most `n`" is not `n + 1` or more, "exactly `n`" is `n` or more and not `n + 1` or more. A
/// number of opponents who meet a condition is none of them, some of them or all of them.
pub(super) fn compare(c: &Value, s: &StaticAbility) -> Option<StaticCond> {
    let a = args(c);
    let t = args(a.get("test")?);
    if kind(a.get("test")?) != Some("Compare") || !keys_are(t, &["comparison", "value"]) {
        return None;
    }
    let (left, value) = (a.get("left")?, t.get("value")?);
    let sign = t.get("comparison").and_then(Value::str)?;
    if kind(left) == Some("CountPlayers") {
        return players(args(left), sign, value, s);
    }
    // The count byte of a negated gate holds at most 127.
    let n = constant(value).filter(|n| *n < 127)?;
    let least = |n: i64| rewritten(c, &at_least(c, n)?, s);
    match sign {
        "Greater" => least(n + 1),
        "LessOrEqual" => least(n + 1).map(negate),
        "Less" if n > 0 => least(n).map(negate),
        "Equal" if n == 0 => least(1).map(negate),
        "Equal" if n > 0 => Some(StaticCond::All(vec![least(n)?, negate(least(n + 1)?)])),
        _ => None,
    }
}

/// How many players of the group `set` who meet its condition `sign` `value`.
fn players(set: &Value, sign: &str, value: &Value, s: &StaticAbility) -> Option<StaticCond> {
    let [players, matching] = (kind(set) == Some("Intersection"))
        .then(|| args(set).arr())
        .flatten()?
    else {
        return None;
    };
    if kind(matching) != Some("Matching") || !keys_are(args(matching), &["binding", "condition"]) {
        return None;
    }
    let some = some(players, args(matching), s)?;
    // As many as the group has: none of them fails the condition.
    if sign == "Equal" && kind(value) == Some("CountPlayers") {
        let StaticCond::SomePlayer(of, c) = some else {
            return None;
        };
        let every = negate(StaticCond::SomePlayer(of, Box::new(negate(*c))));
        return (group(args(value)) == Some(of)).then_some(every);
    }
    match (sign, constant(value)?) {
        ("Equal" | "LessOrEqual", 0) | ("Less", 1) => Some(negate(some)),
        ("GreaterOrEqual", 1) | ("Greater", 0) => Some(some),
        _ => None,
    }
}

/// The constant `v`.
fn constant(v: &Value) -> Option<i64> {
    (kind(v) == Some("Constant"))
        .then(|| args(v).int())
        .flatten()
}

/// The comparison `c` asking for `n` or more in place of its own test.
fn at_least(c: &Value, n: i64) -> Option<Value> {
    fn node(kind: &str, args: Value) -> Value {
        let kind = Value::Str(kind.into());
        Value::Obj(vec![("kind".into(), kind), ("args".into(), args)])
    }
    let test = Value::Obj(vec![
        ("comparison".into(), Value::Str("GreaterOrEqual".into())),
        ("value".into(), node("Constant", Value::Int(n))),
    ]);
    let left = args(c).get("left")?.clone();
    let of = vec![
        ("left".into(), left),
        ("test".into(), node("Compare", test)),
    ];
    Some(node("Compare", Value::Obj(of)))
}
