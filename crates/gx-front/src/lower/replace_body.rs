//! `gx-front::lower::replace_body`: damage that is replaced, or prevented whole, and what
//! happens then (CR 614.1a, 614.6, 615.5), as [`DamageBody`].
//!
//! The first instruction of the body cancels the damage or prevents all of it; each other
//! one puts or removes counters, moves cards from the top of a library or creates one kind of
//! token, as many as the damage, a constant times that, or a constant. Any other text is an ability's,
//! followed right after the damage ([`BodyAct::Run`]). Or the change itself leaves
//! damage: a number read as it would be dealt is added to it, or prevented.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::dmgtrig::by_hit;
use super::replace_then::{Much, much, times};
use super::{args, counter, field, filter, kind, replace};
use crate::json::Value;
use gx_ir::ability::{Ability, Repl};
use gx_ir::arith::Expr;
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::shield::{
    BodyAct, BodyNumber, BodyOn, BodyStep, BodyWhen, DamageBody, ShieldText, ShieldTextOf,
};
use gx_ir::value::{Cmp, Value as Num};

/// The most steps a body has (`gx_prog::repl::body::STEPS`).
const STEPS: usize = 2;

/// The replacement a damage event `event` with body `x` lowers to: `Damage`, `Measured` damage of so
/// much, or damage counted by the point.
pub(super) fn repl(event: &Value, x: &Value) -> Option<Repl> {
    if let Some(m) = event.get("Measured") {
        return measured(m, x);
    }
    if let Some(d) = event.get("EachPoint").and_then(|e| e.get("Damage")) {
        return each_point(d, x);
    }
    let damage = event.get("Damage")?;
    match of_one_colour(damage) {
        Some(d) => when(&d, x, BodyWhen::SharesColour),
        None => when(damage, x, BodyWhen::Always),
    }
}

/// Damage of at least a stated size from one source (CR 614.1a): each source's damage is measured, so
/// damage that is one event for each recipient has no reading.
fn measured(m: &Value, x: &Value) -> Option<Repl> {
    let damage = field(m, "event").get("Damage")?;
    if field(m, "comparison").str() == Some("Less") {
        return below(damage, field(m, "amount"), x);
    }
    let n = constant(field(m, "amount"))?;
    let of = match field(m, "comparison").str()? {
        "GreaterOrEqual" => BodyWhen::AtLeast(n),
        "LessOrEqual" => BodyWhen::AtMost(n),
        _ => return None,
    };
    by_hit(damage, false).then(|| when(damage, x, of)).flatten()
}

/// Damage of one source that is below a number is raised to it (CR 614.1a): one number, read twice.
fn below(damage: &Value, n: &Value, x: &Value) -> Option<Repl> {
    let change = replace::change(only(field(x.get("body")?, "instructions"))?)?;
    let to = number(change.get("SetAmount")?).filter(|n| !matches!(n, BodyNumber::Counters(_)))?;
    let whose = field(damage, "subject").str() == Some("Recipient");
    if number(n).as_ref() != Some(&to) || !whose || !by_hit(damage, false) {
        return None;
    }
    let mut b = body(damage, false, vec![one(BodyAct::SetTo(to))])?;
    b.when = BodyWhen::BelowSet;
    Some(Repl::DamageBody(Box::new(b)))
}

/// "For each 1 damage that would be dealt to this, if it has a counter on it, remove one and prevent
/// that 1 damage": as much of the damage as there are counters is prevented, and a counter is removed
/// for each (CR 615.1, 122.1).
fn each_point(damage: &Value, x: &Value) -> Option<Repl> {
    let of = ["grouping", "subject"].map(|k| field(damage, k).str());
    if of != [Some("Recipient"); 2] {
        return None;
    }
    let inst = only(field(x.get("body")?, "instructions"))?;
    let test = (kind(inst) == Some("If")).then(|| args(inst))?;
    let [remove, prevent] = field(field(test, "then"), "instructions").arr()? else {
        return None;
    };
    let BodyStep {
        act: BodyAct::Remove(counter, BodyOn::Source),
        fixed: 1,
        ..
    } = step(remove, None)?
    else {
        return None;
    };
    let while_there = Filter::Counters {
        kind: counter,
        cmp: Cmp::Gt,
        value: Num::Fixed(0),
    };
    let has = args(field(test, "condition"));
    let plain = kind(field(test, "condition")) == Some("ObjectMatches")
        && kind(field(has, "object")) == Some("Source")
        && filter::filter(field(has, "filter")).ok()? == while_there
        && empty(field(field(test, "otherwise"), "instructions"))
        && replace::prevents_all(replace::change(prevent)?);
    let gone = BodyStep {
        act: BodyAct::Remove(counter, BodyOn::Source),
        ..one(BodyAct::Set)
    };
    let steps = vec![
        one(BodyAct::PreventSome(BodyNumber::Counters(counter))),
        gone,
    ];
    let mut b = plain.then(|| body(damage, true, steps))??;
    // With no counter on it there is nothing to choose for it (CR 616.1).
    b.objects = Some(filter::and(b.objects?, while_there));
    Some(Repl::DamageBody(Box::new(b)))
}

