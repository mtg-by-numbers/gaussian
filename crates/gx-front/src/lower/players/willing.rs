//! `gx-front::lower::players::willing`: "any player may [pay or do something]; if a player does /
//! if no one does, [effect]" and "[effect] unless any player pays [cost]" (CR 101.4, 118.12,
//! 118.12a, 608.2d).
//!
//! `BatchOptionalPayments` offers the payment once to each of its players: all choose in turn
//! order, one who accepts does not end the asking, and then what they chose happens at once
//! (CR 101.4). The three forms, by what is paid:
//!
//! | Paid | Read as |
//! |---|---|
//! | one permanent sacrificed | "each of them may sacrifice one", which all do at once; `PaymentChosen` is "more than none was sacrificed" ([`together`]) |
//! | damage the source deals to the payer | a loop that keeps who accepts and binds a number to 1, then a loop in which the kept are dealt it at once |
//! | mana, or life | a loop in which each may pay, and if they do the number is 1: nothing a later payer can see or a trigger can count tells it from one step |
//!
//! In the last two the number is 0 before the loop and `PaymentChosen` is "it is more than 0". Any
//! other payment, a body with a second one or that reads what it moved, an offer made several
//! times and one with a price for declining keep the refusal by name.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::took::{bind_as, field, has_kind, may_act, node, obj, set_field, when};
use crate::fields::{Mark, read_rewritten};
use crate::json::Value;
use crate::lower::{Refusal, args, kind};
use gx_ir::effect::Effect;

/// The release's word for a payment that several players may each make.
const OFFER: &str = "BatchOptionalPayments";

fn steps(v: Vec<Value>) -> Value {
    obj(&[("instructions", Value::Arr(v))])
}

/// The arguments of the offer `x` when each player gets it once and declining it has no price,
/// with the payment's result id.
fn asked(x: &Value) -> Option<(&Value, i64)> {
    let op = field(args(x), "operation");
    (kind(x) == Some("Effect") && kind(op) == Some(OFFER)).then_some(())?;
    let (a, times) = (args(op), field(args(op), "opportunities"));
    let once = kind(times) == Some("Constant") && args(times).int() == Some(1);
    (once && field(a, "declined") == &Value::Null).then_some(())?;
    let r = field(args(x), "result").int()?;
    u8::try_from(r).is_ok().then_some((a, r))
}

/// Whether the number `v` is more than 0.
fn more_than_none(v: Value) -> Value {
    let more = [
        ("comparison", Value::Str("Greater".into())),
        ("value", node("Constant", Value::Int(0))),
    ];
    let test = node("Compare", obj(&more));
    node("Compare", obj(&[("left", v), ("test", test)]))
}

/// Whether someone has paid the payment `r`.
fn paid(r: i64) -> Value {
    more_than_none(node("BoundValue", Value::Int(r)))
}

/// `body` for each player the offer with the arguments `a` is made to.
fn each(a: &Value, body: Vec<Value>) -> Value {
    let loop_ = [
        ("binding", field(a, "binding").clone()),
        ("players", field(a, "players").clone()),
        ("starting_with", Value::Null),
        ("in_chosen_direction", Value::Bool(false)),
        ("body", steps(body)),
    ];
    node("ForEachPlayer", obj(&loop_))
}

/// The one part of the price of the offer with the arguments `a`, when it is of the kind `k`.
fn part<'a>(a: &'a Value, k: &str) -> Option<&'a Value> {
    match field(field(a, "cost"), "parts").arr()? {
        [p] => p.get(k),
        _ => None,
    }
}

