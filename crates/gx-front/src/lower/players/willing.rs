//! `gx-front::lower::players::willing`: "any player may [pay or do something]; if a player does /
//! if no one does, [effect]" and "[effect] unless any player pays [cost]" (CR 101.4, 118.12,
//! 118.12a, 608.2d).
//!
//! `BatchOptionalPayments` offers the payment once to each of its players: all choose in turn
//! order, one who accepts does not end the asking, and then what they chose happens at once
//! (CR 101.4). The forms, by what is paid:
//!
//! | Paid | Read as |
//! |---|---|
//! | permanents sacrificed, cards discarded, cards of the payer's graveyard moved, or a permanent of theirs tapped | an offer to those who have so many to give up, done by all at once; `PaymentChosen` asks whether any went ([`together`]) |
//! | damage the source deals to the payer | a loop that keeps who accepts and binds a number to 1, then a loop in which the kept are dealt it at once |
//! | something the ability's controller does | a loop that binds the number to 1 when a player accepts, then that action, once |
//! | mana, a spell's mana cost, or life | a loop in which each may pay, and if they do the number is 1: nothing a later payer can see or a trigger can count tells it from one step |
//!
//! In the last three the number is 0 before the loop and `PaymentChosen` is "it is more than 0". Any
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

/// The steps the offer with the arguments `a` lets the ability's controller do.
fn yours(a: &Value) -> Option<&[Value]> {
    let act = part(a, "PlayerAction")?;
    (kind(field(act, "player")) == Some("AbilityController")).then_some(())?;
    field(field(act, "body"), "instructions").arr()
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
    // What they let the ability's controller do is done once, after all have chosen (CR 101.4).
    if let Some(act) = yours(a) {
        let asking = each(a, vec![optional(&me, vec![yes])]);
        // CR 608.2d: nobody may choose that a card is moved when there is none.
        // Wrong lowering (scenario mutant): they are asked all the same.
        let moved = match act {
            [one] if !crate::toggle::on("offer-of-nothing-asked") => moved_by(one),
            _ => None,
        };
        out.push(match moved {
            Some(set) => {
                let some = more_than_none(node("CountObjects", set.clone()));
                let gate = when(some, Value::Null);
                node("If", set_field(args(&gate), "then", steps(vec![asking]))?)
            }
            None => asking,
        });
        let gate = when(paid(r), Value::Null);
        out.push(node(
            "If",
            set_field(args(&gate), "then", steps(act.to_vec()))?,
        ));
        return Some(out);
    }
    let parts = field(field(a, "cost"), "parts").arr()?;
    // Wrong lowering (scenario mutant): each gives up a permanent as they accept.
    let wrong = crate::toggle::on("pays-before-the-next-is-asked");
    let quiet = |p: &Value| {
        ["Mana", "Life", "ManaCostOf"]
            .iter()
            .any(|k| p.get(k).is_some())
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

/// What the step `x` moves, when that is all it does.
fn moved_by(x: &Value) -> Option<&Value> {
    let op = field(args(x), "operation");
    (kind(x) == Some("Effect") && kind(op) == Some("Move")).then(|| field(args(op), "objects"))
}

/// "`who` may do `act`".
fn optional(who: &Value, act: Vec<Value>) -> Value {
    node(
        "Optional",
        obj(&[("body", steps(act)), ("decider", who.clone())]),
    )
}

/// What a player who accepts an offer gives up: the test that they can, when it takes more than one object (one
/// pick list with none in it says the other), the steps that do it, and what those copy from the payment.
struct Given {
    can: Option<Value>,
    acts: Vec<Value>,
}

/// The number of a `{"Exactly": n}` or of a plain count, 1 or more.
fn number(v: &Value) -> Option<i64> {
    let n = v.get("Exactly").unwrap_or(v);
    (kind(n) == Some("Constant"))
        .then(|| args(n).int())?
        .filter(|n| *n > 0)
}

/// An `Effect` step of the operation `k`.
fn step(k: &str, members: &[(&str, Value)], result: i64) -> Value {
    let v = [
        ("operation", node(k, obj(members))),
        ("result", Value::Int(result)),
    ];
    node("Effect", obj(&v))
}

/// The cards of the zone `zone` of the player `me`.
fn cards_of(me: &Value, zone: &str) -> Value {
    let whose = [
        ("players", node("One", me.clone())),
        ("zone", Value::Str(zone.into())),
    ];
    let cards = [
        ("filter", node("Any", Value::Null)),
        ("kind", Value::Str("Card".into())),
        ("scope", obj(&[("Players", obj(&whose))])),
    ];
    node("Zone", obj(&cards))
}

/// Whether `set` is every card of the graveyard of the player `me`.
fn own_yard(set: &Value, me: &Value) -> bool {
    let (z, whose) = (args(set), field(field(args(set), "scope"), "Players"));
    let who = field(whose, "players");
    kind(set) == Some("Zone")
        && field(z, "kind").str() == Some("Card")
        && kind(field(z, "filter")) == Some("Any")
        && field(whose, "zone").str() == Some("Graveyard")
        && kind(who) == Some("One")
        && kind(args(who)) == kind(me)
        && args(args(who)) == args(me)
}

/// The offer with the arguments `a` and the payment's result `r`, paid with permanents the payer sacrifices, cards
/// they discard, or cards of their own graveyard they move (CR 701.21a, 701.9a, 406.1).
fn given(a: &Value, r: i64) -> Option<Given> {
    let me = node("Bound", field(a, "binding").clone());
    let who = node("One", me.clone());
    // Who can give up none is not asked, as after any "may sacrifice" (CR 118.3).
    let most = |n: i64| obj(&[("AsManyAsCan", node("Constant", Value::Int(n)))]);
    let (n, from, acts) = if let Some(p) = part(a, "Sacrifice") {
        let (n, set) = (number(field(p, "choose"))?, field(p, "objects"));
        let mine = [
            args(set).get("filter")?.clone(),
            node("ControlledBy", who.clone()),
        ];
        let mine = node("AllOf", Value::Arr(mine.to_vec()));
        let own = node(kind(set)?, set_field(args(set), "filter", mine)?);
        let give = [
            ("choose", most(n)),
            ("objects", set.clone()),
            ("players", who),
        ];
        (n, own, vec![step("Sacrifice", &give, r)])
    } else if let Some(p) = part(a, "Discard") {
        (kind(field(p, "filter")) == Some("Any")).then_some(())?;
        // CR 701.9b: a random card is not one of the player's choice.
        matches!(field(p, "random"), Value::Null | Value::Bool(false)).then_some(())?;
        let n = number(field(p, "count"))?;
        let give = [
            ("amount", node("Constant", Value::Int(n))),
            ("players", who),
        ];
        (n, cards_of(&me, "Hand"), vec![step("Discard", &give, r)])
    } else if let Some((pick, by)) = taps(a) {
        let set = field(pick, "objects");
        let picked = r + PICKED;
        let go = [
            ("objects", node("Selected", Value::Int(picked))),
            ("tapped", Value::Bool(true)),
            (TAPPED, Value::Bool(true)),
        ];
        let acts = vec![
            step("ChooseObjects", &chosen(by, set, most(1)), picked),
            step("SetTapped", &go, r),
        ];
        (
            number(field(pick, "choose")).filter(|n| *n == 1)?,
            set.clone(),
            acts,
        )
    } else {
        let p = part(a, "Move")?;
        let [pick] = field(p, "selections").arr()? else {
            return None;
        };
        let (n, set) = (number(field(pick, "choose"))?, field(pick, "objects"));
        own_yard(set, &me).then_some(())?;
        // The pick has a number of its own beside the payment's.
        let picked = r + PICKED;
        let go = [
            ("destination", field(p, "destination").clone()),
            ("objects", node("Selected", Value::Int(picked))),
            ("qualifiers", Value::Arr(Vec::new())),
        ];
        let acts = vec![
            step("ChooseObjects", &chosen(&me, set, most(n)), picked),
            step("Move", &go, r),
        ];
        (n, set.clone(), acts)
    };
    // Wrong lowering (scenario mutant, CR 118.3): a player who can't is asked too.
    let all = crate::toggle::on("offer-asked-of-who-cannot");
    let can = (n > 1 && !all).then(|| {
        let more = [
            ("comparison", Value::Str("GreaterOrEqual".into())),
            ("value", node("Constant", Value::Int(n))),
        ];
        let test = node("Compare", obj(&more));
        node(
            "Compare",
            obj(&[("left", node("CountObjects", from)), ("test", test)]),
        )
    });
    Some(Given { can, acts })
}

/// The choice by `me` of `count` objects of `set`.
fn chosen(me: &Value, set: &Value, count: Value) -> [(&'static str, Value); 4] {
    [
        ("constraints", Value::Arr(Vec::new())),
        ("count", count),
        ("objects", set.clone()),
        ("player", me.clone()),
    ]
}

/// The one pick of an untapped permanent of the payer's that the offer with the arguments `a` has them tap, and
/// the payer as the set says who controls it (CR 701.26a).
fn taps(a: &Value) -> Option<(&Value, &Value)> {
    let p = part(a, "ChangeTapState")?;
    let [pick] = field(p, "selections").arr()? else {
        return None;
    };
    let set = field(pick, "objects");
    let tests = args(field(args(set), "filter")).arr()?;
    let payer = |t: &&Value| {
        let who = args(args(t));
        kind(t) == Some("ControlledBy")
            && kind(args(t)) == Some("One")
            && kind(who) == Some("Bound")
            && args(who) == field(a, "binding")
    };
    let me = args(args(tests.iter().find(payer)?));
    let untapped = |t: &Value| kind(t) == Some("Not") && kind(args(t)) == Some("Tapped");
    let tap = field(p, "tapped") == &Value::Bool(true) && field(p, "symbol") == &Value::Bool(false);
    (kind(set) == Some("Zone") && tests.iter().any(untapped) && tap).then_some((pick, me))
}

/// The number of a pick of [`given`], above any an ability's own steps have.
const PICKED: i64 = 100;

/// The body whose offer is paid with objects of the payer's ([`given`]), as "each of them may give up so many";
/// `None` for any other body. The lane that marks what a step did asks this first (`lanes::m1_thisway`), so the
/// step is read like any other.
pub(in crate::lower) fn together(ins: &[Value]) -> Option<Vec<Value>> {
    let wrong = crate::toggle::on("pays-before-the-next-is-asked");
    if wrong || ins.iter().map(payments).sum::<usize>() != 1 {
        return None;
    }
    let i = ins.iter().position(|x| asked(x).is_some())?;
    let (a, r) = asked(&ins[i])?;
    if yours(a).is_some() {
        return rewrite(ins);
    }
    let Given { can, acts } = given(a, r)?;
    if ins[i + 1..].iter().any(|x| reads(x, r)) {
        return None;
    }
    let me = node("Bound", field(a, "binding").clone());
    let gone = obj(&[
        ("phase", Value::Str("Before".into())),
        ("result", Value::Int(r)),
    ]);
    let gone = node("CountObjects", node("Transition", gone));
    let may = optional(&me, acts);
    let may = match can {
        Some(can) => {
            let gate = when(can, Value::Null);
            node("If", set_field(args(&gate), "then", steps(vec![may]))?)
        }
        None => may,
    };
    let mut out = ins[..i].to_vec();
    out.push(each(a, vec![may]));
    out.extend(
        ins[i + 1..]
            .iter()
            .map(|x| tested(x, r, &more_than_none(gone.clone()))),
    );
    Some(out)
}

/// The member of a `SetTapped` that says an offer has each payer tap what they picked: all of it was untapped as
/// it was picked, so what the step acted on is what was tapped this way (CR 701.26a).
pub(in crate::lower) const TAPPED: &str = "tapped by an offer";

/// Whether `v` is an offer paid with objects, which [`together`] reads.
pub(in crate::lower) fn gives(v: &Value) -> bool {
    let paid = |k: &&str| part(args(v), k).is_some();
    kind(v) == Some(OFFER)
        && ["Sacrifice", "Discard", "Move", "ChangeTapState"]
            .iter()
            .any(paid)
}

/// Credits the offer of `ins` that [`together`] rewrote into the same step of `copy`.
pub(in crate::lower) fn credit_given(since: Mark, ins: &[Value], copy: &[Value]) {
    let own = |x: &Value| asked(x).is_some_and(|(a, _)| yours(a).is_some());
    if ins.iter().any(own) {
        return credit(since, ins, copy);
    }
    for (x, y) in ins.iter().zip(copy) {
        let Some((a, _)) = asked(x).filter(|_| kind(y) == Some("ForEachPlayer")) else {
            continue;
        };
        read_rewritten(since, a, args(y));
        let may = within(y, "body").first();
        let may = may.and_then(|v| match kind(v) {
            Some("If") => within(v, "then").first(),
            _ => Some(v),
        });
        let Some(acts) = may.map(|v| within(v, "body")) else {
            continue;
        };
        let op = |i: usize| {
            acts.get(i)
                .map_or(&Value::Null, |s| args(field(args(s), "operation")))
        };
        if let Some(p) = part(a, "Sacrifice") {
            read_rewritten(since, p, op(0));
        } else if let Some(p) = part(a, "Move") {
            read_rewritten(since, p, op(1));
            let picks = field(p, "selections").arr().unwrap_or(&[]);
            picks.iter().for_each(|s| read_rewritten(since, s, op(0)));
        } else if let Some((pick, _)) = taps(a) {
            read_rewritten(since, pick, op(0));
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
                let last = new.last();
                let own = last.filter(|l| kind(l) == Some("If"));
                let then = own.or_else(|| last.and_then(|l| within(l, "body").first()));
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
