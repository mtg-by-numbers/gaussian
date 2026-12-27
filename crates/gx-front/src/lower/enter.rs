//! `gx-front::lower::enter`: the enter lowering family: a permanent's replacement effects on how it enters (CR 614.1c, 614.1d, 614.12).
//!
//! A `Replacement` whose `active` is `SourceEntering`, whose event is
//! `Enter` of the source itself (`SameObject(Source)`), and whose body is
//! only `ModifyEvent` effects that set it tapped or add counters lowers to
//! `Ability::Enter` ([`gx_ir::enter::Entry`]): the permanent's own entry
//! modifiers, a self-replacement (CR 614.12). A counter amount is a
//! constant, the X its spell was cast with (CR 107.3m), a count of the cards
//! of a graveyard its controller owns (CR 122.6), a count of the permanents of
//! a battlefield set (a grant's amount may also read the granting permanent: its toughness or its counters, `own`), or the greatest power among them (CR 614.12, 208.1) or the sum of two counts (`sums`).
//!
//! A `SourceEntering` replacement whose one instruction is `ModifyEvent` of the
//! entry state `Prepared` lowers to `Ability::EntersPrepared` (CR 723.3a,
//! 614.1c).
//!
//! A body that is one `If` whose `then` only sets it tapped and that has no
//! `otherwise` ("enters tapped unless you control ...", CR 614.1c, 608.2c)
//! lowers its condition with `flow::condition` into `Entry::tapped_if`. One
//! whose `then` only adds counters (a kicked object entering with extra
//! +1/+1 counters, CR 702.33d; the raid form, CR 508.1)
//! lowers each amount to [`Num::When`] of the condition. Any other `If`
//! refuses `shape:enter condition`.
//!
//! A `Replacement` whose `active` is `Battlefield`, whose event is `Enter` of
//! objects other than `SameObject(Source)`, and whose body is one `Effect`
//! `ModifyEvent` `AddCounters` lowers to `Ability::Enter` with one
//! [`gx_ir::enter::Grant`]: `who` with `Not(SameObject(Source))` dropped from
//! a top-level `AllOf`, `counter`, and `amount` as a constant `1..=255` or a
//! `CountObjects` of a `Zone` `Permanent` `Shared Battlefield` set with
//! `Not(SameObject(EventSubject))` dropped (CR 614.1c, 614.12). Other
//! battlefield replacements return `None` and keep their census kind refusals.
//!
//! A body whose instruction is one `ChooseValue` of a `CreatureType` or a
//! `Color` by its controller (count exactly one, no exceptions; a colour's
//! options none, any colour or one colour other than a named one) lowers to [`Entry::choose`]: the permanent's
//! controller chooses as it enters (CR 614.1c, 614.12, 205.3m, 105.1), and
//! the abilities that read "the chosen type" read it (CR 607.2). The family
//! also owns the readers' kinds: the `Chosen` filter leaf (`filter::filter`
//! lowers it to `Filter::ChosenType` or `Filter::ChosenColour`).
//!
//! A body of one optional `PayCost` of revealing one card passing a filter from
//! the controller's hand, then an `If` of `Not(PaymentChosen)` that sets it
//! tapped (a reveal land; CR 614.1c, 614.12, 701.20a, 118.12), lowers to
//! `Entry::reveal`: the test that such a card is in the hand. The engine asks
//! the controller only when one is, shows the card to every player when they
//! reveal and taps the land when they decline or hold none.
//!
//! A body of one `Optional` of its controller whose instructions are `ModifyEvent` of the entry
//! change `CopyOf` (no exception but "it has haste", a permanent on the battlefield, no duration but
//! until end of turn), and then maybe `SetTapped`, lowers to [`Entry::copy`]: it may enter as a copy
//! of a permanent that passes the filter (CR 614.1c, 614.12, 707.2, 707.9a). Another exception, zone
//! or duration refuses `shape:enter copy exceptions`, `shape:enter copy zone`, `shape:enter copy until`.
//!
//! Refused by name: a condition of another shape (`shape:enter condition`), a payment
//! (`shape:enter payment`), a choice of another shape (`shape:enter choice`), any other
//! counter amount (`shape:enter counter amount`) and any other grant shape
//! (`shape:entry grant`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

mod escaped;
mod haste;
mod own;
mod price;
mod sums;
use sums::{counts_own_yard, on_battlefield};

