//! `gx-front::lower::players::took`: a mandatory per-opponent payment
//! followed by an effect reading the count of opponents who could not pay
//! (CR 101.4, 118.12, 608.2c, 608.2h).
//!
//! Matches `[ForEachPlayer(OpponentsOf(You), b, [PayCost(Bound(b), optional: false, cost) -> r]), E(CountPlayers(Intersection(OpponentsOf(You), Matching(Not(PlayerTook(Bound(b), r))))))]`
//! and rewrites it to initialize a `BindValue(0, 0)` counter, increment it
//! inside the loop when `Not(PaymentChosen(0))`, and substitute `BoundValue(0)`
//! in `E`.
//!
//! "For each opponent who drew a card this way" after each opponent draws is that number too: up by
//! one for each opponent whose draw gave a card, however many it gave (CR 608.2c, 121.2).
//!
//! "Each player who does draws seven cards": a loop asks each player and keeps those who choose
//! to act (`Effect::KeepPlayer`), a second one has the kept ones do it, and the later
//! instruction acts for them too (`crate::lower::players`). It takes the acts a player who says yes always does ([`always`]).
//! "For each opponent who does" is a bound number that goes up by one for each player kept.
//!
//! "The greatest number of cards a player discarded this way" after each player discards their hand
//! is the most cards in one hand before the first discard ([`most_discarded`]).
//!
//! A discard by all, then something done to those who can't: a player who could not discard is kept, and the
//! later instruction acts for those.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use crate::json::Value;
use crate::lower::ability::instructions;
use crate::lower::statics::check_keys;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::effect::Effect;

pub(super) fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

pub(in crate::lower) fn obj(members: &[(&str, Value)]) -> Value {
    Value::Obj(
        members
            .iter()
            .map(|(k, v)| ((*k).into(), v.clone()))
            .collect(),
    )
}

