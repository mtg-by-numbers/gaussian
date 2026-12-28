//! `gx-front::lower::dice`: "roll a d20", a results table, and an amount
//! equal to the result (CR 706.1a, 706.2, 706.3a, 706.4).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `Keyword { RollDie { sides: n, times: null }, actor: AbilityController }`, result `r` | `Effect::BindValue(id(r), Expr::RollDie(n))`: one die, rolled once, its result kept for the rest of the resolution | 706.1a, 706.2 |
//! | the same, and a later test of `Add(DieResult(r), e)` ("roll a d20 and add e") | `BindValue(id(r), Add(RollDie(n), e))`: the modifier is part of the result, counted as the die is rolled | 706.2, 706.3b |
//! | `DieResult(r)` (`super::arith`), or the tested `Add(DieResult(r), e)` | `Value::Bound(id(r))` | 706.4 |
//! | a results table: one `If` for each range | one `Effect::If` for each row; every row reads the one kept result, so exactly one applies | 706.3a |
//!
//! A row of a table whose modifier is a count ("the number of cards in your
//! hand") must not count again after an earlier row changed it (CR 706.3b):
//! only the roll counts, the rows read the kept total.
//!
//! "Roll two d4 and choose one result" (`Keyword RollTwoInOrder { sides }`) is two rolls, each kept, and
//! a choice (CR 608.2d) made by the player who rolled: what is left of the body, with `DieResultAt(0)` the
//! one result and `DieResultAt(1)` the other, or the other way round ([`two`]).
//!
//! Refused: several dice in one instruction (`shape:roll several dice`), a roll
//! by another player (`shape:roll player`), and two different modifiers of one
//! roll or a modified roll read without its modifier (`shape:roll modifier`).
//!
//! Design: [705-706 coins and dice](../../../../docs/rules/705-706-coins-and-dice.md).

use super::filter::{comparison, number as lower_number};
use super::lanes::Answer;
use super::{Refusal, args, kind, null, shape};
use crate::json::Value;
use crate::toggle;
use gx_ir::arith::Expr;
use gx_ir::effect::Effect;
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// The first bound-value id of a die's result: result ids and payment ordinals
/// count up from 0, the lowering's own ids down from 255.
const FIRST: i64 = 128;

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The bound-value id of the die rolled by the instruction with result `r`.
pub(super) fn id(r: Option<i64>) -> Result<u8, Refusal> {
    r.filter(|r| (0..64).contains(r))
        .and_then(|r| u8::try_from(FIRST + r).ok())
        .ok_or_else(|| shape("roll result"))
}

/// The `RollDie` arguments, the roller and the result of a roll instruction.
pub(super) fn roll(inst: &Value) -> Option<(&Value, &Value, Option<i64>)> {
    let a = (kind(inst) == Some("Effect")).then(|| args(inst))?;
    let op = field(a, "operation");
    let x = args(op);
    let die = (kind(op) == Some("Keyword")).then(|| field(x, "action").get("RollDie"))??;
    Some((die, field(x, "actor"), field(a, "result").int()))
}

/// The result `Add(DieResult(r), e)` reads and its modifier `e`.
fn modified(v: &Value) -> Option<(i64, &Value)> {
    let [d, e] = (kind(v) == Some("Add")).then(|| args(v).arr())?? else {
        return None;
    };
    (kind(d) == Some("DieResult")).then(|| args(d).int().map(|r| (r, e)))?
}

/// Collects what each number test in `v` compares with result `r`: the
/// modifier, or `None` for the plain result.
fn tested<'a>(v: &'a Value, r: i64, out: &mut Vec<Option<&'a Value>>) {
    if kind(v) == Some("Compare") {
        let l = field(args(v), "left");
        match modified(l) {
            Some((x, e)) if x == r => out.push(Some(e)),
            _ if kind(l) == Some("DieResult") && args(l).int() == Some(r) => out.push(None),
            _ => {}
        }
    }
    match v {
        Value::Obj(m) => m.iter().for_each(|(_, x)| tested(x, r, out)),
        Value::Arr(xs) => xs.iter().for_each(|x| tested(x, r, out)),
        _ => {}
    }
}

/// How often `v` reads the result `r` at all.
fn reads(v: &Value, r: i64) -> usize {
    let own = usize::from(kind(v) == Some("DieResult") && args(v).int() == Some(r));
    own + match v {
        Value::Obj(m) => m.iter().map(|(_, x)| reads(x, r)).sum(),
        Value::Arr(xs) => xs.iter().map(|x| reads(x, r)).sum(),
        _ => 0,
    }
}

/// Lowers the roll at `ins[at]`, with the modifier the later tests add to it.
pub(crate) fn run(ins: &[Value], at: usize) -> Option<(usize, Result<Vec<Effect>, Refusal>)> {
    if let Some((sides, actor)) = pair(ins.get(at)?) {
        return Some((ins.len() - at, two(sides, actor, &ins[at + 1..])));
    }
    let (die, actor, r) = roll(ins.get(at)?)?;
    Some((1, one(die, actor, r, &ins[at + 1..]).map(|e| vec![e])))
}

/// The sides and the roller of `RollTwoInOrder`.
fn pair(inst: &Value) -> Option<(&Value, &Value)> {
    let op = (kind(inst) == Some("Effect")).then(|| field(args(inst), "operation"))?;
    let x = (kind(op) == Some("Keyword")).then(|| args(op))?;
    let die = field(x, "action").get("RollTwoInOrder")?;
    Some((field(die, "sides"), field(x, "actor")))
}

/// The results of [`two`], the last ids a die's result can have.
const PAIR: [i64; 2] = [62, 63];