use super::{Refusal, args, filter, flow, kind, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::arith::{Expr, History};
use gx_ir::effect::Counter;
use gx_ir::enter::{Choose, CopyEntry, Entry, Grant};
use gx_ir::filter::{Colour, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Cmp;
use gx_ir::value::Value as Num;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "Ability::Replacement",
    "ReplacementActive::SourceEntering",
    "ReplacementEvent::Enter",
    "Operation::ModifyEvent",
    "EventChange::SetTapped",
    "EventChange::AddCounters",
    // "Enters prepared" (CR 723.3a, 614.1c).
    "EventChange::Entry",
    "BattlefieldState::Prepared",
    // "Escapes with counters" (CR 702.138c): the event's escaped state.
    "ObjectState::Escaped",
    // The optional enter-as-a-copy choice (CR 614.1c, 707.2).
    "BattlefieldState::CopyOf",
    "Instruction::Optional",
    // The X of the spell the permanent was (CR 107.3m); lowered to `Num::X`
    // by `filter::number` and checked at compile time per site.
    "Expr::CastX",
    // The entry choice (CR 614.1c) and the filter leaf that reads it (CR 607.2).
    "Operation::ChooseValue",
    "ValueKind::CreatureType",
    "ValueKind::Color",
    "ChoiceCount::Exactly",
    "ObjectFilter::Chosen",
    // "Choose a colour": the option of any colour.
    "Operand::Term[ChoosableColor/AnyColor]",
    // The reveal-land payment (CR 701.20a, 118.12).
    "CostPart::Reveal",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "enter/19";

/// The ability a `Replacement` ability's arguments `x` lower to, or `None`
/// for today's `Ability::Replacement` refusal (`super::ability::ability`).
pub fn ability(x: &Value) -> Option<Result<Ability, Refusal>> {
    match x.get("active").and_then(Value::str) {
        Some("SourceEntering") if enters_prepared(x) => Some(Ok(Ability::EntersPrepared)),
        Some("SourceEntering") => Some(entry(x).map(|e| Ability::Enter(Box::new(e)))),
        Some("Battlefield") => {
            let grants = match grant_parts(x) {
                Some((objects, add)) => grant(objects, add).map(|g| vec![g]),
                None => grants_by_kind(x)?,
            };
            Some(grants.map(|grants| {
                Ability::Enter(Box::new(Entry {
                    grants,
                    ..Entry::default()
                }))
            }))
        }
        _ => None,
    }
}

/// The `(objects, add_counters)` of a battlefield entry grant, or `None` when
/// the replacement is not an `Enter` of other objects with one `ModifyEvent`
/// `AddCounters` instruction.
fn grant_parts(x: &Value) -> Option<(&Value, &Value)> {
    let ev = x.get("event");
    if own_entering(ev) {
        return None;
    }
    let objects = ev?.get("Enter")?.get("objects")?;
    let [i] = x
        .get("body")
        .and_then(|b| b.get("instructions"))
        .and_then(Value::arr)?
    else {
        return None;
    };
    if kind(i) != Some("Effect") {
        return None;
    }
    let op = args(i).get("operation")?;
    if kind(op) != Some("ModifyEvent") {
        return None;
    }
    let add = args(op).get("change")?.get("AddCounters")?;
    Some((objects, add))
}

/// "... enters with one counter on it if [test]. Otherwise, it enters with three" (CR 614.1c,
/// 614.12): a body of `If`s that each test the entering object and add counters is one grant for
/// each, over the objects that pass its test too. `None` for any other body.
fn grants_by_kind(x: &Value) -> Option<Result<Vec<Grant>, Refusal>> {
    let ev = x.get("event");
    if own_entering(ev) {
        return None;
    }
    let objects = ev?.get("Enter")?.get("objects")?;
    let parts = x.get("body")?.get("instructions")?.arr()?;
    let mut grants = Vec::with_capacity(parts.len());
    for i in parts {
        let a = args(i);
        let empty = |b: &Value| {
            b.get("instructions")
                .and_then(Value::arr)
                .is_none_or(<[_]>::is_empty)
        };
        let test = a.get("condition")?;
        let on_it = kind(args(test).get("object")?) == Some("EventSubject");
        if kind(i) != Some("If")
            || kind(test) != Some("ObjectMatches")
            || !on_it
            || !a.get("otherwise").is_none_or(empty)
        {
            return None;
        }
        let [one] = a.get("then")?.get("instructions")?.arr()? else {
            return None;
        };
        let op = args(one).get("operation")?;
        if kind(one) != Some("Effect") || kind(op) != Some("ModifyEvent") {
            return None;
        }
        let add = args(op).get("change")?.get("AddCounters")?;
        let that = match filter::filter(args(test).get("filter")?) {
            Ok(f) => f,
            Err(r) => return Some(Err(r)),
        };
        grants.push(grant(objects, add).map(|mut g| {
            g.who = match g.who {
                Filter::AllOf(mut all) => {
                    all.push(that);
                    Filter::AllOf(all)
                }
                who => Filter::AllOf(vec![who, that]),
            };
            g
        }));
    }
    (!grants.is_empty()).then(|| grants.into_iter().collect())
}

/// Whether `v` is `Not(SameObject(target))`.
fn is_not_same(v: &Value, target: &str) -> bool {
    kind(v) == Some("Not")
        && kind(args(v)) == Some("SameObject")
        && kind(args(args(v))) == Some(target)
}

/// Drops every `Not(SameObject(target))` atom from a top-level `AllOf`.
fn strip_not_same(v: &Value, target: &str) -> Value {
    if kind(v) != Some("AllOf") {
        return v.clone();
    }
    let Some(items) = args(v).arr() else {
        return v.clone();
    };
    let kept: Vec<Value> = items
        .iter()
        .filter(|item| !is_not_same(item, target))
        .cloned()
        .collect();
    Value::Obj(vec![
        ("kind".into(), Value::Str("AllOf".into())),
        ("args".into(), Value::Arr(kept)),
    ])
}

/// Lowers one battlefield entry grant (CR 614.1c, 614.12).
fn grant(objects: &Value, add: &Value) -> Result<Grant, Refusal> {
    let who = filter::filter(&strip_not_same(objects, "Source"))?;
    let k = counter(add.get("kind").unwrap_or(&Value::Null))?;
    let n = grant_amount(add.get("amount").unwrap_or(&Value::Null))?;
    Ok(Grant {
        who,
        counter: k,
        amount: n,
    })
}

/// A grant's counter amount: a constant `1..=255`, or `CountObjects` of a
/// `Zone` `Permanent` `Shared Battlefield` set with `Not(SameObject(EventSubject))`
/// dropped from a top-level `AllOf` (CR 614.12).
fn grant_amount(v: &Value) -> Result<Num, Refusal> {
    if let Some(n) = own::amount(v) {
        return n;
    }
    match kind(v) {
        Some("Constant") => args(v)
            .int()
            .filter(|n| (1..=255).contains(n))
            .and_then(|n| i32::try_from(n).ok())
            .map(Num::Fixed)
            .ok_or_else(|| shape("entry grant")),
        Some("CountObjects") => {
            let s = args(v);
            if kind(s) != Some("Zone") {
                return Err(shape("entry grant"));
            }
            let za = args(s);
            let is_bf = za.get("kind").and_then(Value::str) == Some("Permanent")
                && za
                    .get("scope")
                    .and_then(|sc| sc.get("Shared"))
                    .and_then(Value::str)
                    == Some("Battlefield");
            if !is_bf {
                return Err(shape("entry grant"));
            }
            let f = strip_not_same(za.get("filter").unwrap_or(&Value::Null), "EventSubject");
            let cleaned = Value::Obj(vec![
                ("kind".into(), Value::Str("Zone".into())),
                (
                    "args".into(),
                    Value::Obj(vec![
                        ("kind".into(), Value::Str("Permanent".into())),
                        (
                            "scope".into(),
                            Value::Obj(vec![("Shared".into(), Value::Str("Battlefield".into()))]),
                        ),
                        ("filter".into(), f),
                    ]),
                ),
            ]);
            Ok(Num::Count(Box::new(filter::set(&cleaned)?)))
        }
        // CR 500.4, 614.12: "for each creature that died under your control this turn".
        Some("EventHistory") => {
            super::lanes::m1p_history::amount(v).unwrap_or_else(|| Err(shape("entry grant")))
        }
        _ => Err(shape("entry grant")),
    }
}

/// Whether the `Replacement` arguments `x` are "this enters prepared" and
/// nothing else: the source's own `Enter`, one `ModifyEvent` whose change is the
/// entry state `Prepared` (CR 723.3a, 614.1c).
fn enters_prepared(x: &Value) -> bool {
    let ins = x
        .get("body")
        .and_then(|b| b.get("instructions"))
        .and_then(Value::arr)
        .unwrap_or(&[]);
    let [i] = ins else { return false };
    let op = args(i).get("operation").unwrap_or(&Value::Null);
    own_entering(x.get("event"))
        && kind(i) == Some("Effect")
        && kind(op) == Some("ModifyEvent")
        && args(op)
            .get("change")
            .and_then(|c| c.get("Entry"))
            .and_then(Value::str)
            == Some("Prepared")
}

/// Whether `ev` is `Enter` of the source itself (CR 614.1c).
pub(crate) fn own_entering(ev: Option<&Value>) -> bool {
    let objects = ev
        .and_then(|e| e.get("Enter"))
        .and_then(|e| e.get("objects"));
    objects.is_some_and(|o| kind(o) == Some("SameObject") && kind(args(o)) == Some("Source"))
}

mod day;

fn entry(x: &Value) -> Result<Entry, Refusal> {
    let escaped = escaped::entering(x.get("event"));
    if !own_entering(x.get("event")) && !escaped {
        return Err(shape("enter event"));
    }
    let ins = x
        .get("body")
        .and_then(|b| b.get("instructions"))
        .and_then(Value::arr)
        .unwrap_or(&[]);
    if ins.is_empty() {
        return Err(shape("empty body"));
    }
    if escaped {
        let mut e = Entry::default();
        body(ins, &mut e)?;
        return escaped::counters(e);
    }
    if let [i] = ins
        && kind(i) == Some("If")
    {
        return conditional(args(i));
    }
    if let Some(r) = price::life(ins).or_else(|| reveal_land(ins)) {
        return r;
    }
    if let [i] = ins
        && kind(i) == Some("Optional")
    {
        return copy_entry(args(i));
    }
    let mut e = Entry::default();
    body(ins, &mut e)?;
    // It becomes day or night only when it is neither: `conditional`.
    if e.neither_becomes.is_some() {
        return Err(shape("enter day night"));
    }
    Ok(e)
}

/// The optional enter-as-a-copy choice (CR 614.1c, 707.2): the `Optional` arguments
/// `a`, decided by its controller, with a `CopyOf` change of one battlefield set and maybe
/// `SetTapped` (CR 614.1d), as [`CopyEntry`].
fn copy_entry(a: &Value) -> Result<Entry, Refusal> {
    let by_you = a
        .get("decider")
        .is_some_and(|d| kind(d) == Some("AbilityController"));
    let ins = a
        .get("body")
        .and_then(|b| b.get("instructions"))
        .and_then(Value::arr)
        .unwrap_or(&[]);
    fn change_of(i: &Value) -> Option<&Value> {
        let op = args(i).get("operation")?;
        (kind(i) == Some("Effect") && kind(op) == Some("ModifyEvent"))
            .then(|| args(op).get("change"))
            .flatten()
    }
    let (first, rest) = ins.split_first().ok_or_else(|| shape("enter copy"))?;
    let copy = change_of(first)
        .and_then(|c| c.get("Entry"))
        .and_then(|c| c.get("CopyOf"))
        .ok_or_else(|| shape("enter copy"))?;
    let tapped = match rest {
        [] => false,
        [t] if change_of(t).is_some_and(|c| c.get("SetTapped") == Some(&Value::Bool(true))) => true,
        _ => return Err(shape("enter copy")),
    };
    if !by_you {
        return Err(shape("enter copy"));
    }
    let haste = haste::only(copy.get("exceptions"))?;
    let until_end_of_turn = match copy.get("until") {
        None | Some(Value::Null) => false,
        Some(u) if u.str() == Some("EndOfTurn") => true,
        Some(_) => return Err(shape("enter copy until")),
    };
    let objects = copy.get("objects").ok_or_else(|| shape("enter copy"))?;
    let set = filter::set(objects)?;
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = set
    else {
        return Err(shape("enter copy zone"));
    };
    Ok(Entry {
        copy: Some(CopyEntry {
            filter,
            tapped,
            haste,
            until_end_of_turn,
        }),
        ..Entry::default()
    })
}

/// "Enters tapped unless ...": the `If` arguments `a` with a condition, a
/// `then` that only sets it tapped and no `otherwise` (CR 614.1c, 608.2c).
fn conditional(a: &Value) -> Result<Entry, Refusal> {
    let list = |k: &str| {
        a.get(k)
            .and_then(|b| b.get("instructions"))
            .and_then(Value::arr)
            .unwrap_or(&[])
    };
    if !list("otherwise").is_empty() {
        return Err(shape("enter condition"));
    }
    let mut then = Entry::default();
    body(list("then"), &mut then)?;
    if then.tapped_if.is_some() || then.choose.is_some() || !then.grants.is_empty() {
        return Err(shape("enter condition"));
    }
    let c = a.get("condition").ok_or_else(|| shape("enter condition"))?;
    if let Some(d) = then.neither_becomes {
        return day::conditional(&then, d, flow::condition(c)?);
    }
    match (then.tapped, then.counters.is_empty()) {
        (true, true) => Ok(Entry {
            tapped_if: Some(flow::condition(c)?),
            ..Entry::default()
        }),
        // CR 614.1c, 608.2c: extra counters when it was kicked: each amount
        // is the number when the condition holds as
        // it enters, else 0 (CR 614.12).
        (false, false) => {
            // The entering object's controller is the entry's "you": each
            // member of `c` is read where the rewrite's lowering read its twin.
            let copy = subject_is_you(c);
            let since = crate::fields::mark();
            let cond = flow::condition(&copy)?;
            crate::fields::read_rewritten(since, c, &copy);
            let counters = then
                .counters
                .into_iter()
                .map(|(k, n)| (k, Num::When(Box::new(cond.clone()), Box::new(n))))
                .collect();
            Ok(Entry {
                counters,
                ..Entry::default()
            })
        }
        _ => Err(shape("enter condition")),
    }
}

/// The reveal-or-enter-tapped land (CR 614.1c, 614.12, 701.20a, 118.12): an optional
/// payment by the controller of one `Reveal` part of exactly one card, then
/// `If(Not(PaymentChosen))` setting it tapped. It lowers to `tapped_if`
/// `Not(hand holds a matching card)`: the reveal is made whenever a card of
/// the hand can be revealed, and the only thing it changes is that the
/// permanent enters untapped. A player who could reveal and would rather not
/// (to keep the hand hidden, or the permanent tapped) cannot; that decision
/// is the one the lowering does not keep (the issue for the engine's entry
/// choice holds it).
fn reveal_land(ins: &[Value]) -> Option<Result<Entry, Refusal>> {
    let [pay, test] = ins else { return None };
    if kind(pay) != Some("Effect") {
        return None;
    }
    let p = args(pay)
        .get("operation")
        .filter(|o| kind(o) == Some("PayCost"))?;
    let p = args(p);
    let part = p
        .get("cost")?
        .get("parts")?
        .arr()?
        .first()?
        .get("Reveal")?
        .clone();
    Some(reveal_entry(p, &part, test))
}

/// [`reveal_land`]'s shape check and lowering, once the payment is found.
fn reveal_entry(p: &Value, part: &Value, test: &Value) -> Result<Entry, Refusal> {
    let one = p
        .get("cost")
        .and_then(|c| c.get("parts"))
        .and_then(Value::arr)
        .is_some_and(|a| a.len() == 1);
    let by_you = p
        .get("player")
        .is_some_and(|x| kind(x) == Some("AbilityController"));
    let count_one = part
        .get("count")
        .and_then(|c| c.get("Exactly"))
        .is_some_and(|c| kind(c) == Some("Constant") && args(c).int() == Some(1));
    let random = matches!(part.get("random"), Some(Value::Bool(true)));
    if !(one && by_you && count_one && !random)
        || !matches!(p.get("optional"), Some(Value::Bool(true)))
    {
        return Err(shape("enter payment"));
    }
    // The second instruction: tapped when the payment was not chosen.
    let a = args(test);
    let none_then = |k: &str| {
        a.get(k)
            .and_then(|b| b.get("instructions"))
            .and_then(Value::arr)
            .unwrap_or(&[])
    };
    let c = a.get("condition").unwrap_or(&Value::Null);
    let not_paid = kind(c) == Some("Not") && kind(args(c)) == Some("PaymentChosen");
    let mut then = Entry::default();
    body(none_then("then"), &mut then)?;
    if kind(test) != Some("If")
        || !none_then("otherwise").is_empty()
        || !not_paid
        || !then.tapped
        || !then.counters.is_empty()
    {
        return Err(shape("enter payment"));
    }
    let cards = Num::Count(Box::new(ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: filter::filter(part.get("filter").unwrap_or(&Value::Null))?,
    }));
    Ok(Entry {
        reveal: Some(Cond::Compare(cards, Cmp::Ge, Num::Fixed(1))),
        ..Entry::default()
    })
}

/// `v` with every `ControllerOf(EventSubject)` read as `AbilityController`:
/// in a permanent's own entry the event's subject is the permanent itself,
/// and the controller it enters under is the entry's "you" (CR 614.12:
/// "if you attacked this turn" is spelled as the entering object's
/// controller's attack history).
pub(super) fn subject_is_you(v: &Value) -> Value {
    if kind(v) == Some("ControllerOf") && kind(args(v)) == Some("EventSubject") {
        return Value::Obj(vec![(
            "kind".into(),
            Value::Str("AbilityController".into()),
        )]);
    }
    match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| (k.clone(), subject_is_you(x)))
                .collect(),
        ),
        Value::Arr(a) => Value::Arr(a.iter().map(subject_is_you).collect()),
        other => other.clone(),
    }
}

