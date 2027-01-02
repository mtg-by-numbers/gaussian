//! `gx-front::lower::players::word`: an instruction done by, or to, the players of one target
//! word of several players (CR 115.1, 601.2c, 608.2b).
//!
//! | Release shape | IR | CR |
//! |---|---|---|
//! | the word's places | `Effect::KeepPlayer(Target(j))` for each, first in the body: the players still legal are kept once | 608.2b, 608.2c |
//! | a draw, a mill, a gain or loss of life with `players` the word | a loop that acts for the kept players (`super::by_each`) | 608.2h |
//! | a discard or a sacrifice with `players` the word, a move of the word's graveyards, `ForEachPlayer` over the word | `ForEachPlayer(All, If(Kept(me), ..))` | 101.4 |
//! | a last instruction with a `CountObjects` over the word in it | a number that starts at 0 and goes up by each kept player's own count, then the instruction with that number ([`total`]) | 608.2c, 608.2h |
//! | the same with a `CountPlayers` of those of the word who pass a test | the same, each kept player who passes it counting one | 608.2c, 608.2h |
//! | what an instruction of the first rows moved, read by a later one | `Effect::Kept` of its loop ([`keeps`]) | 608.2c |
//!
//! A body whose word is read by [`plain`] instructions only keeps the union of one arm a place.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{holds, raw, took};
use crate::json::Value;
use crate::lower::lanes::m1_thisway::EFFECT;
use crate::lower::result_set::kept;
use crate::lower::total_word;
use crate::lower::{Refusal, ability, any_node, replace_nodes};
use gx_ir::effect::{Effect, KEPT};
use gx_ir::filter::PlayerRef;

fn node(k: &str, a: Value) -> Value {
    obj(vec![("kind", Value::Str(k.into())), ("args", a)])
}

fn obj(members: Vec<(&str, Value)>) -> Value {
    Value::Obj(members.into_iter().map(|(k, v)| (k.into(), v)).collect())
}

fn kind(v: &Value) -> Option<&str> {
    raw(v, "kind")?.str()
}

/// `v` with member `key` replaced by `val`.
fn with(v: &Value, key: &str, val: Value) -> Value {
    let Value::Obj(m) = v else { return v.clone() };
    let pick = |(k, x): &(String, Value)| {
        let x = if k == key { val.clone() } else { x.clone() };
        (k.clone(), x)
    };
    Value::Obj(m.iter().map(pick).collect())
}

/// The target places of the word `v` is, spread by the target lane.
fn places(v: &Value) -> Option<Vec<u8>> {
    raw(v, total_word::MARK).filter(|_| kind(v) == Some("Union"))?;
    let Value::Arr(arms) = raw(v, "args")? else {
        return None;
    };
    arms.iter()
        .map(|a| match kind(a)? {
            "Targets" => u8::try_from(raw(a, "args")?.int()?).ok(),
            _ => None,
        })
        .collect()
}

/// The path from an instruction to the player set it is done by, and what the instruction is.
enum Read<'a> {
    /// An operation with `players` the word.
    Acts(&'a Value, &'a Value),
    /// A move of every card of a zone of the word's players.
    Moves,
    /// A loop over the word.
    Loop(&'a Value),
}

/// How the instruction `x` reads a word of players, and the word.
fn read(x: &Value) -> Option<(Read<'_>, &Value)> {
    let a = raw(x, "args")?;
    if kind(x) == Some("ForEachPlayer") {
        let set = raw(a, "players")?;
        return places(set).map(|_| (Read::Loop(a), set));
    }
    let op = raw(a, "operation").filter(|_| kind(x) == Some("Effect"))?;
    let oa = raw(op, "args")?;
    if let Some(set) = raw(oa, "players") {
        return places(set).map(|_| (Read::Acts(op, oa), set));
    }
    let scope = raw(raw(raw(oa, "objects")?, "args")?, "scope")?;
    let set = raw(raw(scope, "Players")?, "players")?;
    places(set)
        .filter(|_| kind(op) == Some("Move"))
        .map(|_| (Read::Moves, set))
}

fn constant(op: &Value) -> bool {
    raw(op, "amount").and_then(kind) == Some("Constant")
}

/// Whether the union of arms already lowers `r`, one arm a place.
fn plain(r: &Read<'_>) -> bool {
    matches!(r, Read::Acts(op, a)
        if matches!(kind(op), Some("Draw" | "GainLife" | "LoseLife" | "Mill")) && constant(a))
}

/// The id that what `x` moved is kept under: the loop over the kept players that `x` lowers to has no
/// effect index before the whole body is read. `None` for an instruction that is no such loop.
pub(in crate::lower) fn keeps(x: &Value) -> Option<i64> {
    let (r, _) = read(x).filter(|(r, _)| !plain(r))?;
    let id = raw(raw(x, "args")?, "result")?.int()?;
    (!matches!(r, Read::Loop(_)) && kept::IDS.contains(&id)).then(|| i64::from(KEPT) + id)
}