pub(in crate::lower) fn node(k: &str, a: Value) -> Value {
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

pub(in crate::lower) fn has_kind(v: &Value, want: &str) -> bool {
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
pub(in crate::lower) fn bind_as(id: i64, val: Value) -> Value {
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
    let whole = kind(step) == Some("Effect")
        && kind(pay) == Some("PayCost")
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
        && kind(field(c, "test")) == Some("Compare")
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
    if kind(draw) != Some("Effect")
        || kind(op) != Some("Draw")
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

/// The operation of `steps` when they are the draw of one card, which a player may be unable to do (CR 121.3).
fn one_draw(steps: &[Value]) -> Option<Value> {
    let [one] = steps else {
        return None;
    };
    let op = field(args(one), "operation");
    let n = field(args(op), "amount");
    let one = kind(op) == Some("Draw") && (kind(n), args(n).int()) == (Some("Constant"), Some(1));
    one.then(|| op.clone())
}

/// Whether a player who chooses to do `steps` always does them, whatever they have: a shuffle
/// of a library (CR 701.24a, 701.24d), the making of tokens (CR 111.1, 701.16a), or a discard of
/// their hand, an empty one too, with a draw after it.
fn always(steps: &[Value]) -> bool {
    let op = |x: &Value| field(args(x), "operation").clone();
    match steps {
        [.., last] if kind(&op(last)) == Some("Shuffle") => true,
        [one] => {
            let one = op(one);
            kind(&one) == Some("CreateTokens")
                || kind(&one) == Some("Keyword")
                    && field(args(&one), "action").get("Investigate").is_some()
        }
        [first, last] => {
            let (first_op, last_op) = (op(first), op(last));
            if is_own_search_put(first, &first_op, &last_op) {
                return true;
            }
            let whole = field(args(&first_op), "amount");
            kind(&first_op) == Some("Discard")
                && kind(whole) == Some("CountObjects")
                && field(field(args(args(whole)), "scope"), "Players")
                    .get("zone")
                    .and_then(Value::str)
                    == Some("Hand")
                && kind(&last_op) == Some("Draw")
        }
        _ => false,
    }
}

/// Whether `first` searches the bound player's own library (CR 701.19a: always possible) and
/// `last` puts the found card onto the battlefield.
fn is_own_search_put(first: &Value, first_op: &Value, last_op: &Value) -> bool {
    let Some(res) = field(args(first), "result").int() else {
        return false;
    };
    let s = args(first_op);
    let m = args(last_op);
    let (searcher, owner) = (field(s, "searcher"), field(s, "library_owner"));
    kind(first_op) == Some("Search")
        && kind(searcher) == Some("Bound")
        && searcher == owner
        && kind(last_op) == Some("Move")
        && kind(field(m, "objects")) == Some("Selected")
        && args(field(m, "objects")).int() == Some(res)
        && field(m, "destination").get("Battlefield").is_some()
}

/// `v` with each condition "the looped player did `res`" as "the player was kept". A player who
/// shuffles this way ([`always`]) is one who did.
fn replace_kept(v: &Value, res: i64, hits: &mut usize) -> Value {
    let shuffled =
        kind(v) == Some("PlayerState") && field(args(v), "state").str() == Some("ShuffledThisWay");
    if shuffled || kind(v) == Some("PlayerTook") && field(args(v), "result").int() == Some(res) {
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

/// The loop's player `who` is kept.
fn keep(who: &Value) -> Value {
    let op = node("KeepPlayer", who.clone());
    node("Effect", obj(&[("operation", op)]))
}

/// `v` with each condition "the looped player did not do `res`" as "the player was kept", and "did" as the
/// opposite: the kept players are those who couldn't.
fn replace_short(v: &Value, res: i64, hits: &mut usize) -> Value {
    let took =
        |v: &Value| kind(v) == Some("PlayerTook") && field(args(v), "result").int() == Some(res);
    let kept = |v: &Value| node("KeptPlayer", field(args(v), "player").clone());
    if kind(v) == Some("Not") && took(args(v)) {
        *hits += 1;
        return kept(args(v));
    }
    if took(v) {
        *hits += 1;
        return node("Not", kept(v));
    }
    match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| (k.clone(), replace_short(x, res, hits)))
                .collect(),
        ),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| replace_short(x, res, hits)).collect()),
        _ => v.clone(),
    }
}

/// The body whose loop has each player discard a card, for a later instruction done to the ones who
/// can't: each player picks, those who could not are kept, and then all the picks are discarded at once (CR
/// 101.4, 608.2h, 701.9b). A player with no card can't, nor one whom an effect keeps from it (CR 101.2). `None`
/// for any other cost.
fn rewrite_empty(ins: &[Value]) -> Option<Result<Vec<Value>, Refusal>> {
    let i = ins.iter().position(|x| kind(x) == Some("ForEachPlayer"))?;
    let [pay] = field(field(args(&ins[i]), "body"), "instructions").arr()? else {
        return None;
    };
    let (op, res) = (field(args(pay), "operation"), field(args(pay), "result"));
    let [part] = field(field(args(op), "cost"), "parts").arr()? else {
        return None;
    };
    let (cost, who) = (part.get("Discard")?, field(args(op), "player"));
    let one = field(cost, "count");
    if kind(pay) != Some("Effect")
        || kind(op) != Some("PayCost")
        || field(args(op), "optional") != &Value::Bool(false)
        || (kind(one), args(one).int()) != (Some("Constant"), Some(1))
        || kind(field(cost, "filter")) != Some("Any")
        || check_keys(cost, &["count", "filter", "random"]).is_err()
        || ins[i + 1..].iter().any(|x| has_kind(x, "CountPlayers"))
    {
        return None;
    }
    let (did, mut hits) = (res.int()?, 0usize);
    let after: Vec<Value> = ins[i + 1..]
        .iter()
        .map(|x| replace_short(x, did, &mut hits))
        .collect();
    if hits == 0 {
        return None;
    }
    // CR 701.9b: a random card is not one of the player's choice.
    if !matches!(field(cost, "random"), Value::Null | Value::Bool(false)) {
        return Some(Err(shape("each player discards at random")));
    }
    let short = node("Not", node("PaymentChosen", Value::Int(0)));
    let steps = vec![pay.clone(), when(short, keep(who))];
    let steps = obj(&[("instructions", Value::Arr(steps))]);
    let mut out = ins[..i].to_vec();
    out.push(node(
        "ForEachPlayer",
        set_field(args(&ins[i]), "body", steps)?,
    ));
    out.extend(after);
    Some(Ok(out))
}