/// The unconditional instructions `ins` into `e`.
fn body(ins: &[Value], e: &mut Entry) -> Result<(), Refusal> {
    for i in ins {
        match kind(i) {
            Some("Effect") => {}
            Some("If") => return Err(shape("enter condition")),
            other => return Err(format!("Instruction::{}", other.unwrap_or("?"))),
        }
        let op = args(i).get("operation").unwrap_or(&Value::Null);
        match kind(op) {
            Some("ModifyEvent") => change(args(op).get("change"), e)?,
            Some("PayCost") => return Err(shape("enter payment")),
            Some("ChooseValue") => choice(args(op), e)?,
            Some("ChooseObjects") => return Err(shape("enter choice")),
            Some("Keyword") => day::action(args(op), e)?,
            other => return Err(format!("Operation::{}", other.unwrap_or("?"))),
        }
    }
    Ok(())
}

/// The entry choice of a `ChooseValue` operation's arguments `a` into `e`:
/// its controller chooses one creature type or one colour, with no exceptions
/// (CR 614.1c, 205.3m, 105.1). Anything else is `shape:enter choice`.
fn choice(a: &Value, e: &mut Entry) -> Result<(), Refusal> {
    let refuse = || shape("enter choice");
    let by_you = a
        .get("choosers")
        .is_some_and(|c| kind(c) == Some("One") && kind(args(c)) == Some("AbilityController"));
    let t = a.get("terms").ok_or_else(refuse)?;
    let one = t
        .get("count")
        .and_then(|c| c.get("Exactly"))
        .is_some_and(|n| kind(n) == Some("Constant") && args(n).int() == Some(1));
    let none = |k: &str| t.get(k).is_none_or(super::statics::is_inert);
    let options = t.get("options").and_then(Value::arr).unwrap_or(&[]);
    let any_colour = |o: &Value| {
        o.get("args").is_some_and(|x| {
            x.get("family").and_then(Value::str) == Some("ChoosableColor")
                && x.get("form").and_then(Value::str) == Some("AnyColor")
                && x.get("operands").is_none_or(super::statics::is_inert)
        })
    };
    let chosen = match a.get("kind").and_then(Value::str) {
        Some("CreatureType") if options.is_empty() => Choose::CreatureType,
        Some("Color") if options.is_empty() || matches!(options, [o] if any_colour(o)) => {
            Choose::Colour
        }
        // CR 105.1, 614.1c: "choose a colour other than black".
        Some("Color") if matches!(options, [o] if other_colour(o).is_some()) => options
            .first()
            .and_then(other_colour)
            .map(Choose::ColourExcept)
            .ok_or_else(refuse)?,
        _ => return Err(refuse()),
    };
    let plain = ["except", "ordered", "random", "secret", "unchosen"]
        .iter()
        .all(|k| none(k));
    if !by_you || !one || !plain || e.choose.is_some() {
        return Err(refuse());
    }
    e.choose = Some(chosen);
    Ok(())
}

