//! `gx-front::lower::lanes::evsubj_ref`: a trigger's intervening "if" about the object its event is
//! about (CR 603.4). The object itself, named in the trigger's body, is `filter::obj_ref`'s.
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | an intervening "if" about the event's object, `ObjectMatches(EventSubject, f)`, on an enters, a turned-face-up, an attacks, a cast, a land-played, a loss-of-control or a leaves-the-battlefield trigger ([`moment`]) | `f` conjoined onto the event's `objects` (tested when the event occurs), and the body wrapped in an `If` that tests the object again on resolution ([`retest`], [`left_retest`]) | 603.4, 603.10a, 608.2h, 208.1 |
//! | an intervening "if you're the defending player" on an attacks trigger ([`defended`]) | a test of the source's controller on the event, and the body in an `If` that asks the player again | 508.5, 603.4 |
//! | an intervening "if there are at least N other ..." than the event's object, on an enters trigger whose event asks no less of the object ([`others`], [`beside`]) | a test on the event for N + 1 of the set, and the body in an `If` that counts the set without the object | 603.4, 608.2h |
//!
//! "If you cast it" on such a trigger is [`Filter::WasCast`] where the event already names your
//! object (CR 601.2a); elsewhere it is refused.
//!
//! The compiler reads the reference as the one member of the trigger's event
//! group (`routine::evmember`): a live member now, a member that left as it
//! last existed. Each compile site that takes it says so; the others keep
//! `engine:event subject`.

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::triggered as shared_triggered;
use crate::lower::filter::filter as lower_filter;
use crate::lower::{args, kind, shape};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, Prop, Relation};
use gx_ir::flow::Cond;
use gx_ir::arith::Expr;
use gx_ir::value::{Cmp, Value as Num};

/// This lane's hook: a trigger's intervening "if" on its subject.
pub const HOOKS: Hooks = Hooks {
    triggered: Some(triggered),
    ..Hooks::NONE
};

/// When the event's object is asked about, which settles how the "if" is tested again.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Moment {
    /// It is on the battlefield as the ability triggers, and may change before the ability
    /// resolves: the whole "if" is tested again.
    Here,
    /// It left the battlefield: what it was as it last existed never changes (CR 603.10a,
    /// 608.2h), so only a comparison with another object is tested again.
    Left,
}

/// The moment of the event `ev`, `None` for an event this lane does not take. Of an "A or B"
/// event every alternative is one it takes (`lower::anyof` lowers each as its own ability).
fn moment(ev: &Value) -> Option<Moment> {
    let [(k, a)] = ev.obj()? else { return None };
    let is = |m: &str, v: &str| a.get(m).and_then(Value::str) == Some(v);
    match k.as_str() {
        "ZoneChange" if is("to", "Battlefield") => Some(Moment::Here),
        "ZoneChange" if is("from", "Battlefield") => Some(Moment::Left),
        "Player" if is("event", "EntersUnderControl") => Some(Moment::Here),
        // CR 603.4: a spell can change, or be countered, before the ability resolves; so can a land.
        "Spell" if is("event", "Cast") => Some(Moment::Here),
        "Player" if is("event", "PlaysLand") || is("event", "LosesControl") => Some(Moment::Here),
        "Object" if is("event", "TurnsFaceUp") || is("event", "Attacks") => Some(Moment::Here),
        "AnyOf" => {
            let all = a.arr()?.iter().map(moment).collect::<Option<Vec<_>>>()?;
            all.first().copied()
        }
        _ => None,
    }
}

/// The filter of an intervening `ObjectMatches(EventSubject, f)`, `None` for any other
/// condition. A test for a counter of any kind is `counter::had_any`'s.
pub(super) fn subject_filter(ii: &Value) -> Option<&Value> {
    if kind(ii) != Some("ObjectMatches")
        || kind(args(ii).get("object")?) != Some("EventSubject")
        || crate::lower::counter::had_any(args(ii))
    {
        return None;
    }
    args(ii).get("filter")
}

/// The filter of the objects `event` is about: a zone change or a turning face up, once each
/// turn or not.
fn objects_of(event: &mut TriggerEvent) -> Option<&mut Filter> {
    match event {
        TriggerEvent::OnceEachTurn(e) | TriggerEvent::OnceEver(e) => objects_of(e),
        TriggerEvent::ZoneChange { objects, .. }
        | TriggerEvent::PlaysLand { objects, .. }
        | TriggerEvent::ControlChange { objects, .. } => Some(objects),
        TriggerEvent::Cast { spells, .. } => Some(spells),
        TriggerEvent::TurnedFaceUp(objects) | TriggerEvent::Attacks(objects) => Some(objects),
        _ => None,
    }
}

