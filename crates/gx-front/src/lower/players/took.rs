//! `gx-front::lower::players::took`: a mandatory per-opponent payment
//! followed by an effect reading the count of opponents who could not pay
//! (CR 101.4, 118.12, 608.2c, 608.2h).
//!
//! Matches `[ForEachPlayer(OpponentsOf(You), b, [PayCost(Bound(b), optional: false, cost) -> r]), E(CountPlayers(Intersection(OpponentsOf(You), Matching(Not(PlayerTook(Bound(b), r))))))]`
//! and rewrites it to initialize a `BindValue(0, 0)` counter, increment it
//! inside the loop when `Not(PaymentChosen(0))`, and substitute `BoundValue(0)`
//! in `E`.
//!
//! "For each opponent who does" of an act that moves no object, creating a token, is the same
//! bound number: it goes up by one for each player who chose to act (CR 608.2c, 608.2d).
//!
//! "For each opponent who drew a card this way" after each opponent draws is that number too: up by
//! one for each opponent whose draw gave a card, however many it gave (CR 608.2c, 121.2).
//!
//! "Each player who does draws seven cards": a loop asks each player and keeps those who choose
//! to act (`Effect::KeepPlayer`), a second one has the kept ones do it, and the later
//! instruction acts for them too (`crate::lower::players`). It takes the acts a player who says yes always does ([`always`]).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use crate::json::Value;
use crate::lower::ability::instructions;
use crate::lower::{Refusal, args, kind};
use gx_ir::effect::Effect;

pub(super) fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

pub(super) fn obj(members: &[(&str, Value)]) -> Value {
    Value::Obj(
        members
            .iter()
            .map(|(k, v)| ((*k).into(), v.clone()))
            .collect(),
    )
}

pub(super) fn node(k: &str, a: Value) -> Value {
    obj(&[("kind", Value::Str(k.into())), ("args", a)])
}

pub(super) fn set_field(v: &Value, key: &str, val: Value) -> Option<Value> {
    let m = v
        .obj()?
        .iter()
        .map(|(k, x)| (k.clone(), if k == key { val.clone() } else { x.clone() }));
    Some(Value::Obj(m.collect()))
}

fn is_opponents_of_you(v: &Value) -> bool {
    matches!(kind(v), Some("OpponentsOf" | "OthersThan"))
        && kind(args(v)) == Some("AbilityController")
}

fn is_not_took(v: &Value, res: i64) -> bool {
    if kind(v) != Some("Matching") {
        return false;
    }
    let m = args(v);
    let Some(mb) = field(m, "binding").int() else {
        return false;
    };
    let cond = field(m, "condition");
    let inner = args(cond);
    let pt = args(inner);
    kind(cond) == Some("Not")
        && kind(inner) == Some("PlayerTook")
        && kind(field(pt, "player")) == Some("Bound")
        && args(field(pt, "player")).int() == Some(mb)
        && field(pt, "result").int() == Some(res)
}

fn flatten_intersection<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
    if kind(v) == Some("Intersection")
        && let Some(xs) = args(v).arr()
    {
        xs.iter().for_each(|x| flatten_intersection(x, out));
        return;
    }
    out.push(v);
}

fn is_failed_opponents(v: &Value, res: i64) -> bool {
    if kind(v) != Some("Intersection") {
        return false;
    }
    let mut leaves = Vec::new();
    flatten_intersection(v, &mut leaves);
    let (mut opp, mut took) = (0usize, 0usize);
    for leaf in leaves {
        if is_opponents_of_you(leaf) {
            opp += 1;
        } else if is_not_took(leaf, res) {
            took += 1;
        } else {
            return false;
        }
    }
    opp >= 1 && took == 1
}

pub(super) fn has_kind(v: &Value, want: &str) -> bool {
    kind(v) == Some(want)
        || match v {
            Value::Obj(m) => m.iter().any(|(_, x)| has_kind(x, want)),
            Value::Arr(xs) => xs.iter().any(|x| has_kind(x, want)),
            _ => false,
        }
}