/// The colour a "colour other than X" option names: one `Other` term of
/// `ChoosableColor` whose one operand is the colour word X (CR 105.1).
/// `None` for any other option. The kinds of this shape are in
/// `kinds::LOWERED`.
pub(crate) fn other_colour(o: &Value) -> Option<Colour> {
    if kind(o) != Some("Term") {
        return None;
    }
    let x = args(o);
    if x.get("family").and_then(Value::str) != Some("ChoosableColor")
        || x.get("form").and_then(Value::str) != Some("Other")
    {
        return None;
    }
    let [w] = x.get("operands").and_then(Value::arr)? else {
        return None;
    };
    let a = args(w);
    if kind(w) != Some("Vocabulary") || a.get("family").and_then(Value::str) != Some("Color") {
        return None;
    }
    Some(match a.get("form").and_then(Value::str)? {
        "White" => Colour::W,
        "Blue" => Colour::U,
        "Black" => Colour::B,
        "Red" => Colour::R,
        "Green" => Colour::G,
        _ => return None,
    })
}

/// One `EventChange` into `e`: tapped (CR 614.1d) or counters (614.1c, 122.6).
fn change(c: Option<&Value>, e: &mut Entry) -> Result<(), Refusal> {
    let c = c.unwrap_or(&Value::Null);
    if let Some(t) = c.get("SetTapped") {
        let tapped = match t {
            Value::Bool(b) => *b,
            _ => t.arr().and_then(|a| a.first()) == Some(&Value::Bool(true)),
        };
        if !tapped {
            return Err(shape("enter untapped"));
        }
        e.tapped = true;
        return Ok(());
    }
    if let Some(a) = c.get("AddCounters") {
        let k = counter(a.get("kind").unwrap_or(&Value::Null))?;
        let n = a.get("amount").unwrap_or(&Value::Null);
        if let Some(parts) = split_amount(n) {
            for p in parts {
                e.counters.push((k, p));
            }
            return Ok(());
        }
        let n = super::lanes::cmdr_casts::entering(n).unwrap_or_else(|| amount(n))?;
        e.counters.push((k, n));
        return Ok(());
    }
    let name = match c {
        Value::Obj(m) => m.first().map(|(k, _)| k.as_str()).unwrap_or("?"),
        Value::Str(s) => s.as_str(),
        _ => "?",
    };
    Err(format!("EventChange::{name}"))
}