/// The event's object in an intervening "if" (CR 603.4): tested as the event occurs, as a test on
/// the event's objects, and again on resolution with the object as it is, or as it last existed
/// (CR 608.2h), as `evolve` does (`lower::mech::kw3::kw4`).
fn triggered(x: &Value, ev: &Value) -> Answer<Ability> {
    let test = x.get("intervening_if")?;
    let at = moment(ev)?;
    let rest = || {
        let null = |(k, v): &(String, Value)| {
            let v = if k == "intervening_if" { Value::Null } else { v.clone() };
            (k.clone(), v)
        };
        Some(shared_triggered(&Value::Obj(x.obj()?.iter().map(null).collect()), ev))
    };
    if let Some(f) = subject_filter(test) {
        // How a spell was cast is another reader's: what was paid for it never changes.
        if ev.get("Spell").is_some() && crate::fields::attempt(|| lower_filter(f).ok()).is_none() {
            return None;
        }
        return Some(tested(f, at, rest()?));
    }
    if is_defended(test) {
        return Some(rest()?.and_then(defended));
    }
    let (set, n) = others(test).filter(|_| at == Moment::Here)?;
    Some(beside(&set, n, rest()?))
}

/// The set and the number of "if there are at least `n` other" than the event's object: a count of
/// a battlefield set without it, at least a constant. `None` for any other condition.
fn others(test: &Value) -> Option<(Value, i32)> {
    let (is, a) = (|v: &Value, k: &str| kind(v) == Some(k), args(test));
    let t = a.get("test").filter(|t| is(test, "Compare") && is(t, "Compare"))?;
    let n = args(t).get("value").filter(|n| is(n, "Constant"))?;
    if args(t).get("comparison").and_then(Value::str) != Some("GreaterOrEqual") {
        return None;
    }
    let set = args(a.get("left").filter(|l| is(l, "CountObjects"))?);
    let n = i32::try_from(args(n).int()?).ok()?;
    if is(set, "Difference") {
        let out = args(set).get("excluding").filter(|o| is(o, "One"))?;
        return is(args(out), "EventSubject").then(|| args(set).get("objects").cloned())?.map(|s| (s, n));
    }
    let it = |f: &Value| is(f, "Not") && is(args(f), "SameObject") && is(args(args(f)), "EventSubject");
    let f = args(set).get("filter").filter(|f| is(set, "Zone") && is(f, "AllOf"))?;
    let (out, rest): (Vec<_>, Vec<_>) = args(f).arr()?.iter().cloned().partition(it);
    let mut all = set.clone();
    let slot = body_filter(&mut all)?;
    *slot = Value::Arr(rest);
    (out.len() == 1).then_some((all, n))
}

/// The members of the `AllOf` that filters the `Zone` set `set`.
fn body_filter(set: &mut Value) -> Option<&mut Value> {
    use crate::lower::total_word::field_mut;
    field_mut(field_mut(field_mut(set, "args")?, "filter")?, "args")
}

/// The filters that all hold when `f` does.
fn members(f: &Filter) -> Vec<&Filter> {
    match f {
        Filter::AllOf(xs) => xs.iter().flat_map(members).collect(),
        Filter::Any | Filter::Permanent => Vec::new(),
        f => vec![f],
    }
}