/// Whether a read in `v` names the effect of an index that `of` takes.
fn marked(v: &Value, of: impl Fn(i64) -> bool) -> bool {
    any_node(v, &|v| raw(v, EFFECT).and_then(Value::int).is_some_and(&of))
}

/// The instruction `x` done by each kept player, read as `r`; `None` for one the kept players
/// cannot do one after another.
fn by_kept(x: &Value, r: &Read<'_>, set: &Value) -> Option<Value> {
    let me = node("Bound", Value::Int(0));
    let one = node("One", me.clone());
    let when = |who: Value, body: Value| {
        let test = obj(vec![
            ("condition", node("KeptPlayer", who)),
            ("then", body),
            ("otherwise", Value::Null),
        ]);
        obj(vec![("instructions", Value::Arr(vec![node("If", test)]))])
    };
    let all = obj(vec![("kind", Value::Str("All".into()))]);
    let each = |act: Value| {
        let body = obj(vec![("instructions", Value::Arr(vec![act]))]);
        node(
            "ForEachPlayer",
            obj(vec![
                ("binding", Value::Int(0)),
                ("body", when(me.clone(), body)),
                ("in_chosen_direction", Value::Bool(false)),
                ("players", all.clone()),
                ("starting_with", Value::Null),
            ]),
        )
    };
    match r {
        Read::Loop(a) => {
            let who = node("Bound", raw(a, "binding")?.clone());
            let a = with(a, "body", when(who, raw(a, "body")?.clone()));
            Some(node("ForEachPlayer", with(&a, "players", all)))
        }
        // Each picks their own cards, then all are discarded: a number no discard changes.
        Read::Acts(op, a) if kind(op) == Some("Discard") => {
            let fixed = constant(a) || raw(a, "amount").is_some_and(super::still);
            fixed.then(|| each(super::swap(x, set, &one)))
        }
        // Each picks among their own permanents, then all go.
        Read::Acts(op, _) if kind(op) == Some("Sacrifice") => Some(each(super::swap(x, set, &one))),
        Read::Acts(..) => {
            let kept = obj(vec![
                ("binding", Value::Int(0)),
                ("condition", node("KeptPlayer", me)),
            ]);
            Some(super::swap(x, set, &node("Matching", kept)))
        }
        Read::Moves => Some(each(super::swap(x, set, &one))),
    }
}

/// How many leading `KeepPlayer` effects [`body`] will prepend for `ins` (0 when [`body`] does not apply).
pub(in crate::lower) fn lead(ins: &[Value]) -> usize {
    let reads: Vec<_> = ins.iter().map(read).collect();
    let mut some = reads.iter().flatten();
    let Some((_, word)) = some.next() else {
        return 0;
    };
    let Some(word) = places(word) else { return 0 };
    let same = some.all(|(_, w)| places(w).as_ref() == Some(&word));
    let lowers = reads.iter().flatten().all(|(r, _)| plain(r));
    if !same || word.first() != Some(&0) || (lowers && word.len() <= 4) {
        return 0;
    }
    word.len()
}

/// The body `ins` whose one word of target players does what a union of its places does not
/// lower: the players still legal are kept, then act. `None` for any other body.
pub(super) fn body(ins: &[Value]) -> Option<Result<Vec<Effect>, Refusal>> {
    if let Some(r) = total(ins) {
        return Some(r);
    }
    let reads: Vec<_> = ins.iter().map(read).collect();
    let mut some = reads.iter().flatten();
    let word = places(some.next()?.1)?;
    let same = some.all(|(_, w)| places(w).as_ref() == Some(&word));
    let lowers = reads.iter().flatten().all(|(r, _)| plain(r));
    // The places of a later mode's word follow the other modes'.
    if !same || word.first() != Some(&0) || (lowers && word.len() <= 4) {
        return None;
    }
    let mut copy = Vec::new();
    for (i, (x, r)) in ins.iter().zip(&reads).enumerate() {
        let Some((r, set)) = r else {
            copy.push(x.clone());
            continue;
        };
        let done = by_kept(x, r, set)?;
        let asked = |id: &i64| ins[i + 1..].iter().any(|x| marked(x, |at| at == *id));
        copy.push(match keeps(x).filter(asked) {
            Some(id) => kept::keep_all(&done, id),
            None => done,
        });
    }
    let since = crate::fields::mark();
    let lowered = ability::instructions(&copy);
    if lowered.is_ok() {
        for ((old, new), r) in ins.iter().zip(&copy).zip(&reads) {
            credit(since, old, new, r.as_ref().map(|r| &r.0));
            if let Some((_, set)) = r {
                crate::fields::read(set);
            }
        }
    }
    Some(lowered.map(|act| {
        let keep = |j: &u8| Effect::KeepPlayer(PlayerRef::Target(*j));
        word.iter().map(keep).chain(act).collect()
    }))
}