/// A counter kind (CR 122.1), as `PutCounters` reads it: `±1/±1` and the
/// named kinds the counter lowering knows (`lower::counter::kind`).
fn counter(k: &Value) -> Result<Counter, Refusal> {
    super::counter::object_kind(k)
}

/// The creatures that convoked the entering permanent's spell, or that many
/// times a constant (CR 702.51c).
fn convoked(v: &Value) -> Result<Num, Refusal> {
    match filter::number(v) {
        Ok(Num::Expr(e))
            if matches!(&*e, Expr::ConvokeCount(ObjRef::Source))
                || matches!(&*e, Expr::Mul(Num::Fixed(_), Num::Expr(c)) | Expr::Mul(Num::Expr(c), Num::Fixed(_))
                    if matches!(&**c, Expr::ConvokeCount(ObjRef::Source))) =>
        {
            Ok(Num::Expr(e))
        }
        _ => Err(shape("enter counter amount")),
    }
}

/// A counter amount: a constant from 1 to 255, the X of the spell the
/// permanent was (`CastX` of the source, CR 107.3m), or a count of the cards
/// of a graveyard its controller owns (CR 122.6).
fn amount(v: &Value) -> Result<Num, Refusal> {
    match kind(v) {
        Some("Constant") => args(v)
            .int()
            .filter(|n| (1..=255).contains(n))
            .and_then(|n| i32::try_from(n).ok())
            .map(Num::Fixed)
            .ok_or_else(|| shape("enter counter amount")),
        Some("CastX") if kind(args(v)) == Some("Source") => Ok(Num::X),
        // CR 122.6, 614.1c: "for each Zombie card in your graveyard", the
        // objects of a graveyard its controller owns, counted as it enters
        // (CR 614.12). Any other count or zone keeps its refusal.
        Some("CountObjects") => match filter::number(v) {
            Ok(n @ Num::Count(_)) if counts_own_yard(&n) || on_battlefield(&n) => Ok(n),
            _ => Err(shape("enter counter amount")),
        },
        Some("Add") => sums::amount(v), // CR 122.6, 614.1c
        // CR 614.12, 208.1: "the greatest power among other creatures you
        // control", read as it enters (the permanent is not yet among them).
        Some("Aggregate") => match filter::number(v) {
            Ok(n @ Num::Expr(_)) if on_battlefield(&n) => Ok(n),
            _ => Err(shape("enter counter amount")),
        },
        // CR 601.2h, 614.1c, 702.44a: counters equal to mana or colours spent
        // to cast the permanent's spell (sunburst, converge-like entry).
        // CR 702.33d, 614.1c, 122.6: "for each time it was kicked".
        Some("TimesKicked") => match filter::number(v) {
            Ok(Num::Kicks) => Ok(Num::Kicks),
            _ => Err(shape("enter counter amount")),
        },
        // CR 702.51c, 614.1c: "for each creature that convoked it", alone or
        // times a constant ("two +1/+1 counters for each").
        Some("ConvokeCount") => convoked(v),
        Some("Multiply") => convoked(v),
        Some("ManaSpent") => match filter::number(v) {
            Ok(Num::Expr(e))
                if matches!(
                    &*e,
                    Expr::ManaSpent(ObjRef::Source, _)
                        | Expr::ManaSpentColours(ObjRef::Source)
                        | Expr::ManaSpentMaxColour(ObjRef::Source)
                ) =>
            {
                Ok(Num::Expr(e))
            }
            _ => Err(shape("enter counter amount")),
        },
        // CR 614.1c, 614.12, 700.4: "for each creature that died under your
        // control this turn", where the entering replacement names the
        // entering permanent's controller as `ControllerOf(EventSubject)`.
        Some("EventHistory") => entering_history(v),
        _ => Err(shape("enter counter amount")),
    }
}