/// The ability `rest`, lowered without its "if", that triggers and does something only if there are
/// at least `n` of `set` beside its event's object (CR 603.4). The object is one of the set as the
/// event occurs, since the event asks no less of it than the set does: then the set has one more.
fn beside(
    set: &Value,
    n: i32,
    rest: Result<Ability, crate::lower::Refusal>,
) -> Result<Ability, crate::lower::Refusal> {
    let set = crate::lower::filter::set(set)?;
    let Ability::Triggered { mut event, mut body } = rest? else {
        return Err(shape("event subject condition"));
    };
    let ObjSet::Zone { zone, players: None, filter } = &set else {
        return Err(shape("event subject condition"));
    };
    let of = objects_of(&mut event).ok_or_else(|| shape("event subject condition"))?;
    let known = members(of);
    if !members(filter).iter().all(|f| known.contains(f))
        || matches!(body.effects.first(), Some(Effect::Intervening(_)))
    {
        return Err(shape("event subject condition"));
    }
    let count = |s: ObjSet, n| Cond::Compare(Num::Count(Box::new(s)), Cmp::Ge, Num::Fixed(n));
    let it = Filter::Not(Box::new(Filter::SameObject(ObjRef::EventSubject)));
    let beside = ObjSet::Zone {
        zone: *zone,
        players: None,
        filter: Filter::AllOf(vec![filter.clone(), it]),
    };
    let mut then = std::mem::take(&mut body.effects);
    // Scoped wrong lowering (CR 603.4): the test on resolution is dropped.
    if !crate::toggle::on("subject-if-not-retested") {
        then = vec![Effect::If { cond: count(beside, n), then, otherwise: Vec::new() }];
    }
    // Scoped wrong lowering (CR 603.4): the object is one of the "other" ones.
    let more = i32::from(!crate::toggle::on("subject-is-one-of-the-others"));
    then.insert(0, Effect::Intervening(Cond::OnEvent(Box::new(count(set, n + more)))));
    body.effects = then;
    Ok(Ability::Triggered { event, body })
}

/// The ability `rest`, lowered without its "if", with the "if" `f` about its event's object.
fn tested(
    f: &Value,
    at: Moment,
    rest: Result<Ability, crate::lower::Refusal>,
) -> Result<Ability, crate::lower::Refusal> {
    // "If you cast it": the fact has no caster, so it stands only beside "your object" below.
    let by_you = crate::lower::cast_filter::cast_by_you(f);
    let f = if by_you {
        Filter::WasCastByYou
    } else {
        lower_filter(f)?
    };
    let again = match at {
        Moment::Here => Some(retest(&f)?),
        Moment::Left => left_retest(&f)?,
    };
    let Ability::Triggered { mut event, mut body } = rest? else {
        return Err(shape("event subject condition"));
    };
    if matches!(body.effects.first(), Some(Effect::Intervening(_))) {
        return Err(shape("event subject beside another intervening if"));
    }
    let objects = objects_of(&mut event).ok_or_else(|| shape("event subject condition"))?;
    // CR 601.2a, 110.2a: no effect that is lowered takes a spell, or a permanent as it enters (once
    // one is, this line is wrong and "you cast" needs the caster), so a permanent that entered
    // under your control and was cast is one you cast. It is not asked again who
    // controls it: a permanent taken after it entered is still one you cast (CR 603.4).
    if by_you && !members(objects).contains(&&Filter::Controller(Relation::You)) {
        return Err(shape("cast by you of another's object"));
    }
    // Scoped wrong lowering (CR 603.4): the test on resolution is dropped.
    if let Some(cond) = again.filter(|_| !crate::toggle::on("subject-if-not-retested")) {
        body.effects = vec![Effect::If {
            cond,
            then: std::mem::take(&mut body.effects),
            otherwise: Vec::new(),
        }];
    }
    // Scoped wrong lowering (CR 603.4): the test when the event occurs is dropped.
    if !crate::toggle::on("subject-if-not-tested-at-event") {
        *objects = Filter::AllOf(vec![std::mem::replace(objects, Filter::Any), f]);
    }
    Ok(Ability::Triggered { event, body })
}

/// Whether the intervening "if" `test` asks that you be the defending player for the attacker the
/// event is about (CR 508.5).
fn is_defended(test: &Value) -> bool {
    crate::lower::players::took::is_you(test).is_some_and(|who| {
        kind(who) == Some("DefendingPlayerOf") && kind(args(who)) == Some("EventSubject")
    })
}

/// The triggered ability `a` under "if you're the defending player" (CR 603.4, 508.5): you control
/// its source as the creature attacks, so that is asked of the source's controller; as it resolves
/// you may not any more, so the player is asked (`players::took`).
fn defended(a: Ability) -> Result<Ability, crate::lower::Refusal> {
    let Ability::Triggered { event, mut body } = a else {
        return Err(shape("event subject condition"));
    };
    if matches!(body.effects.first(), Some(Effect::Intervening(_))) {
        return Err(shape("event subject beside another intervening if"));
    }
    let theirs = Filter::Controller(Relation::DefendingPlayerOf(ObjRef::EventSubject));
    let asked = Cond::Is(ObjRef::Source, theirs);
    let then = std::mem::take(&mut body.effects);
    // Scoped wrong lowering (CR 603.4): the test when the event occurs is dropped.
    if !crate::toggle::on("subject-if-not-tested-at-event") {
        body.effects.push(Effect::Intervening(Cond::OnEvent(Box::new(asked))));
    }
    // Scoped wrong lowering (CR 603.4): the test on resolution is dropped.
    if crate::toggle::on("subject-if-not-retested") {
        body.effects.extend(then);
        return Ok(Ability::Triggered { event, body });
    }
    let defends = Cond::Kept(PlayerRef::DefendingPlayerOf(ObjRef::EventSubject));
    body.effects.extend([
        Effect::KeepPlayer(PlayerRef::You),
        Effect::If {
            cond: defends,
            then,
            otherwise: Vec::new(),
        },
    ]);
    Ok(Ability::Triggered { event, body })
}