/// `damage` "dealt to a creature by another creature if they share a color" without these words.
fn of_one_colour(damage: &Value) -> Option<Value> {
    let of_source = |v: &Value| kind(v) == Some("Damage") && args(v).str() == Some("Source");
    let another = |f: &Value| {
        kind(f) == Some("Not") && kind(args(f)) == Some("SameObject") && of_source(args(args(f)))
    };
    let shares = |f: &Value| {
        kind(f) == Some("Shares")
            && field(args(f), "property").str() == Some("Colors")
            && of_source(field(args(f), "with"))
    };
    let all = field(damage, "recipients").get("Objects")?;
    let parts = args((kind(all) == Some("AllOf")).then_some(all)?).arr()?;
    let [who, a, b] = parts else { return None };
    (another(a) && shares(b)).then_some(())?;
    let d = damage.obj()?.iter().map(|(k, v)| {
        let v = match k.as_str() {
            "recipients" => Value::Obj(vec![("Objects".into(), who.clone())]),
            _ => v.clone(),
        };
        (k.clone(), v)
    });
    Some(Value::Obj(d.collect()))
}

/// `damage` replaced by the body of `x` where it is as `of` says.
fn when(damage: &Value, x: &Value, of: BodyWhen) -> Option<Repl> {
    let mut b = read(damage, x, of != BodyWhen::Always)?;
    b.when = of;
    Some(Repl::DamageBody(Box::new(b)))
}

/// The body of `x`; a prevention alone is one only when `limited`: any damage has its own reader.
fn read(damage: &Value, x: &Value, limited: bool) -> Option<DamageBody> {
    if !by_hit(damage, true) || field(damage, "subject").str() != Some("Recipient") {
        return None;
    }
    let (first, rest) = x.get("body")?.get("instructions")?.arr()?.split_first()?;
    if rest.is_empty() && heals(first) {
        let b = body(damage, false, vec![one(BodyAct::Heal)])?;
        let own = b.objects == Some(Filter::SameObject(ObjRef::Source)) && b.players.is_none();
        return own.then_some(b);
    }
    let change = replace::change(first)?;
    if rest.is_empty() {
        if limited && replace::prevents_all(change) {
            return body(damage, true, Vec::new());
        }
        if let Some(n) = change.get("SetAmount").and_then(constant) {
            let set = BodyStep {
                times: 0,
                fixed: n,
                ..one(BodyAct::Set)
            };
            return by_hit(damage, false).then(|| body(damage, false, vec![set]))?;
        }
        let act = amount(change)?;
        let prevents = matches!(act, BodyAct::PreventSome(_));
        return body(damage, prevents, vec![one(act)]);
    }
    let prevents = replace::prevents_all(change);
    if !prevents && change.str() != Some("Cancel") {
        return None;
    }
    // Damage that never happens is not damage prevented (CR 614.6).
    let result = field(args(first), "result").int().filter(|_| prevents);
    let steps = rest.iter().map(|i| step(i, result));
    let steps = steps
        .collect::<Option<Vec<_>>>()
        .filter(|s| s.len() <= STEPS);
    let Some(steps) = steps else {
        return followed(damage, x, false);
    };
    // A fixed number is for one hit, and so is "the source's controller"; one for all the damage of one time has
    // no reading here.
    let one = !by_hit(damage, false);
    // No card read here draws or gains life for damage.
    let drawn = |s: &BodyStep| matches!(s.act, BodyAct::Draw | BodyAct::GainLife);
    let by_one = |s: &BodyStep| s.fixed != 0 || s.act == BodyAct::DealerDraws;
    if steps.iter().any(|s| drawn(s) || (one && by_one(s))) {
        return None;
    }
    body(damage, prevents, steps)
}

/// All of `damage` prevented by the body `x`, whose other instructions are one text
/// ([`text`]). `once`: the next damage of one source, whoever it is dealt to, so the text is followed once.
pub(super) fn followed(damage: &Value, x: &Value, once: bool) -> Option<DamageBody> {
    let (first, rest) = x.get("body")?.get("instructions")?.arr()?.split_first()?;
    let chg = replace::change(first)?;
    let prevents = replace::prevents_all(chg);
    if rest.is_empty() || (!prevents && chg.str() != Some("Cancel")) {
        return None;
    }
    let result = field(args(first), "result").int().filter(|_| prevents);
    let b = body(damage, prevents, vec![text(damage, rest, result)?])?;
    // One text for all the damage of one time needs one thing it is dealt to, and that is no target: the text
    // is followed when the spell that has it is gone, and its row keeps none.
    let one = matches!(
        (&b.objects, &b.players),
        (Some(Filter::SameObject(ObjRef::Source)), None)
            | (None, Some(PlayerSet::One(PlayerRef::You)))
    );
    if once && b.sources == Filter::SameObject(ObjRef::Source) {
        return Some(b);
    }
    let whole = by_hit(damage, true) && field(damage, "subject").str() == Some("Recipient");
    (one && whole && !by_hit(damage, false)).then_some(b)
}