/// Splits a compound entry counter amount into two additive pairs when both fit
/// in an entry's two counter slots (CR 122.6, 614.1c, 107.3m): `2 * CastX` as
/// `(X, X)`, or `Constant(1..=255) + single` as `(single, Fixed(c))` with the
/// counted/X pair first so `gx-compile::enter` places it in slot 0.
fn split_amount(v: &Value) -> Option<Vec<Num>> {
    let fixed = |x: &Value| {
        (kind(x) == Some("Constant"))
            .then(|| args(x).int())
            .flatten()
            .filter(|n| (1..=255).contains(n))
            .and_then(|n| i32::try_from(n).ok())
    };
    let is_cast_x = |x: &Value| kind(x) == Some("CastX") && kind(args(x)) == Some("Source");
    match kind(v)? {
        "Multiply" => {
            let [l, r] = args(v).arr()? else {
                return None;
            };
            if (fixed(l) == Some(2) && is_cast_x(r)) || (fixed(r) == Some(2) && is_cast_x(l)) {
                return Some(vec![Num::X, Num::X]);
            }
            None
        }
        "Add" => {
            let [l, r] = args(v).arr()? else {
                return None;
            };
            let (c, other) = match (fixed(l), fixed(r)) {
                (Some(c), None) => (c, r),
                (None, Some(c)) => (c, l),
                _ => return None,
            };
            let base = super::lanes::cmdr_casts::entering(other)
                .unwrap_or_else(|| amount(other))
                .ok()?;
            (!matches!(base, Num::Fixed(_))).then(|| vec![base, Num::Fixed(c)])
        }
        _ => None,
    }
}