/// The body whose loop keeps the players who chose to act, for a later instruction done by or
/// to them, one that counts them ("for each opponent who does", a bound number that goes up
/// by one for each), or both; `None` when no loop of the body has that shape. A loop whose players are
/// counted keeps its steps under the question: `gx-compile::routine::players::together` asks every
/// player before one acts (CR 101.4).
fn rewrite_kept(ins: &[Value]) -> Option<Vec<Value>> {
    let i = ins.iter().position(|x| kind(x) == Some("ForEachPlayer"))?;
    let [step] = field(field(args(&ins[i]), "body"), "instructions").arr()? else {
        return None;
    };
    let (may, res) = may_act(step)?;
    let steps = field(field(args(&may), "body"), "instructions").arr()?;
    // CR 118.12: a loop over those who do asks who chose to draw, whatever became of the draw. An operation on
    // "each player who drew a card this way" asks for the card, which the same condition does not say: refused.
    let by_choice = |x: &Value| kind(x) == Some("ForEachPlayer") || !has_kind(x, "PlayerTook");
    let draw = one_draw(steps).filter(|_| ins[i + 1..].iter().all(by_choice));
    if !always(steps) && draw.is_none() {
        return None;
    }
    let (mut counted, mut hits) = (0usize, 0usize);
    let after: Vec<Value> = ins[i + 1..]
        .iter()
        .map(|x| replace_did(x, res, &mut counted))
        .map(|x| replace_kept(&x, res, &mut hits))
        .collect();
    if hits + counted == 0
        || counted > 0 && draw.is_some()
        || after.iter().any(|x| has_kind(x, "CountPlayers"))
        || counted > 0 && ins.iter().any(|x| has_kind(x, "BindValue"))
    {
        return None;
    }
    let body = |v: Vec<Value>| obj(&[("instructions", Value::Arr(v))]);
    let who = field(args(&may), "decider").clone();
    let ask = |yes| Some(node("Optional", set_field(args(&may), "body", body(yes))?));
    let mut out = ins[..i].to_vec();
    if counted > 0 {
        out.push(bind(node("Constant", Value::Int(0))));
    }
    // Those only counted act under the question, those named again are kept and act after it: one
    // body can count them and name them.
    let mut yes = if hits > 0 {
        vec![keep(&who)]
    } else {
        steps.to_vec()
    };
    // Wrong lowering (scenario mutant): a player who declines counts too.
    let all = crate::toggle::on("counts-a-player-who-declined");
    if counted > 0 && !all {
        yes.push(count_one_more());
    }
    // CR 121.3: a player who can't draw can't choose to; one with an empty library can.
    let mut round = vec![match &draw {
        Some(op) => when(node("CanDo", op.clone()), ask(yes)?),
        None => ask(yes)?,
    }];
    if counted > 0 && all {
        round.push(count_one_more());
    }
    let mut rounds = vec![round];
    if hits > 0 {
        let act = obj(&[
            ("condition", node("KeptPlayer", who.clone())),
            ("then", body(steps.to_vec())),
            ("otherwise", Value::Null),
        ]);
        rounds.push(vec![node("If", act)]);
    }
    for x in rounds {
        out.push(node(
            "ForEachPlayer",
            set_field(args(&ins[i]), "body", body(x))?,
        ));
    }
    out.extend(after);
    Some(out)
}