fn replace_count(v: &Value, res: i64, hits: &mut usize) -> Value {
    if kind(v) == Some("CountPlayers") && is_failed_opponents(args(v), res) {
        *hits += 1;
        return node("BoundValue", Value::Int(0));
    }
    match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| (k.clone(), replace_count(x, res, hits)))
                .collect(),
        ),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| replace_count(x, res, hits)).collect()),
        _ => v.clone(),
    }
}

fn pay_loop(inst: &Value) -> Option<(i64, &Value)> {
    let fe = (kind(inst) == Some("ForEachPlayer")).then(|| args(inst))?;
    if !field(fe, "starting_with").is_null()
        || matches!(fe.get("in_chosen_direction"), Some(Value::Bool(true)))
        || !is_opponents_of_you(field(fe, "players"))
    {
        return None;
    }
    let b = field(fe, "binding")
        .int()
        .filter(|&n| u8::try_from(n).is_ok())?;
    let [pay_inst] = field(field(fe, "body"), "instructions").arr()? else {
        return None;
    };
    let pa = (kind(pay_inst) == Some("Effect")).then(|| args(pay_inst))?;
    let res = field(pa, "result").int()?;
    let po =
        (kind(field(pa, "operation")) == Some("PayCost")).then(|| args(field(pa, "operation")))?;
    let p = field(po, "player");
    let ok = po.get("optional") == Some(&Value::Bool(false))
        && kind(p) == Some("Bound")
        && args(p).int() == Some(b);
    ok.then_some((res, pay_inst))
}

/// The body's bound number becomes `val`.
fn bind(val: Value) -> Value {
    bind_as(0, val)
}

/// The bound number `id` becomes `val`.
pub(super) fn bind_as(id: i64, val: Value) -> Value {
    let op = node("BindValue", obj(&[("value", val)]));
    node(
        "Effect",
        obj(&[("result", Value::Int(id)), ("operation", op)]),
    )
}

/// The body's bound number goes up by one.
fn count_one_more() -> Value {
    let now = node("BoundValue", Value::Int(0));
    let one = node("Constant", Value::Int(1));
    bind(node("Add", Value::Arr(vec![now, one])))
}

/// `then` only when `cond` holds.
pub(super) fn when(cond: Value, then: Value) -> Value {
    let body = |v| obj(&[("instructions", Value::Arr(v))]);
    let (then, otherwise) = (body(vec![then]), body(vec![]));
    node(
        "If",
        obj(&[
            ("condition", cond),
            ("then", then),
            ("otherwise", otherwise),
        ]),
    )
}

fn rewrite_pair(ins: &[Value]) -> Option<Vec<Value>> {
    let [inst0, inst1] = ins else {
        return None;
    };
    let (res, pay_inst) = pay_loop(inst0)?;
    if has_kind(inst1, "BindValue") {
        return None;
    }
    let mut hits = 0usize;
    let inst1_new = replace_count(inst1, res, &mut hits);
    if hits == 0 || has_kind(&inst1_new, "PlayerTook") {
        return None;
    }
    let init = bind(node("Constant", Value::Int(0)));
    let cond = node("Not", node("PaymentChosen", Value::Int(0)));
    let if_not_paid = when(cond, count_one_more());
    let loop_body = obj(&[(
        "instructions",
        Value::Arr(vec![pay_inst.clone(), if_not_paid]),
    )]);
    let fe = node("ForEachPlayer", set_field(args(inst0), "body", loop_body)?);
    Some(vec![init, fe, inst1_new])
}