/// The payment `x` as the steps it stands for.
fn ask(x: &Value) -> Option<Vec<Value>> {
    let (a, r) = asked(x)?;
    let me = node("Bound", field(a, "binding").clone());
    let pay = [
        ("cost", field(a, "cost").clone()),
        ("optional", Value::Bool(true)),
        ("player", me.clone()),
    ];
    let one = [
        ("operation", node("PayCost", obj(&pay))),
        ("result", Value::Int(r)),
    ];
    let one = node("Effect", obj(&one));
    let yes = bind_as(r, node("Constant", Value::Int(1)));
    let mut out = vec![bind_as(r, node("Constant", Value::Int(0)))];
    if let Some((may, _)) = may_act(&one) {
        let act = field(field(args(&may), "body"), "instructions").arr()?;
        let hurts = |x: &Value| kind(field(args(x), "operation")) == Some("DealDamage");
        act.iter().all(hurts).then_some(())?;
        let keep = node(
            "Effect",
            obj(&[("operation", node("KeepPlayer", me.clone()))]),
        );
        out.push(each(a, vec![optional(&me, vec![keep, yes])]));
        let kept = when(node("KeptPlayer", me), Value::Null);
        let kept = set_field(args(&kept), "then", steps(act.to_vec()))?;
        out.push(each(a, vec![node("If", kept)]));
        return Some(out);
    }
    let parts = field(field(a, "cost"), "parts").arr()?;
    // Wrong lowering (scenario mutant): each gives up a permanent as they accept.
    let wrong = crate::toggle::on("pays-before-the-next-is-asked");
    let quiet = |p: &Value| {
        ["Mana", "Life"].iter().any(|k| p.get(k).is_some())
            || (wrong && p.get("Sacrifice").is_some())
    };
    (parts.len() == 1 && parts.iter().all(quiet)).then_some(())?;
    let body = vec![one, when(node("PaymentChosen", Value::Int(r)), yes)];
    // Wrong lowering (scenario mutant): the first player who accepts ends the asking.
    let body = if crate::toggle::on("stops-asking-after-a-player-paid") {
        let gate = when(node("Not", paid(r)), Value::Null);
        vec![node("If", set_field(args(&gate), "then", steps(body))?)]
    } else {
        body
    };
    out.push(each(a, body));
    Some(out)
}

/// "`who` may do `act`".
fn optional(who: &Value, act: Vec<Value>) -> Value {
    node(
        "Optional",
        obj(&[("body", steps(act)), ("decider", who.clone())]),
    )
}

/// The body whose offer is one sacrificed permanent, as "each of them may sacrifice one"; `None`
/// for any other body. The lane that marks what a step did asks this first (`lanes::m1_thisway`),
/// so the sacrifice is read like any other.
pub(in crate::lower) fn together(ins: &[Value]) -> Option<Vec<Value>> {
    let wrong = crate::toggle::on("pays-before-the-next-is-asked");
    if wrong || ins.iter().map(payments).sum::<usize>() != 1 {
        return None;
    }
    let i = ins.iter().position(|x| asked(x).is_some())?;
    let (a, r) = asked(&ins[i])?;
    let given = part(a, "Sacrifice")?;
    let n = field(field(given, "choose"), "Exactly");
    (kind(n) == Some("Constant") && args(n).int() == Some(1)).then_some(())?;
    if ins[i + 1..].iter().any(|x| reads(x, r)) {
        return None;
    }
    let me = node("Bound", field(a, "binding").clone());
    let give = [
        // Who can give up none is not asked, as after any "may sacrifice" (CR 118.3).
        ("choose", obj(&[("AsManyAsCan", n.clone())])),
        ("objects", field(given, "objects").clone()),
        ("players", node("One", me.clone())),
    ];
    let give = [
        ("operation", node("Sacrifice", obj(&give))),
        ("result", Value::Int(r)),
    ];
    let gone = obj(&[
        ("phase", Value::Str("Before".into())),
        ("result", Value::Int(r)),
    ]);
    let gone = node("CountObjects", node("Transition", gone));
    let mut out = ins[..i].to_vec();
    out.push(each(
        a,
        vec![optional(&me, vec![node("Effect", obj(&give))])],
    ));
    out.extend(
        ins[i + 1..]
            .iter()
            .map(|x| tested(x, r, &more_than_none(gone.clone()))),
    );
    Some(out)
}

/// Whether `v` is an offer paid with a sacrifice, which [`together`] reads.
pub(in crate::lower) fn gives(v: &Value) -> bool {
    kind(v) == Some(OFFER) && part(args(v), "Sacrifice").is_some()
}

/// Credits the offer of `ins` that [`together`] rewrote into the same step of `copy`.
pub(in crate::lower) fn credit_given(since: Mark, ins: &[Value], copy: &[Value]) {
    for (x, y) in ins.iter().zip(copy) {
        let Some((a, _)) = asked(x).filter(|_| kind(y) == Some("ForEachPlayer")) else {
            continue;
        };
        read_rewritten(since, a, args(y));
        let give = within(y, "body")
            .first()
            .and_then(|o| within(o, "body").first());
        if let (Some(given), Some(give)) = (part(a, "Sacrifice"), give) {
            read_rewritten(since, given, args(field(args(give), "operation")));
        }
    }
}