/// The triggered ability `a` with its body under the test `f` of the event's object, made on
/// resolution (CR 603.4) with the object as it last existed (CR 608.2h).
pub(super) fn tested_again(a: Ability, f: &Value) -> Result<Ability, crate::lower::Refusal> {
    let Ability::Triggered { event, mut body } = a else {
        return Err(shape("event subject outside a trigger"));
    };
    body.effects = vec![Effect::If {
        cond: retest(&lower_filter(f)?)?,
        then: std::mem::take(&mut body.effects),
        otherwise: Vec::new(),
    }];
    Ok(Ability::Triggered { event, body })
}

/// The comparison `p cmp n` of the event's object: read of the one-member event group, which
/// holds a member that left as it last existed (CR 608.2h).
fn compared(p: Prop, cmp: Cmp, n: &Num) -> Cond {
    let of = Num::Expr(Box::new(Expr::Sum(p, ObjSet::EventGroup)));
    Cond::Compare(of, cmp, n.clone())
}

/// The resolution test of the subject filter `f` for an object that was on the battlefield as
/// the ability triggered.
fn retest(f: &Filter) -> Result<Cond, crate::lower::Refusal> {
    let all = |xs: &[Filter]| xs.iter().map(retest).collect::<Result<_, _>>();
    Ok(match f {
        Filter::Compare(p, cmp, n) => compared(*p, *cmp, n),
        Filter::AllOf(xs) => Cond::All(all(xs)?),
        Filter::AnyOf(xs) => Cond::Any(all(xs)?),
        // CR 201.2a, 301.5: what it has in common with a set is asked anew, one set at a time, and so
        // is what it is attached to.
        f if own(f) || shares(f) || matches!(f, Filter::AttachedToMatching(_)) => {
            Cond::EventSubjectIs(f.clone())
        }
        _ => return Err(shape("event subject condition")),
    })
}

/// Whether `f` asks if the object has something in common with an object of a set, or has nothing.
fn shares(f: &Filter) -> bool {
    match f {
        Filter::Not(x) => shares(x),
        Filter::SharesWithSet(..) | Filter::SharesWithOther(..) => true,
        _ => false,
    }
}

/// The resolution test of the subject filter `f` for an object that left: `None` when `f` asks
/// only what the object itself was. A comparison with a number that may change is tested again.
fn left_retest(f: &Filter) -> Result<Option<Cond>, crate::lower::Refusal> {
    match f {
        Filter::Compare(_, _, Num::Fixed(_)) => Ok(None),
        Filter::Compare(p, cmp, n) => Ok(Some(compared(*p, *cmp, n))),
        f if own(f) => Ok(None),
        _ => Err(shape("event subject condition")),
    }
}

/// Whether `f` asks only about the object itself: its types, colours, keywords and counters,
/// and whether an Aura or an Equipment is attached to it.
fn own(f: &Filter) -> bool {
    match f {
        Filter::AllOf(xs) | Filter::AnyOf(xs) => xs.iter().all(own),
        Filter::Not(x) => own(x),
        Filter::Compare(_, _, Num::Fixed(_))
        | Filter::WasCast
        | Filter::WasCastByYou
        | Filter::Type(_)
        | Filter::Supertype(_)
        | Filter::Subtype(_)
        | Filter::Colour(_)
        | Filter::Colourless
        | Filter::Multicoloured
        | Filter::Keyword(_)
        | Filter::HasFamily(_)
        | Filter::Token
        | Filter::Enchanted
        | Filter::Equipped
        | Filter::Counters { value: Num::Fixed(_), .. } => true,
        Filter::CombatHistory(h) => h.with.is_none(),
        _ => false,
    }
}