/// The body whose loop has each player pay what they choose to, for a later instruction done to the
/// ones who didn't: they are kept once all have chosen (CR 101.4, 608.2c, 608.2d); `None` when a later
/// instruction names the ones who did.
fn rewrite_declined(ins: &[Value]) -> Option<Vec<Value>> {
    let i = ins.iter().position(|x| kind(x) == Some("ForEachPlayer"))?;
    let [pay] = field(field(args(&ins[i]), "body"), "instructions").arr()? else {
        return None;
    };
    let (op, res) = (field(args(pay), "operation"), field(args(pay), "result"));
    let who = field(args(op), "player");
    if kind(pay) != Some("Effect")
        || kind(op) != Some("PayCost")
        || field(args(op), "optional") != &Value::Bool(true)
        || kind(who) != Some("Bound")
        || args(who) != field(args(&ins[i]), "binding")
    {
        return None;
    }
    let (did, mut hits) = (res.int()?, 0usize);
    let after: Vec<Value> = ins[i + 1..]
        .iter()
        .map(|x| replace_declined(x, did, &mut hits))
        .collect();
    if hits == 0 || after.iter().any(|x| has_kind(x, "PlayerTook")) {
        return None;
    }
    let paid = node("PaymentChosen", res.clone());
    let steps = vec![pay.clone(), when(node("Not", paid), keep(who))];
    let steps = obj(&[("instructions", Value::Arr(steps))]);
    let mut out = ins[..i].to_vec();
    let each = set_field(args(&ins[i]), "body", steps)?;
    out.push(node("ForEachPlayer", each));
    out.extend(after);
    Some(out)
}

/// `v` with each condition "the looped player didn't do `res`" as "the player was kept".
fn replace_declined(v: &Value, res: i64, hits: &mut usize) -> Value {
    let (not, took) = (kind(v) == Some("Not"), args(v));
    if not && kind(took) == Some("PlayerTook") && field(args(took), "result").int() == Some(res) {
        *hits += 1;
        return node("KeptPlayer", field(args(took), "player").clone());
    }
    match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| (k.clone(), replace_declined(x, res, hits)))
                .collect(),
        ),
        Value::Arr(xs) => Value::Arr((xs.iter().map(|x| replace_declined(x, res, hits))).collect()),
        _ => v.clone(),
    }
}

/// The body with "that player is you" and "that player is your opponent" asked of a set with you
/// alone in it (CR 102.2, 109.5, 608.2c); `None` when no "if" of it asks that.
fn rewrite_you(ins: &[Value]) -> Option<Vec<Value>> {
    let mut hits = 0usize;
    let copy: Vec<Value> = ins.iter().map(|x| replace_you(x, &mut hits)).collect();
    (hits > 0).then(|| {
        let you = keep(&obj(&[("kind", Value::Str("AbilityController".into()))]));
        [vec![you], copy].concat()
    })
}

/// `v` with each [`is_you`] in it as "the player was kept".
fn replace_you(v: &Value, hits: &mut usize) -> Value {
    let kept = |who: &Value| node("KeptPlayer", who.clone());
    if let Some(who) = is_you(v) {
        *hits += 1;
        return kept(who);
    }
    if let Some(who) = is_opponent(v) {
        *hits += 1;
        return node("Not", kept(who));
    }
    match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| (k.clone(), replace_you(x, hits)))
                .collect(),
        ),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| replace_you(x, hits)).collect()),
        _ => v.clone(),
    }
}