/// `v` with each test of the payment `r` as `yes`.
fn tested(v: &Value, r: i64, yes: &Value) -> Value {
    match v {
        _ if kind(v) == Some("PaymentChosen") && args(v).int() == Some(r) => yes.clone(),
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| (k.clone(), tested(x, r, yes)))
                .collect(),
        ),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| tested(x, r, yes)).collect()),
        _ => v.clone(),
    }
}

/// Whether `v` reads what the instruction `r` did, in any way but [`tested`]'s.
fn reads(v: &Value, r: i64) -> bool {
    match v {
        Value::Obj(m) => m
            .iter()
            .any(|(k, x)| (k == "result" && x.int() == Some(r)) || reads(x, r)),
        Value::Arr(xs) => xs.iter().any(|x| reads(x, r)),
        _ => false,
    }
}

/// How many payments `v` makes.
fn payments(v: &Value) -> usize {
    let here = usize::from(matches!(kind(v), Some("PayCost" | OFFER)));
    here + match v {
        Value::Obj(m) => m.iter().map(|(_, x)| payments(x)).sum(),
        Value::Arr(xs) => xs.iter().map(payments).sum(),
        _ => 0,
    }
}

/// `ins` with its payment, here or in the `then` of a condition, asked of each player in turn.
fn rewrite(ins: &[Value]) -> Option<Vec<Value>> {
    let i = ins.iter().position(|x| has_kind(x, OFFER))?;
    let mut out = ins[..i].to_vec();
    if kind(&ins[i]) == Some("If") {
        let a = args(&ins[i]);
        let then = rewrite(field(field(a, "then"), "instructions").arr()?)?;
        out.push(node("If", set_field(a, "then", steps(then))?));
        out.extend_from_slice(&ins[i + 1..]);
        return Some(out);
    }
    let r = asked(&ins[i])?.1;
    if ins[i + 1..].iter().any(|x| reads(x, r)) {
        return None;
    }
    out.extend(ask(&ins[i])?);
    out.extend(ins[i + 1..].iter().map(|x| tested(x, r, &paid(r))));
    Some(out)
}

/// The instructions of the member `k` of `v`'s arguments.
fn within<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    let list = field(field(args(v), k), "instructions");
    list.arr().unwrap_or(&[])
}

/// Credits the members of `ins` whose counterparts in its rewrite `copy` were read.
fn credit(since: Mark, ins: &[Value], copy: &[Value]) {
    let mut rest = copy;
    for x in ins {
        let n = ask(x).map_or(1, |v| v.len());
        let Some((new, after)) = rest.split_at_checked(n) else {
            return;
        };
        rest = after;
        if let Some((a, _)) = asked(x) {
            for one in &new[1..] {
                read_rewritten(since, a, args(one));
                for y in within(one, "body") {
                    read_rewritten(since, x, y);
                }
            }
            if let Some(act) = part(a, "PlayerAction") {
                // `may_act` took the action only when its player is the payer.
                let _ = args(field(act, "player")).int();
                let did = field(field(act, "body"), "instructions").arr();
                let then = new.last().and_then(|l| within(l, "body").first());
                let then = then.map_or(&[][..], |k| within(k, "then"));
                let pairs = did.unwrap_or(&[]).iter().zip(then);
                pairs.for_each(|(a, b)| read_rewritten(since, a, b));
            }
        } else {
            read_rewritten(since, x, &new[0]);
            if kind(x) == Some("If") && has_kind(x, OFFER) {
                credit(since, within(x, "then"), within(&new[0], "then"));
            }
        }
    }
}

/// The instructions `ins` of a body with one payment any of several players may make, lowered;
/// `None` for any other body.
pub(super) fn body(ins: &[Value]) -> Option<Result<Vec<Effect>, Refusal>> {
    if ins.iter().map(payments).sum::<usize>() != 1 || ins.iter().any(|x| has_kind(x, "BindValue"))
    {
        return None;
    }
    let copy = rewrite(ins)?;
    let since = crate::fields::mark();
    let lowered = crate::lower::ability::instructions(&copy);
    if lowered.is_ok() {
        credit(since, ins, &copy);
    }
    Some(lowered)
}
