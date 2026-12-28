//! `gx-front::lower::effect_on`: `EffectOn`, what an instruction makes true of the card it moved
//! to exile (CR 702.62a, 702.170d).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `EffectOn { subject, effects: [ExiledCardEffect / AddAbility or AddAbilityIfItDoesntHaveIt of the mechanic BasicSuspend] }` | `Effect::ExiledGains(cards, Suspend)` | 702.62a, 702.62b |
//! | `If { not HasKeywordFamily(Suspend) of the card, then: that EffectOn }` | the same: a card that has suspend gains nothing | 702.62a |
//! | `EffectOn { subject: EachSpell(type, Cast by you), effects: [SpellEffect / CantBeCountered], until: EndOfTurn }` | `Effect::TurnRule(Rule::SpellsCantBeCountered(type, false))` | 101.2, 611.2c |
//! | `EffectOn { subject, effects: [ExiledCardEffect / IsPlotted] }` | `Effect::ExiledGains(cards, Plotted)` | 702.170d |
//!
//! `cards` is what the exile of the same body put into exile: `InZone(Exile, Transition(After, r))`,
//! for a card a replacement sent elsewhere is no exiled card (CR 400.7, 614.6). The release names
//! it as the transition or as its first result, and writes the time counters as the arrival's or as
//! an instruction of their own; [`ability`] writes the one form the shared readers take (a move, the
//! counters, the effect) and lowers that copy. Any other subject, effect or duration refuses.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::ability::ability as lower;
use super::lanes::m1_thisway::{exiles, with};
use super::{Refusal, args, kind, null, shape};
use crate::fields;
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::effect::{Effect, ExiledGain};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::rule::Rule;

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn node(k: &str, a: Value) -> Value {
    Value::Obj(vec![
        ("args".into(), a),
        ("kind".into(), Value::Str(k.into())),
    ])
}

/// What the one effect of an `EffectOn` gives a card in exile.
fn gain(a: &Value) -> Option<ExiledGain> {
    let [term] = field(a, "effects").arr()? else {
        return None;
    };
    let t = args(term);
    if kind(term) != Some("Term") || field(t, "family").str() != Some("ExiledCardEffect") {
        return None;
    }
    match (field(t, "form").str()?, field(t, "operands").arr()?) {
        ("IsPlotted", []) => Some(ExiledGain::Plotted),
        ("AddAbility" | "AddAbilityIfItDoesntHaveIt", [x]) => {
            let m = args(args(x));
            let suspend = kind(x) == Some("Ability")
                && kind(args(x)) == Some("Mechanic")
                && field(m, "mechanic").str() == Some("BasicSuspend")
                && ["amount", "cost", "filter"].iter().all(|k| null(m.get(k)));
            suspend.then_some(ExiledGain::Suspend)
        }
        _ => None,
    }
}

/// `EffectOn` (CR 702.62a, 702.170d).
pub fn effect(a: &Value) -> Result<Effect, Refusal> {
    if let Some(rule) = shield(a) {
        return rule;
    }
    let gain = gain(a).ok_or_else(|| shape("effect on an object"))?;
    if !null(a.get("until")) {
        return Err(shape("effect on an object duration"));
    }
    let subject = field(a, "subject");
    let Some(objects) = subject.get("Objects") else {
        return Err(shape("effect on an object subject"));
    };
    match super::filter::set(objects)? {
        // CR 118.3, 400.7j: a card exiled to pay a cost is the card it became there.
        cards @ (ObjSet::Moved(_) | ObjSet::MovedWhere(..) | ObjSet::One(ObjRef::Paid(..))) => {
            Ok(Effect::ExiledGains(cards, gain))
        }
        _ => Err(shape("effect on an object subject")),
    }
}