/// The player `v` asks to be you: some player is both of two named ones, and one of them is you.
pub(in crate::lower) fn is_you(v: &Value) -> Option<&Value> {
    let (left, test) = (field(args(v), "left"), field(args(v), "test"));
    let (both, none) = (args(left), field(args(test), "value"));
    let some = kind(v) == Some("Compare")
        && kind(left) == Some("CountPlayers")
        && kind(test) == Some("Compare")
        && field(args(test), "comparison").str() == Some("Greater")
        && kind(none) == Some("Constant")
        && args(none).int() == Some(0);
    let [a, b] = args(both)
        .arr()
        .filter(|_| some && kind(both) == Some("Intersection"))?
    else {
        return None;
    };
    let one = |v| (kind(v) == Some("One")).then(|| args(v));
    let you = |v| kind(v) == Some("AbilityController");
    match (one(a)?, one(b)?) {
        (y, who) | (who, y) if you(y) && !you(who) => Some(who),
        _ => None,
    }
}

/// The one player `v` asks to be an opponent of yours.
fn is_opponent(v: &Value) -> Option<&Value> {
    let who = field(args(v), "player");
    (kind(v) == Some("PlayerIn")
        && kind(who).is_some_and(|k| k != "Bound")
        && is_opponents_of_you(field(args(v), "players")))
    .then_some(who)
}

/// Hands discarded, then as many cards drawn by each as the player who discarded the most did:
/// what a player discards is the hand they had (CR 701.9a), so the number is the most cards in one hand, found before the first of them discards (CR 608.2h).
fn most_discarded(ins: &[Value]) -> Option<Vec<Value>> {
    fn most(v: &Value) -> bool {
        kind(v) == Some("Game") && args(v).str() == Some("MostDiscardedThisWay")
    }
    fn holds(v: &Value) -> bool {
        most(v)
            || match v {
                Value::Obj(m) => m.iter().any(|(_, x)| holds(x)),
                Value::Arr(xs) => xs.iter().any(holds),
                _ => false,
            }
    }
    fn read(v: &Value) -> Value {
        match v {
            _ if most(v) => node("BoundValue", Value::Int(0)),
            Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), read(x))).collect()),
            Value::Arr(xs) => Value::Arr(xs.iter().map(read).collect()),
            _ => v.clone(),
        }
    }
    let [each, after @ ..] = ins else {
        return None;
    };
    let every = kind(field(args(each), "players")) == Some("All")
        || field(args(each), "players").str() == Some("All");
    let [act] = field(field(args(each), "body"), "instructions").arr()? else {
        return None;
    };
    if kind(each) != Some("ForEachPlayer")
        || !every
        || !after.iter().any(holds)
        || ins.iter().any(|x| has_kind(x, "BindValue"))
        || !discards_hand(field(args(act), "operation"), field(args(each), "binding"))
    {
        return None;
    }
    let hands = obj(&[
        ("aggregation", Value::Str("Maximum".into())),
        ("players", field(args(each), "players").clone()),
        ("number", Value::Str("CardsInHand".into())),
    ]);
    let mut out = vec![bind(node("AmongPlayers", hands)), each.clone()];
    // Wrong lowering (scenario mutant): the hands are counted once they are empty.
    if crate::toggle::on("counts-the-hands-after-the-discards") {
        out.reverse();
    }
    out.extend(after.iter().map(read));
    Some(out)
}

/// Whether `op` is the discard by the loop's player `b` of as many cards as they have in hand.
fn discards_hand(op: &Value, b: &Value) -> bool {
    let theirs = |v: &Value| {
        kind(v) == Some("One") && kind(args(v)) == Some("Bound") && {
            args(args(v)).int().unwrap_or(0) == b.int().unwrap_or(0)
        }
    };
    let hand = args(field(args(op), "amount"));
    let scope = field(field(args(hand), "scope"), "Players");
    kind(op) == Some("Discard")
        && theirs(field(args(op), "players"))
        && kind(field(args(op), "amount")) == Some("CountObjects")
        && kind(hand) == Some("Zone")
        && field(args(hand), "kind").str() == Some("Card")
        && (field(args(hand), "filter").str() == Some("Any")
            || kind(field(args(hand), "filter")) == Some("Any"))
        && field(scope, "zone").str() == Some("Hand")
        && theirs(field(scope, "players"))
        && args(op).obj().is_some_and(|m| {
            // How the cards are picked makes no difference to a whole hand.
            (m.iter())
                .all(|(k, v)| matches!(k.as_str(), "amount" | "players" | "random") || v.is_null())
        })
}