/// Two dice rolled, then `rest` done with the one result the roller chooses and the other (CR 706.4,
/// 608.2d). The choice is made once both are known and before anything is done with them.
fn two(sides: &Value, actor: &Value, rest: &[Value]) -> Result<Vec<Effect>, Refusal> {
    if kind(actor) != Some("One") || kind(args(actor)) != Some("AbilityController") {
        return Err(shape("roll player"));
    }
    let roll = Num::Expr(Box::new(Expr::RollDie(die_sides(sides)?)));
    let mut out = Vec::new();
    for r in PAIR {
        out.push(Effect::BindValue(id(Some(r))?, roll.clone()));
    }
    let way = |[a, b]: [i64; 2]| {
        let named: Option<Vec<_>> = rest.iter().map(|x| with_results(x, [a, b])).collect();
        let named = named.ok_or_else(|| shape("roll result"))?;
        let since = crate::fields::mark();
        let out = super::ability::instructions(&named)?;
        // What the lowering read of the copy it read of the text; a member nothing read stays unread.
        for (x, y) in rest.iter().zip(&named) {
            crate::fields::read_rewritten(since, x, y);
        }
        Ok::<_, Refusal>(out)
    };
    let [a, b] = PAIR;
    // Test-only wrong compiles: the first die is the chosen one; both amounts are the one result.
    let other = if toggle::on("chosen-die-is-read-twice") {
        a
    } else {
        b
    };
    let first = way([a, other])?;
    if toggle::on("two-dice-in-the-order-rolled") {
        out.extend(first);
        return Ok(out);
    }
    out.push(Effect::ChooseOne(Box::new([first, way([b, a])?])));
    Ok(out)
}

/// `v` with each `DieResultAt` of the pair as the `DieResult` that `ids` has at its place; `None`
/// for a place or a roll that is not the pair's.
fn with_results(v: &Value, ids: [i64; 2]) -> Option<Value> {
    if kind(v) == Some("DieResultAt") {
        let at = args(v);
        let i = usize::try_from(field(at, "index").int()?).ok()?;
        let r = (field(at, "result").int() == Some(0)).then(|| ids.get(i))??;
        return Some(Value::Obj(vec![
            ("kind".into(), Value::Str("DieResult".into())),
            ("args".into(), Value::Int(*r)),
        ]));
    }
    Some(match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| Some((k.clone(), with_results(x, ids)?)))
                .collect::<Option<_>>()?,
        ),
        Value::Arr(xs) => Value::Arr(
            xs.iter()
                .map(|x| with_results(x, ids))
                .collect::<Option<_>>()?,
        ),
        v => v.clone(),
    })
}

/// The number of sides of a die (CR 706.1a).
fn die_sides(v: &Value) -> Result<u16, Refusal> {
    v.int()
        .and_then(|n| u16::try_from(n).ok())
        .filter(|&n| n > 0)
        .ok_or_else(|| shape("roll sides"))
}

fn one(die: &Value, actor: &Value, r: Option<i64>, rest: &[Value]) -> Result<Effect, Refusal> {
    if !null(die.get("times")) {
        return Err(shape("roll several dice"));
    }
    if kind(actor) != Some("One") || kind(args(actor)) != Some("AbilityController") {
        return Err(shape("roll player"));
    }
    let id = id(r)?;
    let sides = die_sides(field(die, "sides"))?;
    let roll = Num::Expr(Box::new(Expr::RollDie(sides)));
    let mut tests = Vec::new();
    for x in rest {
        tested(x, r.unwrap_or(-1), &mut tests);
    }
    // CR 706.2: "roll a d20 and add N": one modifier, in every test alike.
    let Some(&first) = tests.first() else {
        return Ok(Effect::BindValue(id, roll));
    };
    // A read outside the tests would count the modifier twice, or not at all.
    let all: usize = rest.iter().map(|x| reads(x, r.unwrap_or(-1))).sum();
    if tests.iter().any(|t| *t != first) || (first.is_some() && all != tests.len()) {
        return Err(shape("roll modifier"));
    }
    Ok(Effect::BindValue(
        id,
        match first {
            // Test-only wrong compile: the natural result is read.
            Some(e) if toggle::on("die-modifier-left-out") => {
                lower_number(e)?;
                roll
            }
            Some(e) => Num::Expr(Box::new(Expr::Add(roll, lower_number(e)?))),
            None => roll,
        },
    ))
}

/// A test of a die's result, one bound of a row of its table or a single one
/// (CR 706.3a, 706.4). The tested number `Add(DieResult(r), e)` is the total the
/// roll kept, its modifier counted then and not again (CR 706.2, 706.3b); `e` is
/// lowered here too, so a modifier no lowering reads is refused by its own name.
pub(crate) fn cond(left: &Value, test: &Value) -> Answer<Cond> {
    let added = modified(left);
    let r = match added {
        Some((r, _)) => Some(r),
        None => (kind(left) == Some("DieResult")).then(|| args(left).int())?,
    };
    Some(row(r, added.map(|(_, e)| e), args(test)))
}

fn row(r: Option<i64>, add: Option<&Value>, t: &Value) -> Result<Cond, Refusal> {
    let left = Num::Bound(id(r)?);
    if let Some(e) = add {
        lower_number(e)?;
    }
    let op = comparison(field(t, "comparison"))?;
    let value = lower_number(field(t, "value"))?;
    let (op, value) = match op {
        // Test-only wrong compiles: a range stops short of its last number, or
        // has no last number at all, so the rows after it run too.
        Cmp::Le if toggle::on("die-range-misses-its-last") => (Cmp::Lt, value),
        Cmp::Le if toggle::on("die-range-has-no-end") => (Cmp::Ge, Num::Fixed(0)),
        op => (op, value),
    };
    Ok(Cond::Compare(left, op, value))
}