/// "Spells of a kind you cast this turn can't be countered" (CR 101.2, 611.2c): the rule it gives for
/// the turn, or `None` for an `EffectOn` of anything else.
fn shield(a: &Value) -> Option<Result<Effect, Refusal>> {
    let [term] = field(a, "effects").arr()? else {
        return None;
    };
    let t = args(term);
    if field(t, "form").str() != Some("CantBeCountered")
        || field(t, "family").str() != Some("SpellEffect")
    {
        return None;
    }
    let each = field(a, "subject").get("EachSpell")?;
    if field(a, "until").str() != Some("EndOfTurn") || kind(each) != Some("AllOf") {
        return Some(Err(shape("effect on an object duration")));
    }
    // Your own casts alone: exactly one term says so, and the rest say which spells.
    let (cast, rest): (Vec<&Value>, Vec<&Value>) = args(each)
        .arr()?
        .iter()
        .partition(|f| kind(f) == Some("Cast"));
    let yours = matches!(cast.as_slice(), [c] if null(args(c).get("from"))
        && args(c).get("by").map(args).and_then(kind) == Some("AbilityController"));
    let [spells] = rest.as_slice() else {
        return Some(Err(shape("effect on an object subject")));
    };
    if !yours {
        return Some(Err(shape("effect on an object subject")));
    }
    Some(
        super::filter::filter(spells)
            .map(|f| Effect::TurnRule(Rule::SpellsCantBeCountered(f, false))),
    )
}

/// The operation of an instruction.
fn operation(i: &Value) -> Option<&Value> {
    (kind(i) == Some("Effect")).then(|| field(args(i), "operation"))
}

/// `i`, the `EffectOn` it is, or the one a test for no suspend guards, with that test.
fn gives(i: &Value) -> Option<(&Value, Option<&Value>)> {
    let bare = |i: &'_ Value| {
        operation(i).is_some_and(|op| kind(op) == Some("EffectOn") && gain(args(op)).is_some())
    };
    if bare(i) {
        return Some((i, None));
    }
    let a = args(i);
    let [one] = a.get("then")?.get("instructions")?.arr()? else {
        return None;
    };
    let c = field(a, "condition");
    let not = field(args(c), "filter");
    let lacks = kind(i) == Some("If")
        && null(
            field(a, "otherwise")
                .get("instructions")
                .filter(|v| v.arr() != Some(&[])),
        )
        && kind(c) == Some("ObjectMatches")
        && kind(not) == Some("Not")
        && kind(args(not)) == Some("HasKeywordFamily")
        && args(args(not)).str() == Some("Suspend");
    (lacks && bare(one)).then(|| (one, Some(field(args(c), "object"))))
}

/// The result id of the move whose card `v` names: `Transition(After, r)`, alone or the one
/// object of `One`, or its first `Result` or `Query`.
pub(super) fn moved(v: &Value) -> Option<&Value> {
    let a = args(v);
    match kind(v)? {
        "One" => moved(a),
        "Query" if field(a, "index").int() == Some(0) => moved(field(a, "objects")),
        "Transition" if field(a, "phase").str() == Some("After") => a.get("result"),
        "Result" if field(a, "phase").str() == Some("After") => {
            (field(a, "index").int() == Some(0)).then(|| a.get("result"))?
        }
        _ => None,
    }
}

/// `InZone(Exile, Transition(After, r))`.
pub(super) fn in_exile(r: &Value) -> Value {
    let t = Value::Obj(vec![
        ("phase".into(), Value::Str("After".into())),
        ("result".into(), r.clone()),
    ]);
    let a = Value::Obj(vec![
        ("objects".into(), node("Transition", t)),
        ("zone".into(), Value::Str("Exile".into())),
    ]);
    node("InZone", a)
}

/// The body `ins` with its exile, counters and effects in the one form, each instruction with the
/// one it is written from; `None` when it is in that form or gives no card anything. The effects stand
/// last: nothing else of the body reads what the card gained (CR 608.2c).
fn plain(ins: &[Value]) -> Option<Vec<(Value, &Value)>> {
    let mut ids: Vec<&Value> = Vec::new();
    let (mut out, mut last) = (Vec::new(), Vec::new());
    for i in ins {
        let Some((one, test)) = gives(i) else {
            continue;
        };
        let op = operation(one)?;
        let subject = field(args(op), "subject").get("Objects")?;
        let whose = moved(subject);
        // The guard must ask about the card that gains it.
        let same = |o| match whose {
            Some(r) => moved(o) == Some(r),
            None => kind(subject) == Some("One") && args(subject) == o,
        };
        if !test.is_none_or(same) {
            return None;
        }
        let Some(r) = whose else {
            last.push((one.clone(), one));
            continue;
        };
        ids.push(r);
        let subject = Value::Obj(vec![("Objects".into(), in_exile(r))]);
        let op = with(op, "args", with(args(op), "subject", subject));
        last.push((with(one, "args", with(args(one), "operation", op)), one));
    }
    if last.is_empty() {
        return None;
    }
    for i in ins.iter().filter(|i| gives(i).is_none()) {
        let Some((op, r, held)) = exile(i).filter(|(_, r, _)| ids.contains(r)) else {
            out.push((counters(i, &ids).unwrap_or_else(|| i.clone()), i));
            continue;
        };
        let to = field(field(args(op), "destination"), "Exile");
        let bare = with(field(to, "arrival"), "counters", Value::Arr(Vec::new()));
        let to = Value::Obj(vec![("Exile".into(), with(to, "arrival", bare))]);
        let op = with(op, "args", with(args(op), "destination", to));
        out.push((with(i, "args", with(args(i), "operation", op)), i));
        for h in held {
            let Some([k, n]) = h.arr() else {
                return None;
            };
            out.push((put(k, n, r), i));
        }
    }
    out.append(&mut last);
    // A body in the one form already is the copy being lowered.
    let same = out.len() == ins.len() && out.iter().zip(ins).all(|((c, _), i)| c == i);
    (!same).then_some(out)
}