/// `CountPlayers` of the looped players who did `res`, as the bound number of them.
fn replace_did(v: &Value, res: i64, hits: &mut usize) -> Value {
    let did = |s: &Value| {
        let m = args(s);
        let p = args(field(m, "condition"));
        kind(s) == Some("Matching")
            && kind(field(m, "condition")) == Some("PlayerTook")
            && field(p, "result").int() == Some(res)
            && kind(field(p, "player")) == Some("Bound")
            && args(field(p, "player")) == field(m, "binding")
    };
    if kind(v) == Some("CountPlayers") && did(args(v)) {
        *hits += 1;
        return node("BoundValue", Value::Int(0));
    }
    match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| (k.clone(), replace_did(x, res, hits)))
                .collect(),
        ),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| replace_did(x, res, hits)).collect()),
        _ => v.clone(),
    }
}

/// The step of a loop as "the player may act", and the number of the result a later read
/// names. An optional payment of nothing but an action of the player who pays, as the typed
/// form writes the same words, is that action (CR 608.2d).
pub(super) fn may_act(step: &Value) -> Option<(Value, i64)> {
    let a = args(step);
    if kind(step) == Some("Optional") {
        let last = field(field(a, "body"), "instructions").arr()?.last()?;
        return Some((step.clone(), field(args(last), "result").int()?));
    }
    let pay = field(a, "operation");
    let [part] = field(field(args(pay), "cost"), "parts").arr()? else {
        return None;
    };
    let (who, act) = (field(args(pay), "player"), part.get("PlayerAction")?);
    let by = field(act, "player");
    let whole = kind(pay) == Some("PayCost")
        && field(args(pay), "optional") == &Value::Bool(true)
        && kind(who) == Some("Bound")
        && kind(by) == Some("Bound")
        && args(by) == args(who);
    let may = obj(&[
        ("body", field(act, "body").clone()),
        ("decider", who.clone()),
    ]);
    whole.then_some((node("Optional", may), field(a, "result").int()?))
}

/// The body whose loop counts the players who chose to act, for a later "for each opponent
/// who does"; `None` when no loop of the body has that shape.
fn rewrite_did(ins: &[Value]) -> Option<Vec<Value>> {
    let i = ins.iter().position(|x| kind(x) == Some("ForEachPlayer"))?;
    let [step] = field(field(args(&ins[i]), "body"), "instructions").arr()? else {
        return None;
    };
    let (may, res) = may_act(step)?;
    let [act] = field(field(args(&may), "body"), "instructions").arr()? else {
        return None;
    };
    // A player who chose to make tokens has made them; of any other act the choice is no
    // proof (CR 609.3).
    if kind(field(args(act), "operation")) != Some("CreateTokens") {
        return None;
    }
    if ins.iter().any(|x| has_kind(x, "BindValue")) {
        return None;
    }
    let mut hits = 0usize;
    let after: Vec<Value> = ins[i + 1..]
        .iter()
        .map(|x| replace_did(x, res, &mut hits))
        .collect();
    if hits == 0 || after.iter().any(|x| has_kind(x, "PlayerTook")) {
        return None;
    }
    let more = count_one_more();
    // Wrong lowering (scenario mutant): a player who declines counts too.
    let (inside, beside) = if crate::toggle::on("counts-a-player-who-declined") {
        (vec![act.clone()], vec![more])
    } else {
        (vec![act.clone(), more], vec![])
    };
    let inside = obj(&[("instructions", Value::Arr(inside))]);
    let mut steps = vec![node("Optional", set_field(args(&may), "body", inside)?)];
    steps.extend(beside);
    let steps = obj(&[("instructions", Value::Arr(steps))]);
    let mut out = ins[..i].to_vec();
    out.push(bind(node("Constant", Value::Int(0))));
    out.push(node(
        "ForEachPlayer",
        set_field(args(&ins[i]), "body", steps)?,
    ));
    out.extend(after);
    Some(out)
}

/// `v` with each count of the opponents who moved a card in `res` as the bound number.
fn replace_drew(v: &Value, res: i64, hits: &mut usize) -> Value {
    if kind(v) == Some("CountPlayers") && opponents_who_moved(args(v), res) {
        *hits += 1;
        return node("BoundValue", Value::Int(0));
    }
    match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| (k.clone(), replace_drew(x, res, hits)))
                .collect(),
        ),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| replace_drew(x, res, hits)).collect()),
        _ => v.clone(),
    }
}

