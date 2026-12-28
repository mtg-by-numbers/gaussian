//! `gx-front::lower::players::vote`: "starting with you, each player votes for [a word] or [a
//! word]", and what the votes for a word then do (CR 701.38).
//!
//! A vote is a choice of one word by each player in turn (701.38a), so the loop of the release is
//! kept and each word gets a bound number, 0 before the loop:
//!
//! ```text
//! a = 0; b = 0; for each player p, from you: p chooses one: { a = a + 1 } or { b = b + 1 }
//! ```
//!
//! | Later read | Read as |
//! |---|---|
//! | `Votes(Word)` | the word's number |
//! | `Voted(Word)` | it is more than 0 |
//! | `MostVotes(Word)` | it is more than every other word's (no word has the most in a tie) |
//! | `MostVotes(Word, tied)` | of two words, it is not less than the other's |
//!
//! Any other read of the vote, a secret one, or a second vote in the body keeps the refusal. So do
//! the cards that change how players vote (701.38d), so a player here has one vote.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::took::{bind_as, field, has_kind, node, obj, set_field};
use crate::json::Value;
use crate::lower::{Refusal, args, kind};
use gx_ir::effect::Effect;

/// The first word's bound number; the release counts its own from 0.
const FIRST: i64 = 200;

/// The most words of a vote: what one choice may offer.
const WORDS: usize = 8;

fn steps(v: Vec<Value>) -> Value {
    obj(&[("instructions", Value::Arr(v))])
}

fn number(k: usize) -> Value {
    node("BoundValue", Value::Int(id(k)))
}

fn id(k: usize) -> i64 {
    FIRST + i64::try_from(k).unwrap_or(0)
}

fn constant(n: i64) -> Value {
    node("Constant", Value::Int(n))
}

/// The voter and the words when the instruction `x` is a loop of one vote for a word by each
/// player.
fn ballot(x: &Value) -> Option<(&Value, Vec<&str>)> {
    let each = (kind(x) == Some("ForEachPlayer")).then(|| args(x))?;
    let [one] = field(field(each, "body"), "instructions").arr()? else {
        return None;
    };
    let vote = field(args(one), "operation");
    let a = (kind(one) == Some("Effect") && kind(vote) == Some("Vote")).then(|| args(vote))?;
    let who = field(a, "actor");
    let voter = kind(who) == Some("One")
        && kind(args(who)) == Some("Bound")
        && args(args(who)) == field(each, "binding");
    let words: Vec<_> = (field(a, "ballot").get("Words")?.arr()?.iter())
        .map(Value::str)
        .collect::<Option<_>>()?;
    // A secret vote is refused, for the votes are asked and told one by one, and so is every member
    // not known here.
    let plain = a.obj()?.iter().all(|(k, _)| {
        matches!(k.as_str(), "actor" | "ballot")
            || matches!(a.get(k), Some(Value::Null | Value::Bool(false)))
    });
    (voter && plain && (2..=WORDS).contains(&words.len())).then_some((who, words))
}

/// The loop `x` with each vote as the choice that adds one to its word's number.
fn counted(x: &Value, who: &Value, n: usize) -> Option<Value> {
    let one_more = |k: usize| {
        let sum = node("Add", Value::Arr(vec![number(k), constant(1)]));
        node("Program", steps(vec![bind_as(id(k), sum)]))
    };
    // Wrong lowering (scenario mutant): each vote is for the first word.
    let of = |k| {
        if crate::toggle::on("each-vote-is-for-the-first-word") {
            0
        } else {
            k
        }
    };
    let choice = node(
        "ChooseAction",
        obj(&[
            ("actor", who.clone()),
            (
                "options",
                Value::Arr((0..n).map(|k| one_more(of(k))).collect()),
            ),
            ("villainous", Value::Bool(false)),
        ]),
    );
    let ask = node("Effect", obj(&[("operation", choice)]));
    Some(node(
        "ForEachPlayer",
        set_field(args(x), "body", steps(vec![ask]))?,
    ))
}

/// Which word `v` names, `{"Word": w}`.
fn word(v: &Value, words: &[&str]) -> Option<usize> {
    let w = v.get("Word")?.str()?;
    words.iter().position(|x| *x == w)
}

/// "Word `k`'s number is `cmp` than `than`".
fn compare(k: usize, cmp: &str, than: Value) -> Value {
    let test = obj(&[("comparison", Value::Str(cmp.into())), ("value", than)]);
    node(
        "Compare",
        obj(&[("left", number(k)), ("test", node("Compare", test))]),
    )
}

/// `v` as a test of the numbers when it asks which word has the most votes.
fn most(v: &Value, words: &[&str]) -> Option<Value> {
    let k = word(field(v, "option"), words)?;
    let tied = match v.get("tied") {
        None | Some(Value::Null | Value::Bool(false)) => false,
        // CR 701.38: with three words a tie may be between two others.
        Some(Value::Bool(true)) if words.len() == 2 => true,
        _ => return None,
    };
    // Wrong lowering (scenario mutant): a tie is nobody's.
    let tied = tied && !crate::toggle::on("a-tied-vote-does-nothing");
    let cmp = if tied { "GreaterOrEqual" } else { "Greater" };
    let mut each: Vec<_> = (0..words.len())
        .filter(|j| *j != k)
        .map(|j| compare(k, cmp, number(j)))
        .collect();
    match each.len() {
        1 => each.pop(),
        _ => Some(node("AllOf", Value::Arr(each))),
    }
}

/// `v` with each read of the vote as a read of the numbers.
fn told(v: &Value, words: &[&str]) -> Value {
    let read = match kind(v) {
        Some("Votes") => word(args(v), words).map(number),
        Some("Voted") => word(args(v), words).map(|k| compare(k, "Greater", constant(0))),
        Some("MostVotes") => most(args(v), words),
        _ => None,
    };
    if let Some(r) = read {
        return r;
    }
    match v {
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), told(x, words))).collect()),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| told(x, words)).collect()),
        _ => v.clone(),
    }
}

/// The body `ins` whose players vote for words, with a bound number for each word; `None` for any
/// other body.
pub(super) fn body(ins: &[Value]) -> Option<Result<Vec<Effect>, Refusal>> {
    let i = ins.iter().position(|x| has_kind(x, "Vote"))?;
    let (who, words) = ballot(&ins[i])?;
    let after: Vec<_> = ins[i + 1..].iter().map(|x| told(x, &words)).collect();
    let left = [
        "Vote",
        "Votes",
        "Voted",
        "MostVotes",
        "VotedFor",
        "BindValue",
    ];
    if (after.iter().chain(&ins[..i])).any(|x| left.iter().any(|k| has_kind(x, k))) {
        return None;
    }
    let mut copy = ins[..i].to_vec();
    copy.extend((0..words.len()).map(|k| bind_as(id(k), constant(0))));
    copy.push(counted(&ins[i], who, words.len())?);
    copy.extend(after);
    let since = crate::fields::mark();
    let lowered = crate::lower::ability::instructions(&copy);
    if lowered.is_ok() {
        // The reads the rewrite replaced are read by the numbers that stand for them.
        for (old, new) in ins.iter().rev().zip(copy.iter().rev()) {
            crate::fields::read_rewritten(since, old, new);
        }
    }
    Some(lowered)
}