/// The move to exile `i` is, its result and the counters its card arrives with.
fn exile(i: &Value) -> Option<(&Value, &Value, &[Value])> {
    let op = operation(i).filter(|op| kind(op) == Some("Move"))?;
    let to = field(field(args(op), "destination"), "Exile");
    let held = field(field(to, "arrival"), "counters").arr()?;
    // The result is read of such a move only: any other body's stays its own reader's.
    exiles(args(op)).then(|| (op, field(args(i), "result"), held))
}

/// The instruction that puts `n` counters of the kind `k` on the card the move `r` exiled.
fn put(k: &Value, n: &Value, r: &Value) -> Value {
    let one = Value::Obj(vec![
        ("amount".into(), n.clone()),
        ("kind".into(), k.clone()),
        ("recipients".into(), node("Objects", in_exile(r))),
        ("selection".into(), Value::Null),
    ]);
    let a = Value::Obj(vec![("placements".into(), Value::Arr(vec![one]))]);
    let i = Value::Obj(vec![
        ("operation".into(), node("PutCounters", a)),
        ("result".into(), Value::Int(i64::from(u32::MAX))),
    ]);
    node("Effect", i)
}

/// `i` with its counters on the exiled card, when it puts them on what one of the moves `ids` made.
fn counters(i: &Value, ids: &[&Value]) -> Option<Value> {
    let op = operation(i).filter(|op| kind(op) == Some("PutCounters"))?;
    let [p] = field(args(op), "placements").arr()? else {
        return None;
    };
    let on = field(p, "recipients");
    let r = moved(args(on)).filter(|r| kind(on) == Some("Objects") && ids.contains(r))?;
    let p = with(p, "recipients", node("Objects", in_exile(r)));
    let op = with(
        op,
        "args",
        with(args(op), "placements", Value::Arr(vec![p])),
    );
    Some(with(i, "args", with(args(i), "operation", op)))
}

/// An ability whose body exiles a card and gives it something there, lowered from a copy in the
/// one form ([`plain`]).
pub fn ability(a: &Value) -> Option<Result<Ability, Refusal>> {
    let x = args(a);
    if kind(a) == Some("WithPresentation") {
        return ability(field(x, "ability"));
    }
    let body = x.get("body")?;
    let ins = body.get("instructions")?.arr()?;
    let (new, from): (Vec<Value>, Vec<&Value>) = plain(ins)?.into_iter().unzip();
    let body = with(body, "instructions", Value::Arr(new));
    let copy = with(a, "args", with(x, "body", body));
    let since = fields::mark();
    let r = lower(&copy);
    fields::read_rewritten(since, a, &copy);
    let new = field(field(args(&copy), "body"), "instructions");
    for (i, c) in from.iter().zip(new.arr().unwrap_or(&[])) {
        fields::read_rewritten(since, i, c);
    }
    if r.is_ok() {
        ins.iter().for_each(credit);
    }
    Some(r)
}

/// Credits the members of `i` that the one form says another way.
fn credit(i: &Value) {
    const WHY: &str = "CR 702.62a: the card in exile, its counters and the test of what it has";
    if let Some((one, test)) = gives(i) {
        if test.is_some() {
            for k in ["condition", "otherwise"] {
                fields::consume(field(args(i), k), WHY);
            }
        }
        let op = field(args(one), "operation");
        fields::consume(field(args(op), "subject"), WHY);
    } else if let Some((_, _, held)) = exile(i) {
        held.iter().for_each(|h| fields::consume(h, WHY));
    }
}