/// What one player adds to a count over `word`: the number their turn binds as, and the step that
/// adds to `sum`, their own count or one for a player who passes the test.
fn share(count: &Value, word: &Value, sum: &Value) -> Option<(Value, Value)> {
    let more = |by: Value| {
        // Wrong lowering (scenario mutant): each player's count takes the place of those before it.
        let all = match crate::toggle::on("word-sum-is-the-last-players") {
            true => by,
            false => node("Add", Value::Arr(vec![sum.clone(), by])),
        };
        took::bind_as(0, all)
    };
    if kind(count) == Some("CountObjects") {
        let me = Value::Int(0);
        let own = super::swap(count, word, &node("One", node("Bound", me.clone())));
        return (!holds(count, "Bound")).then(|| (me, more(own)));
    }
    let [a, b] = raw(raw(count, "args")?, "args")?.arr()? else {
        return None;
    };
    let test = if a == word { b } else { a };
    let t = raw(test, "args").filter(|_| kind(test) == Some("Matching"))?;
    let one = more(node("Constant", Value::Int(1)));
    // Wrong lowering (scenario mutant): nobody is asked what they did.
    let add = match crate::toggle::on("word-counts-any-player-of-it") {
        true => one,
        false => took::when(raw(t, "condition")?.clone(), one),
    };
    Some((raw(t, "binding")?.clone(), add))
}

/// The body `ins` whose last instruction holds a count over the word, whatever the instruction is: a
/// loop over the word ([`body`]) adds up each player's share, and the instruction reads the sum once
/// (CR 608.2c, 608.2h). `None` for a body with no such count.
fn total(ins: &[Value]) -> Option<Result<Vec<Effect>, Refusal>> {
    let (x, before) = ins.split_last()?;
    if kind(x) != Some("Effect") || read(x).is_some() {
        return None;
    }
    let (mut word, mut count) = (None, None);
    replace_nodes(x, &mut |v| {
        places(v).map(|_| word.get_or_insert_with(|| v.clone()).clone())
    });
    let (word, sum) = (word?, node("BoundValue", Value::Int(0)));
    let once = replace_nodes(x, &mut |v| {
        let among = raw(v, "args").filter(|a| kind(a) == Some("Intersection"));
        let over = match kind(v) {
            Some("CountObjects") => any_node(v, &|v| *v == word),
            Some("CountPlayers") => among
                .and_then(|a| raw(a, "args")?.arr())
                .is_some_and(|sets| sets.contains(&word)),
            _ => false,
        };
        over.then(|| count.replace(v.clone()))
            .filter(Option::is_none)
            .map(|_| sum.clone())
    });
    let count = count?;
    let (me, add) = share(&count, &word, &sum)?;
    // Nothing else may ask for the players of a word, or use the number; the steps added here move
    // every effect a read names by its index.
    let asks = |v: &Value| any_node(v, &|v| places(v).is_some());
    let number = |v: &Value| holds(v, "BoundValue") || holds(v, "BindValue");
    let indexed = |v: &Value| marked(v, |at| at < i64::from(KEPT));
    if asks(&once)
        || asks(&add)
        || holds(&once, "Bound")
        || number(x)
        || before.iter().any(number)
        || ins.iter().any(indexed)
    {
        return None;
    }
    let own = super::swap(x, &word, &node("One", node("Bound", me.clone())));
    let turn = obj(vec![
        ("binding", me),
        (
            "body",
            obj(vec![("instructions", Value::Arr(vec![add.clone()]))]),
        ),
        ("in_chosen_direction", Value::Bool(false)),
        ("players", word),
        ("starting_with", Value::Null),
    ]);
    let none = took::bind_as(0, node("Constant", Value::Int(0)));
    let mut list = before.to_vec();
    list.extend([none, node("ForEachPlayer", turn), once.clone()]);
    let since = crate::fields::mark();
    let lowered = body(&list)?;
    if lowered.is_ok() {
        for (old, new) in before.iter().zip(&list) {
            credit(since, old, new, None);
        }
        for read in [&once, &own, x] {
            credit(since, x, read, None);
        }
    }
    Some(lowered)
}

/// What the loop `v` this module wrote does for a kept player.
fn inner(v: &Value) -> Option<&Value> {
    let Value::Arr(xs) = raw(raw(raw(v, "args")?, "body")?, "instructions")? else {
        return None;
    };
    raw(raw(xs.first()?, "args")?, "then")
}

/// Credits what the lowering of `new` read to the instruction `old` it stands for.
fn credit(since: crate::fields::Mark, old: &Value, new: &Value, r: Option<&Read<'_>>) {
    crate::fields::read_rewritten(since, old, new);
    let Some(then) = inner(new) else { return };
    match r {
        Some(Read::Loop(a)) => {
            if let Some(b) = raw(a, "body") {
                crate::fields::read_rewritten(since, b, then);
            }
        }
        Some(_) => {
            if let Some(Value::Arr(xs)) = raw(then, "instructions")
                && let Some(x) = xs.first()
            {
                crate::fields::read_rewritten(since, old, x);
            }
        }
        None => {}
    }
}