/// `body` as the text of an ability that `event` triggers.
pub(super) fn after(event: Value, body: Value) -> Option<gx_ir::effect::Body> {
    let text = Value::Obj(vec![("event".into(), event), ("body".into(), body)]);
    let text = Value::Obj(vec![
        ("kind".into(), Value::Str("Triggered".into())),
        ("args".into(), text),
    ]);
    match super::ability::ability(&text) {
        Ok(Ability::Triggered { body, .. }) => Some(body),
        _ => None,
    }
}

/// Anything else that `rest` says, as the text of an ability of the replacement's controller that is
/// followed right after the damage (CR 615.5). "That much" in it is all the damage of one time: the
/// damage there was, or what was "prevented this way", which is none when it can't be prevented (CR
/// 615.12); a text with both numbers is not read, nor one about what the damage would be dealt to or by.
fn text(damage: &Value, rest: &[Value], result: Option<i64>) -> Option<BodyStep> {
    let whole = Value::Obj(vec![("instructions".into(), Value::Arr(rest.to_vec()))]);
    let mut seen = Seen::default();
    let copy = by_amount(&whole, (result, removed(rest)), &mut seen);
    if seen.other || (seen.there && seen.prevented) {
        return None;
    }
    let since = crate::fields::mark();
    // Its words mean what they do where that damage triggers an ability.
    let event = Value::Obj(vec![("Damage".into(), damage.clone())]);
    let body = super::dmgtrig::after_damage(|| after(event, copy.clone()))?;
    crate::fields::read_rewritten(since, &whole, &copy);
    Some(BodyStep {
        prevented: seen.prevented,
        ..one(BodyAct::Run(Box::new(body)))
    })
}

/// The damage a text beside an effect on it counts: all there was, or what the instruction of this result prevented.
type Counted = (Much, Option<i64>);

/// What `rest` says a player does after a prevention of damage that an effect makes, or beside the damage (CR
/// 614.1a, 615.5): a text about one target of the effect, or about the source of the damage. A text that names
/// neither is read only for damage of `one_source`.
pub(super) fn beside_damage(
    rest: &[Value],
    result: Counted,
    one_source: bool,
) -> Option<ShieldText> {
    let mut about = None;
    let copy = Value::Obj(vec![(
        "instructions".into(),
        Value::Arr(when_prevented(rest, result, &mut about)?),
    )]);
    let about = about.or(one_source.then_some(ShieldTextOf::DamageSource))?;
    let since = crate::fields::mark();
    let lower = || super::ability::body(Some(&copy), Vec::new());
    let text = match about {
        ShieldTextOf::Target(_) => {
            super::dmgtrig::after_damage(|| super::evsubj::beside(lower)).ok()?
        }
        ShieldTextOf::DamageSource => super::dmgtrig::after_damage_by_one(lower).ok()?,
    };
    credit(
        since,
        rest,
        &mut field(&copy, "instructions").arr()?.iter(),
        result,
    );
    Some(ShieldText { text, about })
}

/// Credits what the lowering since `since` read of `copy`, the instructions that [`when_prevented`] made of `ins`, to
/// the ones they were made of.
fn credit(
    since: crate::fields::Mark,
    ins: &[Value],
    copy: &mut core::slice::Iter<'_, Value>,
    result: Counted,
) {
    for i in ins {
        if let Some(then) = when_any(i, result) {
            credit(since, then, copy, result);
            continue;
        }
        let Some(mut c) = copy.next() else { return };
        // What a trigger asks of the damage stands around it ([`reflexive`]).
        if kind(field(args(i), "operation")) == Some("ReflexiveTrigger") && kind(c) == Some("If") {
            let own = field(field(args(c), "then"), "instructions").arr();
            c = own.and_then(<[_]>::first).unwrap_or(c);
        }
        crate::fields::read_rewritten(since, i, c);
    }
}

/// The instructions of `i` when it is a question whether any damage was prevented, and nothing else.
fn when_any(i: &Value, result: Counted) -> Option<&[Value]> {
    let of = (kind(i) == Some("If")).then(|| args(i))?;
    let nothing_else = empty(field(field(of, "otherwise"), "instructions"));
    let asks = nothing_else && any_prevented(field(of, "condition"), result);
    asks.then(|| field(field(of, "then"), "instructions").arr())?
}