/// Whether `v` is your opponents of whose cards the instruction `res` moved more than none.
fn opponents_who_moved(v: &Value, res: i64) -> bool {
    let Some([who, which]) = args(v).arr().filter(|_| kind(v) == Some("Intersection")) else {
        return false;
    };
    let (m, c) = (args(which), args(field(args(which), "condition")));
    let (left, test) = (field(c, "left"), args(field(c, "test")));
    let moved = args(args(left));
    let p = field(moved, "player");
    let none = field(test, "value");
    is_opponents_of_you(who)
        && kind(which) == Some("Matching")
        && kind(field(m, "condition")) == Some("Compare")
        && kind(left) == Some("CountObjects")
        && kind(args(left)) == Some("MovedBy")
        && field(moved, "result").int() == Some(res)
        && field(moved, "phase").str() == Some("After")
        && kind(p) == Some("Bound")
        && args(p) == field(m, "binding")
        && field(test, "comparison").str() == Some("Greater")
        && kind(none) == Some("Constant")
        && args(none).int() == Some(0)
}

/// The body whose draw by each opponent becomes a loop over them that counts each one who drew;
/// `None` when no later instruction counts them. The lane that marks what a step did asks this first
/// (`lanes::m1_thisway`), so the loop's own draw is read like any other.
pub(in crate::lower) fn who_drew(ins: &[Value]) -> Option<Vec<Value>> {
    let [draw, after @ ..] = ins else {
        return None;
    };
    let op = field(args(draw), "operation");
    let res = field(args(draw), "result").int()?;
    let who = field(args(op), "players");
    if kind(op) != Some("Draw")
        || !is_opponents_of_you(who)
        || kind(field(args(op), "amount")) != Some("Constant")
        || after.iter().any(|x| has_kind(x, "BindValue"))
    {
        return None;
    }
    let mut hits = 0usize;
    let after: Vec<Value> = after
        .iter()
        .map(|x| replace_drew(x, res, &mut hits))
        .collect();
    if hits == 0 || after.iter().any(|x| has_kind(x, "MovedBy")) {
        return None;
    }
    let one = node("One", node("Bound", Value::Int(0)));
    let op = node("Draw", set_field(args(op), "players", one)?);
    // A result number no instruction of the release has.
    let own = set_field(args(draw), "result", Value::Int(-1))?;
    let draw = node("Effect", set_field(&own, "operation", op)?);
    let drew = node("Performed", Value::Int(-1));
    let once = node(
        "Minimum",
        Value::Arr(vec![node("Constant", Value::Int(1)), drew]),
    );
    let now = node("BoundValue", Value::Int(0));
    let count = bind(node("Add", Value::Arr(vec![now, once])));
    let body = obj(&[("instructions", Value::Arr(vec![draw, count]))]);
    let each = obj(&[
        ("binding", Value::Int(0)),
        ("players", who.clone()),
        ("starting_with", Value::Null),
        ("in_chosen_direction", Value::Bool(false)),
        ("body", body),
    ]);
    let mut out = vec![
        bind(node("Constant", Value::Int(0))),
        node("ForEachPlayer", each),
    ];
    out.extend(after);
    Some(out)
}

/// Whether a player who chooses to do `steps` always does them, whatever they have: a shuffle
/// of a library (CR 701.24a, 701.24d), or a discard of their hand, an empty one too, with a
/// draw after it.
fn always(steps: &[Value]) -> bool {
    let op = |x: &Value| field(args(x), "operation").clone();
    match steps {
        [.., last] if kind(&op(last)) == Some("Shuffle") => true,
        [first, last] => {
            let first = op(first);
            let whole = field(args(&first), "amount");
            kind(&first) == Some("Discard")
                && kind(whole) == Some("CountObjects")
                && field(field(args(args(whole)), "scope"), "Players")
                    .get("zone")
                    .and_then(Value::str)
                    == Some("Hand")
                && kind(&op(last)) == Some("Draw")
        }
        _ => false,
    }
}