/// The body whose loop has each player flip an uncalled coin, followed by an instruction acting on
/// each player whose coin came up heads or tails (CR 705.1, 705.2, 101.4): each player who gets
/// that outcome is kept in the flip loop, and the later instruction reads `KeptPlayer`.
fn rewrite_flips(ins: &[Value]) -> Option<Vec<Value>> {
    let i = ins.iter().position(|x| kind(x) == Some("ForEachPlayer"))?;
    let fe = args(&ins[i]);
    let [step] = field(field(fe, "body"), "instructions").arr()? else {
        return None;
    };
    let op = field(args(step), "operation");
    let who = field(args(op), "player");
    if kind(step) != Some("Effect")
        || kind(op) != Some("FlipCoin")
        || field(args(op), "protocol").str() != Some("Uncalled")
        || kind(who) != Some("Bound")
        || args(who) != field(fe, "binding")
    {
        return None;
    }
    let outcome = first_coin_outcome(&ins[i + 1..])?;
    let mut hits = 0usize;
    let after: Vec<Value> = ins[i + 1..]
        .iter()
        .map(|x| replace_coin(x, &outcome, &mut hits))
        .collect();
    if hits == 0 {
        return None;
    }
    let flip = node("Effect", set_field(args(step), "result", Value::Int(0))?);
    let cond = node(
        "CoinFlip",
        obj(&[("outcome", Value::Str(outcome)), ("result", Value::Int(0))]),
    );
    let kept = if crate::toggle::on("matching-players-ignored") {
        keep(who)
    } else {
        when(cond, keep(who))
    };
    let steps = obj(&[("instructions", Value::Arr(vec![flip, kept]))]);
    let mut out = ins[..i].to_vec();
    out.push(node("ForEachPlayer", set_field(fe, "body", steps)?));
    out.extend(after);
    Some(out)
}

fn first_coin_outcome(ins: &[Value]) -> Option<String> {
    fn find(v: &Value) -> Option<String> {
        if kind(v) == Some("CoinCameUp") {
            let o = field(args(v), "outcome").str()?;
            return matches!(o, "Heads" | "Tails").then(|| o.to_owned());
        }
        match v {
            Value::Obj(m) => m.iter().find_map(|(_, x)| find(x)),
            Value::Arr(xs) => xs.iter().find_map(find),
            _ => None,
        }
    }
    ins.iter().find_map(find)
}

fn replace_coin(v: &Value, want: &str, hits: &mut usize) -> Value {
    if kind(v) == Some("CoinCameUp")
        && let Some(o) = field(args(v), "outcome").str()
        && matches!(o, "Heads" | "Tails")
    {
        *hits += 1;
        let kept = node("KeptPlayer", field(args(v), "player").clone());
        return if o == want { kept } else { node("Not", kept) };
    }
    match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| (k.clone(), replace_coin(x, want, hits)))
                .collect(),
        ),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| replace_coin(x, want, hits)).collect()),
        _ => v.clone(),
    }
}