/// The instructions `ins` of a text that is followed only when damage was prevented, without the question whether
/// any was.
fn when_prevented(
    ins: &[Value],
    result: Counted,
    about: &mut Option<ShieldTextOf>,
) -> Option<Vec<Value>> {
    let mut out = Vec::new();
    for i in ins {
        if let Some(when) = reflexive(i, result, about) {
            out.push(when?);
        } else if let Some(then) = when_any(i, result) {
            out.extend(when_prevented(then, result, about)?);
        } else {
            out.push(of_prevented(i, result, about)?);
        }
    }
    Some(out)
}

/// "When damage is prevented this way" of the instruction `i`: a trigger that waits for nothing, as its text is only
/// reached when some was (CR 603.12). What else it asks of that damage is asked once, here. `None` for any other
/// instruction.
fn reflexive(
    i: &Value,
    result: Counted,
    about: &mut Option<ShieldTextOf>,
) -> Option<Option<Value>> {
    use super::lanes::{m1_t12::waits_for_nothing, m1_thisway::with};
    let op = field(args(i), "operation");
    if kind(op) != Some("ReflexiveTrigger") {
        return None;
    }
    let of_it = result.1.is_some() && field(args(op), "performed").int() == result.1;
    let only = field(args(op), "condition");
    let mut read = |v: &Value| of_prevented(v, result, about);
    let each = || {
        let body = read(field(args(op), "body"))?;
        let announced = read(field(args(op), "announcement"))?;
        // The source of the damage goes along with the trigger as its event's object (CR 603.12, 608.2h).
        let body = with_subject(&body);
        let own = with(args(op), "body", body);
        let own = with(&own, "announcement", announced);
        let own = with(&own, super::lanes::m1_t12::CARRIES, Value::Bool(true));
        let own = with(op, "args", with(&own, "condition", Value::Null));
        let own = with(args(i), "operation", waits_for_nothing(&own, None));
        let own = with(i, "args", own);
        if only.is_null() || any_prevented(only, result) {
            return Some(own);
        }
        let list = |v| Value::Obj(vec![("instructions".into(), Value::Arr(v))]);
        let asked = vec![
            ("condition".into(), read(only)?),
            ("then".into(), list(vec![own])),
            ("otherwise".into(), list(Vec::new())),
        ];
        Some(node("If", Value::Obj(asked)))
    };
    Some(of_it.then(each).flatten())
}

/// `v` with the source of the damage named as the object of the event.
fn with_subject(v: &Value) -> Value {
    match v {
        Value::Obj(_) if kind(v) == Some("Damage") => {
            Value::Obj(vec![("kind".into(), Value::Str("EventSubject".into()))])
        }
        Value::Obj(all) => Value::Obj(
            all.iter()
                .map(|(k, v)| (k.clone(), with_subject(v)))
                .collect(),
        ),
        Value::Arr(all) => Value::Arr(all.iter().map(with_subject).collect()),
        other => other.clone(),
    }
}

/// The node of kind `k` with the arguments `a`.
fn node(k: &str, a: Value) -> Value {
    Value::Obj(vec![
        ("kind".into(), Value::Str(k.into())),
        ("args".into(), a),
    ])
}

/// Whether `c` asks that some damage was prevented by the instruction of result `result`.
fn any_prevented(c: &Value, result: Counted) -> bool {
    more_than_none(c).is_some_and(|n| much(n, result.1) == Some(result.0))
}

/// The number that `c` says is greater than 0.
fn more_than_none(c: &Value) -> Option<&Value> {
    let test_node = field(args(c), "test");
    let test = args(test_node);
    let is = kind(c) == Some("Compare")
        && kind(test_node) == Some("Compare")
        && field(test, "comparison").str() == Some("Greater")
        && kind(field(test, "value")) == Some("Constant")
        && args(field(test, "value")).int() == Some(0);
    is.then(|| field(args(c), "left"))
}