/// A this-turn tally for the entering permanent's controller (CR 500.4, 614.12),
/// rewriting `ControllerOf(EventSubject)` to `AbilityController` and accepting
/// any un-gated controller tally that `gx-compile::enter::spell_fact` reads.
fn entering_history(v: &Value) -> Result<Num, Refusal> {
    let copy = subject_is_you(v);
    let since = crate::fields::mark();
    let res = filter::number(&copy);
    match res {
        Ok(Num::Expr(e))
            if matches!(
                &*e,
                Expr::TurnHistory(
                    PlayerSet::One(PlayerRef::You),
                    History::LifeGained
                        | History::LifeLost
                        | History::DamageTaken
                        | History::NonlandEntered
                        | History::Draws
                        | History::LeftBattlefield
                        | History::CreatureLeftBattlefield
                        | History::CreatureDiedControlled
                        | History::CreatureEntered
                        | History::SpellsCast
                        | History::NoncreatureSpellsCast
                        | History::InstantSorcerySpellsCast
                        | History::Sacrifices
                        | History::Crimes
                        | History::LandsPlayed
                )
            ) =>
        {
            crate::fields::read_rewritten(since, v, &copy);
            Ok(Num::Expr(e))
        }
        _ => Err(shape("enter counter amount")),
    }
}