/// `v` with each condition "the looped player did `res`" as "the player was kept".
fn replace_kept(v: &Value, res: i64, hits: &mut usize) -> Value {
    if kind(v) == Some("PlayerTook") && field(args(v), "result").int() == Some(res) {
        *hits += 1;
        return node("KeptPlayer", field(args(v), "player").clone());
    }
    match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| (k.clone(), replace_kept(x, res, hits)))
                .collect(),
        ),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| replace_kept(x, res, hits)).collect()),
        _ => v.clone(),
    }
}

/// The body whose loop keeps the players who chose to act, for a later instruction done by or
/// to them; `None` when no loop of the body has that shape.
fn rewrite_kept(ins: &[Value]) -> Option<Vec<Value>> {
    let i = ins.iter().position(|x| kind(x) == Some("ForEachPlayer"))?;
    let [may] = field(field(args(&ins[i]), "body"), "instructions").arr()? else {
        return None;
    };
    let steps = (kind(may) == Some("Optional"))
        .then(|| field(field(args(may), "body"), "instructions").arr())??;
    let res = field(args(steps.last()?), "result").int()?;
    if !always(steps) || ins[i + 1..].iter().any(|x| has_kind(x, "CountPlayers")) {
        return None;
    }
    let mut hits = 0usize;
    let after: Vec<Value> = ins[i + 1..]
        .iter()
        .map(|x| replace_kept(x, res, &mut hits))
        .collect();
    if hits == 0 {
        return None;
    }
    let keep = node(
        "Effect",
        obj(&[(
            "operation",
            node("KeepPlayer", field(args(may), "decider").clone()),
        )]),
    );
    let body = |v: Vec<Value>| obj(&[("instructions", Value::Arr(v))]);
    let who = field(args(may), "decider").clone();
    // CR 101.4, 608.2d: every player chooses before anyone acts, so what a player discards is
    // not seen by the next one asked.
    let ask = node("Optional", set_field(args(may), "body", body(vec![keep]))?);
    let act = node(
        "If",
        obj(&[
            ("condition", node("KeptPlayer", who)),
            ("then", body(steps.to_vec())),
            ("otherwise", Value::Null),
        ]),
    );
    let mut out = ins[..i].to_vec();
    for x in [ask, act] {
        out.push(node(
            "ForEachPlayer",
            set_field(args(&ins[i]), "body", body(vec![x]))?,
        ));
    }
    out.extend(after);
    Some(out)
}

/// The instructions `ins` of a body whose later step counts, or acts for, the players who did
/// (or could not do) what a loop of the body asked of each, lowered with that number bound or
/// those players kept; `None` for any other body.
pub(in crate::lower) fn body(ins: &[Value]) -> Option<Result<Vec<Effect>, Refusal>> {
    if let Some(r) = super::word::body(ins) {
        return Some(r);
    }
    if let Some(r) = super::willing::body(ins).or_else(|| super::vote::body(ins)) {
        return Some(r);
    }
    let copy = rewrite_pair(ins)
        .or_else(|| rewrite_did(ins))
        .or_else(|| rewrite_kept(ins))?;
    let since = crate::fields::mark();
    let lowered = instructions(&copy);
    // #3536: the reader's count of players is the copy's bound number: the members the
    // rewrite replaced and the lowering read are read.
    if lowered.is_ok() {
        for (old, new) in ins.iter().rev().zip(copy.iter().rev()) {
            crate::fields::read_rewritten(since, old, new);
        }
        // The loop `rewrite_kept` splits in two: its question, too.
        if copy.len() > ins.len()
            && let Some(i) = ins.iter().position(|x| kind(x) == Some("ForEachPlayer"))
        {
            crate::fields::read_rewritten(since, &ins[i], &copy[i]);
        }
    }
    Some(lowered)
}