/// `v` with the number that the result `result` of the prevention has as the amount of the event, and with the one
/// target it names as the event's other object; `about` is what it names. `None` where it reads anything else of
/// the event, or names two things.
fn of_prevented(v: &Value, result: Counted, about: &mut Option<ShieldTextOf>) -> Option<Value> {
    let mut names = |x| *about.get_or_insert(x) == x;
    let other = || Value::Obj(vec![("kind".into(), Value::Str("EventStackObject".into()))]);
    match kind(v) {
        _ if much(v, result.1) == Some(result.0) => {
            return Some(Value::Obj(vec![(
                "kind".into(),
                Value::Str("EventAmount".into()),
            )]));
        }
        Some("Targets") => {
            let i = u8::try_from(args(v).int()?).ok()?;
            return names(ShieldTextOf::Target(i)).then(|| node("Objects", node("One", other())));
        }
        Some("Target") => {
            let i = filter::target_index(args(v)).ok()?;
            return names(ShieldTextOf::Target(i)).then(other);
        }
        Some("Damage") => {
            let source = args(v).str() == Some("Source") && names(ShieldTextOf::DamageSource);
            return source.then(|| v.clone());
        }
        Some(
            "EventSubject" | "EventAmount" | "EventDestination" | "EventStackObject" | "Affected"
            | "ReflexiveTrigger" | "Recorded" | "Performed",
        ) => return None,
        _ => {}
    }
    // Some damage was prevented, so a condition that asks for it as well asks for the rest alone.
    if kind(v) == Some("AllOf")
        && let Some([a, b]) = args(v).arr()
        && any_prevented(a, result)
    {
        return of_prevented(b, result, about);
    }
    // "A creature source": of one object, how many of it are creatures is whether it is one.
    if let Some(n) = more_than_none(v)
        && kind(n) == Some("CountObjects")
        && let of = args(args(n))
        && kind(args(n)) == Some("Matching")
        && kind(field(of, "objects")) == Some("Damage")
    {
        let is = Value::Obj(vec![
            ("filter".into(), field(of, "filter").clone()),
            ("object".into(), field(of, "objects").clone()),
        ]);
        return of_prevented(&node("ObjectMatches", is), result, about);
    }
    Some(match v {
        Value::Obj(all) => {
            let of = (all.iter()).map(|(k, v)| Some((k.clone(), of_prevented(v, result, about)?)));
            Value::Obj(of.collect::<Option<_>>()?)
        }
        Value::Arr(all) => {
            let of = all.iter().map(|v| of_prevented(v, result, about));
            Value::Arr(of.collect::<Option<_>>()?)
        }
        other => other.clone(),
    })
}

/// What a text after the damage reads of it.
#[derive(Default)]
struct Seen {
    /// The damage there was.
    there: bool,
    /// The damage prevented this way.
    prevented: bool,
    /// What it would be dealt to or by.
    other: bool,
}

/// The result of the instruction of `rest` that removes "that many" counters, as many as there was damage.
fn removed(rest: &[Value]) -> Option<i64> {
    let many = |i: &&Value| {
        let op = field(args(i), "operation");
        let of = field(args(op), "removals").arr().unwrap_or(&[]);
        let n = of.iter().map(|x| field(field(x, "amount"), "Count"));
        kind(op) == Some("RemoveCounters")
            && !of.is_empty()
            && n.into_iter()
                .all(|n| kind(field(n, "Exactly")) == Some("EventAmount"))
    };
    field(args(rest.iter().find(many)?), "result").int()
}

/// The condition that counters were removed by the instruction of result `r`.
fn some_removed(r: i64) -> Value {
    let test = Value::Obj(vec![
        ("comparison".into(), Value::Str("Greater".into())),
        ("value".into(), node("Constant", Value::Int(0))),
    ]);
    let left = node("CountersRemoved", Value::Int(r));
    let of = vec![
        ("left".into(), left),
        ("test".into(), node("Compare", test)),
    ];
    node("Compare", Value::Obj(of))
}

/// `v` with the number that the result `r` of the prevention has as the amount of the event, and with
/// the condition of a reflexive trigger about any counters of the result `gone`, not about all that the
/// damage asked for ([`removed`]).
fn by_amount(v: &Value, (r, gone): (Option<i64>, Option<i64>), seen: &mut Seen) -> Value {
    let mut each = |v: &Value| by_amount(v, (r, gone), seen);
    match v {
        Value::Obj(_) if much(v, r) == Some(Much::Prevented) => {
            seen.prevented = true;
            Value::Obj(vec![("kind".into(), Value::Str("EventAmount".into()))])
        }
        Value::Obj(all) => {
            let k = kind(v);
            // A reflexive trigger of the prevention: the text is followed for no other damage.
            let after = field(args(v), "performed").int();
            let after = after.filter(|_| k == Some("ReflexiveTrigger"));
            let when = after.is_some() && after == r;
            let out = Value::Obj(all.iter().map(|(k, v)| (k.clone(), each(v))).collect());
            seen.there |= k == Some("EventAmount");
            seen.prevented |= when;
            // One that names no result isn't about this damage.
            seen.other |= k == Some("ReflexiveTrigger") && after.is_none();
            seen.other |= matches!(k, Some("EventSubject" | "Affected"))
                || (k == Some("Damage") && args(v).str().is_some());
            match after.filter(|_| when || after == gone) {
                Some(_) if when => super::lanes::m1_t12::waits_for_nothing(&out, None),
                Some(r) => super::lanes::m1_t12::waits_for_nothing(&out, Some(some_removed(r))),
                None => out,
            }
        }
        Value::Arr(all) => Value::Arr(all.iter().map(each).collect()),
        other => other.clone(),
    }
}

/// Whether `i` removes the damage marked on the replacement's permanent.
fn heals(i: &Value) -> bool {
    let op = field(args(i), "operation");
    let of = filter::set(field(args(op), "objects")).ok();
    kind(i) == Some("Effect")
        && kind(op) == Some("RemoveMarkedDamage")
        && of == Some(ObjSet::One(ObjRef::Source))
}