/// The body whose loop lets each player choose a creature they control to put counters on,
/// keeping those who do for a later instruction (CR 101.4, 608.2d). `gx-compile::routine::players::gather`
/// collects all picks in APNAP order, keeps each player who picked, and places all counters simultaneously.
fn rewrite_put_counters(ins: &[Value]) -> Option<Vec<Value>> {
    let i = ins.iter().position(|x| kind(x) == Some("ForEachPlayer"))?;
    let fe = args(&ins[i]);
    let [step] = field(field(fe, "body"), "instructions").arr()? else {
        return None;
    };
    let (may, res) = may_act(step)?;
    let [put] = field(field(args(&may), "body"), "instructions").arr()? else {
        return None;
    };
    let op = field(args(put), "operation");
    let [p] = (kind(op) == Some("PutCounters"))
        .then(|| field(args(op), "placements").arr())
        .flatten()?
    else {
        return None;
    };
    let who = field(args(&may), "decider");
    let sel = field(p, "selection");
    if kind(who) != Some("Bound")
        || args(who) != field(fe, "binding")
        || field(sel, "player") != who
        || ins[i + 1..].iter().any(|x| has_kind(x, "CountPlayers"))
    {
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
    let steps = obj(&[("instructions", Value::Arr(vec![put.clone(), keep(who)]))]);
    let ask = node("Optional", set_field(args(&may), "body", steps)?);
    let body = obj(&[("instructions", Value::Arr(vec![ask]))]);
    let mut out = ins[..i].to_vec();
    out.push(node("ForEachPlayer", set_field(fe, "body", body)?));
    out.extend(after);
    Some(out)
}

/// In a batch attack trigger over players (`per: Whole`), `PlayerIn(Bound(b), Scoped)` names the
/// players attacked by the batch's attackers (CR 508.1b, 508.5): keep each attacker's defending
/// player once at the start of the body, then read `KeptPlayer(Bound(b))`.
fn rewrite_scoped_attacked(ins: &[Value]) -> Option<Vec<Value>> {
    if !crate::lower::evsubj::batch_attack_players() {
        return None;
    }
    fn replace(v: &Value, hits: &mut usize) -> Value {
        if kind(v) == Some("PlayerIn")
            && kind(field(args(v), "players")) == Some("Scoped")
            && kind(field(args(v), "player")) == Some("Bound")
        {
            *hits += 1;
            return node("KeptPlayer", field(args(v), "player").clone());
        }
        match v {
            Value::Obj(m) => Value::Obj(
                m.iter()
                    .map(|(k, x)| (k.clone(), replace(x, hits)))
                    .collect(),
            ),
            Value::Arr(xs) => Value::Arr(xs.iter().map(|x| replace(x, hits)).collect()),
            _ => v.clone(),
        }
    }
    let mut hits = 0usize;
    let body: Vec<Value> = ins.iter().map(|x| replace(x, &mut hits)).collect();
    if hits == 0 {
        return None;
    }
    let def = node(
        "DefendingPlayerOf",
        obj(&[("kind", Value::Str("EventSubject".into()))]),
    );
    let mut out = vec![keep(&def)];
    out.extend(body);
    Some(out)
}

/// The instructions `ins` of a body whose later step counts, or acts for, the players who did
/// (or could not do) what a loop of the body asked of each, lowered with that number bound or
/// those players kept; `None` for any other body.
pub(in crate::lower) fn body(ins: &[Value]) -> Option<Result<Vec<Effect>, Refusal>> {
    if let Some(r) = super::word::body(ins) {
        return Some(r);
    }
    if let Some(r) = super::willing::body(ins) {
        return Some(r);
    }
    let copy = match (rewrite_pair(ins).or_else(|| rewrite_kept(ins)))
        .or_else(|| most_discarded(ins))
        .or_else(|| rewrite_flips(ins))
        .or_else(|| rewrite_put_counters(ins))
        .or_else(|| rewrite_scoped_attacked(ins))
    {
        Some(copy) => copy,
        None => match rewrite_empty(ins) {
            Some(Ok(copy)) => copy,
            Some(Err(no)) => return Some(Err(no)),
            None => rewrite_declined(ins).or_else(|| rewrite_you(ins))?,
        },
    };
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
            && let [Some(old), Some(new)] =
                [ins, &copy].map(|v| v.iter().find(|x| kind(x) == Some("ForEachPlayer")))
        {
            crate::fields::read_rewritten(since, old, new);
        }
    }
    Some(lowered)
}