/// A constant from 1 on.
pub(super) fn constant(v: &Value) -> Option<u8> {
    let n = (kind(v) == Some("Constant")).then(|| args(v).int())??;
    u8::try_from(n).ok().filter(|n| *n > 0)
}

/// The replacement of the `Damage` event `damage` by `steps`.
fn body(damage: &Value, prevents: bool, steps: Vec<BodyStep>) -> Option<DamageBody> {
    let (objects, players) = replace::damage_recipients(field(damage, "recipients"))?;
    Some(DamageBody {
        sources: replace::damage_sources(damage)?,
        objects,
        players,
        kind: replace::damage_class(damage)?,
        when: BodyWhen::Always,
        prevents,
        steps,
    })
}

/// The step `act` of a change that is the whole body.
fn one(act: BodyAct) -> BodyStep {
    BodyStep {
        act,
        times: 1,
        fixed: 0,
        prevented: false,
    }
}

/// A change that leaves damage: a number read as it would be dealt is added to it, or prevented.
fn amount(change: &Value) -> Option<BodyAct> {
    if let Some(n) = replace::prevents_up_to(change) {
        return number(n).map(BodyAct::PreventSome);
    }
    let sum = change.get("SetAmount").filter(|s| kind(s) == Some("Add"))?;
    match args(sum).arr()? {
        [e, n] | [n, e] if replace::is_event_amount(e) => number(n).map(BodyAct::More),
        _ => None,
    }
}

/// Whether `f` is "creatures you control", among permanents.
fn your_creatures(f: &Filter) -> bool {
    fn leaves<'a>(f: &'a Filter, out: &mut Vec<&'a Filter>) {
        match f {
            Filter::AllOf(fs) => fs.iter().for_each(|f| leaves(f, out)),
            Filter::Permanent => {}
            f => out.push(f),
        }
    }
    let mut parts = Vec::new();
    leaves(f, &mut parts);
    let (creature, you) = (
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    );
    parts.len() == 2 && parts.contains(&&creature) && parts.contains(&&you)
}

/// The counters on the replacement's permanent, its power, or the creatures you control.
fn number(n: &Value) -> Option<BodyNumber> {
    match filter::number(n).ok()? {
        Num::Count(s) => match *s {
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                ref filter,
            } => your_creatures(filter).then_some(BodyNumber::Creatures),
            _ => None,
        },
        Num::Expr(e) => match *e {
            Expr::Of(Prop::Power, ObjRef::Source) => Some(BodyNumber::Power),
            Expr::CountersOn(Some(k), ObjRef::Source) => Some(BodyNumber::Counters(k)),
            _ => None,
        },
        _ => None,
    }
}

/// One instruction after the change; `result` is the number the change's result has.
pub(super) fn step(i: &Value, result: Option<i64>) -> Option<BodyStep> {
    if kind(i) != Some("Effect") {
        return None;
    }
    let op = field(args(i), "operation");
    let a = args(op);
    let (act, n) = match kind(op)? {
        "PutCounters" => {
            let p = only(field(a, "placements"))?;
            (BodyAct::Put(counters(p)?, on(p)?), field(p, "amount"))
        }
        "RemoveCounters" => {
            let p = only(field(a, "removals"))?;
            let you = filter::player_ref(field(p, "player")).ok()? == PlayerRef::You;
            let n = field(p, "amount").get("Count")?.get("Exactly")?;
            (BodyAct::Remove(counters(p)?, on(p)?), you.then_some(n)?)
        }
        "Mill" => (BodyAct::Mill(who(field(a, "players"))?), field(a, "amount")),
        "Destroy" if destroys_it(a) => return Some(one(BodyAct::Destroy)),
        "Move" if shuffled_in(a) => return Some(one(BodyAct::ShuffleIn)),
        "Move" => {
            let (of, n) = top_exiled(a)?;
            (BodyAct::ExileTop(of), n)
        }
        "CreateTokens" => {
            let made = only(field(a, "tokens"))?;
            (you(a) && plain_entry(field(a, "entry"))).then_some(())?;
            let token = replace::change_token(made, PlayerRef::You).ok()?;
            (BodyAct::Tokens(token), field(made, "amount"))
        }
        "Draw" if dealer(field(a, "players")) => (BodyAct::DealerDraws, field(a, "amount")),
        "Draw" => (you(a).then_some(BodyAct::Draw)?, field(a, "amount")),
        "GainLife" => (you(a).then_some(BodyAct::GainLife)?, field(a, "amount")),
        _ => return None,
    };
    let (times, fixed, prevented) = count(n, result)?;
    // No card says how a fixed number of cards goes with damage of several sources at one time.
    let moves = matches!(act, BodyAct::Mill(_) | BodyAct::ExileTop(_));
    (!moves || fixed == 0).then_some(BodyStep {
        act,
        times,
        fixed,
        prevented,
    })
}

/// Whether `a`, the arguments of a `Destroy`, destroy what the damage would be dealt to, which may regenerate.
fn destroys_it(a: &Value) -> bool {
    let it = field(a, "objects");
    kind(it) == Some("One")
        && kind(args(it)) == Some("EventSubject")
        && matches!(field(a, "regeneration"), Value::Bool(true))
}

/// One instruction behind a move that goes to exile instead (CR 614.6); `moved` is the number the move's
/// result has. "That creature's power" is the "that much" of the step (CR 608.2h).
pub(super) fn step_behind(i: &Value, moved: Option<i64>) -> Option<BodyStep> {
    if kind(i) != Some("Effect") {
        return None;
    }
    let op = field(args(i), "operation");
    let a = args(op);
    if kind(op) == Some("ModifyEvent") {
        // "Exile it with a counter on it".
        let p = field(a, "change").get("AddCounters")?;
        let k = counter::object_kind(field(p, "kind")).ok()?;
        return Some(BodyStep {
            times: 0,
            fixed: constant(field(p, "amount"))?,
            ..one(BodyAct::Put(k, BodyOn::Affected))
        });
    }
    if kind(op) == Some("PutCounters")
        && let Some(p) = only(field(a, "placements"))
    {
        if in_exile(field(p, "recipients")) {
            return Some(BodyStep {
                times: 0,
                fixed: constant(field(p, "amount"))?,
                ..one(BodyAct::Put(counters(p)?, BodyOn::Affected))
            });
        }
        if its_power(field(p, "amount"), moved) && on(p) == Some(BodyOn::Source) {
            return Some(one(BodyAct::Put(counters(p)?, BodyOn::Source)));
        }
    }
    // A token made behind an exile is a rider of the move itself (`gx_prog::repl::routine::EXILE_RIDER`).
    let here = |s: &BodyStep| {
        s.times == 0
            && !matches!(
                s.act,
                BodyAct::Put(_, BodyOn::Affected) | BodyAct::Tokens(_)
            )
    };
    step(i, None).filter(here)
}

/// Anything else that `rest` has done behind a move that goes to exile instead, as a text the replacement's
/// controller follows once for each object that moves (CR 614.6). It may name the card in exile; a text that
/// reads what the object was, or how many there were, is not read. `moved` is the number the move's result has.
pub(super) fn text_behind(rest: &[Value], moved: Option<i64>) -> Option<BodyStep> {
    let whole = Value::Obj(vec![("instructions".into(), Value::Arr(rest.to_vec()))]);
    let copy = of_the_moved(&whole, moved)?;
    let since = crate::fields::mark();
    let body = super::evsubj::beside(|| super::ability::body(Some(&copy), Vec::new())).ok()?;
    crate::fields::read_rewritten(since, &whole, &copy);
    Some(BodyStep {
        times: 0,
        fixed: 1,
        ..one(BodyAct::Run(Box::new(body)))
    })
}

/// `v` with the card a move put into exile named as what an ability has beside its event's objects, and with
/// a reflexive trigger of that move put wherever it is reached; `None` where it reads more of the event.
fn of_the_moved(v: &Value, moved: Option<i64>) -> Option<Value> {
    if in_exile_query(v) {
        return Some(Value::Obj(vec![(
            "kind".into(),
            Value::Str("EventStackObject".into()),
        )]));
    }
    let each = |v: &Value| of_the_moved(v, moved);
    match v {
        Value::Obj(all) => {
            let of_event = [
                "EventSubject",
                "EventDestination",
                "EventAmount",
                "Recorded",
            ];
            if kind(v).is_some_and(|k| of_event.contains(&k)) {
                return None;
            }
            let out = (all.iter()).map(|(k, v)| Some((k.clone(), each(v)?)));
            let out = Value::Obj(out.collect::<Option<_>>()?);
            if kind(v) != Some("ReflexiveTrigger") {
                return Some(out);
            }
            // One that has a target of its own is not read (CR 603.12).
            let targets = field(field(args(v), "announcement"), "targets").arr();
            let of_it = moved.is_some()
                && field(args(v), "performed").int() == moved
                && targets.is_none_or(<[_]>::is_empty);
            of_it.then(|| super::lanes::m1_t12::waits_for_nothing(&out, None))
        }
        Value::Arr(all) => Some(Value::Arr(
            all.iter().map(each).collect::<Option<Vec<_>>>()?,
        )),
        other => Some(other.clone()),
    }
}

/// Whether `on` is the one card where the replaced move put it, in exile.
fn in_exile(on: &Value) -> bool {
    kind(on) == Some("Objects") && kind(args(on)) == Some("One") && in_exile_query(args(args(on)))
}

/// Whether `query` is the one card where the replaced move put it, in exile.
fn in_exile_query(query: &Value) -> bool {
    let of = args(query);
    let place = args(field(of, "objects"));
    kind(query) == Some("Query")
        && field(of, "index").int() == Some(0)
        && kind(field(of, "objects")) == Some("InZone")
        && field(place, "zone").str() == Some("Exile")
        && kind(field(place, "objects")) == Some("One")
        && kind(args(field(place, "objects"))) == Some("EventDestination")
}

/// Whether `n` is the power of what the move of number `moved` took, as it last was.
fn its_power(n: &Value, moved: Option<i64>) -> bool {
    let a = args(n);
    let of = field(a, "object");
    kind(n) == Some("ObjectProperty")
        && field(a, "property").str() == Some("Power")
        && field(a, "information").str() == Some("CurrentOrLastKnown")
        && kind(of) == Some("Recorded")
        && field(args(of), "by").is_null()
        && moved.is_some()
        && field(args(of), "result").int() == moved
}

/// How many: for each 1 damage, and whatever the damage; and whether that is the damage prevented.
fn count(n: &Value, result: Option<i64>) -> Option<(u8, u8, bool)> {
    if kind(n) == Some("Constant") {
        let n = u8::try_from(args(n).int()?).ok()?;
        return (n > 0).then_some((0, n, false));
    }
    if much(n, result) == Some(Much::Prevented) {
        return Some((1, 0, true));
    }
    times(n).map(|n| (n, 0, false))
}

fn only(list: &Value) -> Option<&Value> {
    match list.arr()? {
        [one] => Some(one),
        _ => None,
    }
}

/// The counter kind of the placement or removal `p` that nobody chooses.
fn counters(p: &Value) -> Option<gx_ir::effect::Counter> {
    field(p, "selection").is_null().then_some(())?;
    counter::object_kind(field(p, "kind")).ok()
}

/// The one object the placement or removal `p` is about.
fn on(p: &Value) -> Option<BodyOn> {
    let on = field(p, "recipients");
    if kind(on) != Some("Objects") {
        return None;
    }
    match filter::set(args(on)).ok()? {
        ObjSet::One(ObjRef::Source) => Some(BodyOn::Source),
        ObjSet::EventGroup | ObjSet::One(ObjRef::EventSubject) => Some(BodyOn::Affected),
        _ => None,
    }
}

/// Whether the replacement's controller does the operation of arguments `a`.
fn you(a: &Value) -> bool {
    who(field(a, "players")) == Some(BodyOn::You)
}

/// The one player of the set `p`.
fn who(p: &Value) -> Option<BodyOn> {
    match filter::player_set(p).ok()? {
        PlayerSet::One(PlayerRef::You) => Some(BodyOn::You),
        PlayerSet::One(PlayerRef::EventSubject) => Some(BodyOn::Affected),
        _ => None,
    }
}

/// Whether `p` is the controller of the source of the damage.
fn dealer(p: &Value) -> bool {
    let of = args(args(p));
    kind(p) == Some("One")
        && kind(args(p)) == Some("ControllerOf")
        && kind(of) == Some("Damage")
        && args(of).str() == Some("Source")
}

/// "Its owner shuffles it into their library" of what the damage would be dealt to.
fn shuffled_in(a: &Value) -> bool {
    let to = field(field(a, "destination"), "Library");
    let arrival = field(to, "arrival");
    let of = field(a, "objects");
    kind(of) == Some("One")
        && kind(args(of)) == Some("EventSubject")
        && empty(field(a, "qualifiers"))
        && field(to, "position").str() == Some("Shuffled")
        && field(to, "order").str() == Some("DestinationDefault")
        && empty(field(arrival, "counters"))
        && empty(field(arrival, "states"))
}

/// "Exile the top N cards of that player's library": whose, and how many.
fn top_exiled(a: &Value) -> Option<(BodyOn, &Value)> {
    let take = field(a, "objects");
    let from = field(args(take), "objects");
    let exile = field(field(a, "destination"), "Exile");
    let arrival = field(exile, "arrival");
    let plain = kind(take) == Some("Take")
        && field(args(take), "from").str() == Some("Top")
        && kind(from) == Some("Zone")
        && field(args(from), "kind").str() == Some("Card")
        && kind(field(args(from), "filter")) == Some("Any")
        && empty(field(a, "qualifiers"))
        && empty(field(arrival, "counters"))
        && empty(field(arrival, "states"))
        && field(exile, "visibility").str() == Some("FaceUp");
    plain.then_some(())?;
    let scope = field(args(from), "scope").get("Players")?;
    (field(scope, "zone").str() == Some("Library")).then_some(())?;
    Some((who(field(scope, "players"))?, field(args(take), "count")))
}

fn empty(list: &Value) -> bool {
    list.arr().is_some_and(<[Value]>::is_empty)
}

/// Tokens that enter with nothing said about it.
fn plain_entry(e: &Value) -> bool {
    field(e, "controller").is_null()
        && empty(field(e, "counters"))
        && empty(field(e, "states"))
        && matches!(field(e, "tapped"), Value::Bool(false))
}
