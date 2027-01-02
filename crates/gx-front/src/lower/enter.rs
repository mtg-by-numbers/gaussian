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
//! A body of one `PayCost` by the controller and an `If` of whether it was paid lowers to [`Entry::price`]
//! ([`price`]).
//!
//! A body of one `Optional` of its controller whose instructions are `ModifyEvent` of the entry
//! change `CopyOf` (with the exceptions a token copy may have, a permanent on the battlefield, no duration but
//! until end of turn), and then maybe `SetTapped`, lowers to [`Entry::copy`]: it may enter as a copy
//! of a permanent that passes the filter (CR 614.1c, 614.12, 707.2, 707.9a). Another exception
//! refuses by its kind, another zone or duration `shape:enter copy zone`, `shape:enter copy until`.
//! A `CountersOf` the copied object is [`CopyEntry::counters_of`], a `ReflexiveTrigger` behind it
//! [`CopyEntry::then`].
//!
//! The change `SetController` to one of the opponents of its controller lowers to
//! [`Choose::Under`](gx_ir::enter::Choose::Under) (CR 616.1b); any other player refuses `shape:enter controller`.
//!
//! An entry change `CountersOfChoice` lowers to [`Entry::either`] (CR 614.1c, 614.12a); a number that is
//! no constant, or several counters of one chosen kind, refuses `shape:enter counter choice`.
//!
//! Refused by name: a condition of another shape (`shape:enter condition`), a payment
//! (`shape:enter payment`), a choice of another shape (`shape:enter choice`), any other
//! counter amount (`shape:enter counter amount`) and any other grant shape
//! (`shape:entry grant`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

mod escaped;
mod own;
mod price;
pub(in crate::lower) mod sums;
pub(in crate::lower) mod when;

use super::{Refusal, args, filter, flow, kind, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::change::Change;
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::enter::{
    Becomes, BecomesChoice, Choose, CopyCounters, CopyEntry, CopyTest, CounterChoice, Entry, Grant,
    When,
};
use gx_ir::filter::{
    CardType, Colour, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone,
};
use gx_ir::tokens::CopyExcept;
use gx_ir::value::Value as Num;

/// The ability a `Replacement` ability's arguments `x` lower to, or `None`
/// for today's `Ability::Replacement` refusal (`super::ability::ability`).
pub fn ability(x: &Value) -> Option<Result<Ability, Refusal>> {
    match x.get("active").and_then(Value::str) {
        Some("SourceEntering") if enters_prepared(x) => Some(Ok(Ability::EntersPrepared)),
        Some("SourceEntering") => Some(entry(x).map(|e| Ability::Enter(Box::new(e)))),
        Some("Battlefield") => {
            let e = match others_enter(x) {
                Some(e) => e,
                None => grants_by_kind(x)?.map(|grants| Entry {
                    grants,
                    ..Entry::default()
                }),
            };
            Some(e.map(|e| Ability::Enter(Box::new(e))))
        }
        _ => None,
    }
}

/// "If [condition], this enters with ...": the entry of `one`, the one ability under the condition `c`, with
/// the test in it (CR 614.1c, 614.12), or `None` when `one` is no such ability.
pub(super) fn under(c: &Value, one: &Value) -> Option<Result<Ability, Refusal>> {
    let x = args(one);
    let entering = kind(one) == Some("Replacement")
        && x.get("active").and_then(Value::str) == Some("SourceEntering")
        && own_entering(x.get("event"));
    entering.then_some(())?;
    let list = x.get("body")?;
    let empty = Value::Obj(vec![("instructions".into(), Value::Arr(Vec::new()))]);
    let test = Value::Obj(vec![
        ("condition".into(), c.clone()),
        ("otherwise".into(), empty),
        ("then".into(), list.clone()),
    ]);
    Some(conditional(&test).map(|e| Ability::Enter(Box::new(e))))
}

/// The operands of the term `v`, of this family and form.
fn term<'a>(v: &'a Value, family: &str, form: &str) -> Option<&'a [Value]> {
    let a = args(v);
    let word = |k: &str| a.get(k).and_then(Value::str);
    if kind(v) != Some("Term") || word("family") != Some(family) || word("form") != Some(form) {
        return None;
    }
    a.get("operands").and_then(Value::arr)
}

/// What happens to a permanent as it is turned face up, as it enters or is turned face up, or as it
/// transforms (CR 614.1c, 708.11, 701.27i): the arguments `x` of an `AsEvent` ability of the source with one action.
pub fn as_event(x: &Value) -> Result<Ability, Refusal> {
    let refuse = || shape("as an event");
    let source = |v: &Value| kind(v) == Some("Source");
    let own = x.get("object").is_some_and(source);
    let list = x.get("actions").filter(|a| kind(a) == Some("List"));
    let Some([act]) = list.map(args).and_then(Value::arr).filter(|_| own) else {
        return Err(refuse());
    };
    let (n, k, when) = match x.get("event").and_then(Value::str) {
        Some("EntersOrTurnsFaceUp") => {
            if let Some(ops) = term(act, "EnterOrFaceUpAction", "EntersWithPTOfChoice") {
                return pt_choice(ops);
            }
            match term(act, "EnterOrFaceUpAction", "EntersWithNumberCounters") {
                Some([n, k]) => (n, k, When::EntersOrTurnedUp),
                _ => return Err(refuse()),
            }
        }
        Some("TurnsFaceUp") => {
            let of = "FaceUpActionPutCounters";
            let put = match term(act, "FaceUpAction", "PutCounters") {
                Some([p]) => term(p, of, "NumberCountersOfTypeOnPermanent"),
                _ => None,
            };
            match put {
                Some([n, k, on]) if kind(on) == Some("Object") && source(args(on)) => {
                    (n, k, When::TurnedUp)
                }
                _ => return Err(refuse()),
            }
        }
        Some("Transforms") => {
            let who = match term(act, "TransformAction", "ChooseAPlayer") {
                Some([p]) if kind(p) == Some("Players") => filter::player_set(args(p))?,
                _ => return Err(refuse()),
            };
            return Ok(Ability::Enter(Box::new(Entry {
                when: When::Transforms,
                choose: Some(match who {
                    PlayerSet::All => Choose::Player,
                    PlayerSet::Opponents(PlayerRef::You) => Choose::Opponent,
                    _ => return Err(refuse()),
                }),
                ..Entry::default()
            })));
        }
        _ => return Err(refuse()),
    };
    if kind(n) != Some("Number") {
        return Err(refuse());
    }
    Ok(Ability::Enter(Box::new(Entry {
        when,
        counters: vec![(counter(k)?, amount(args(n))?)],
        ..Entry::default()
    })))
}

/// How other objects enter with this on the battlefield (CR 614.1c): each instruction says one thing of them
/// as they enter, a number of counters they have or what they are besides (a
/// creature type more). `None` when the replacement is not an `Enter` of others or its body says something else.
fn others_enter(x: &Value) -> Option<Result<Entry, Refusal>> {
    let ev = x.get("event");
    if own_entering(ev) {
        return None;
    }
    let objects = ev?.get("Enter")?.get("objects")?;
    let parts = x.get("body")?.get("instructions")?.arr()?;
    let said = |i: &'_ Value| -> Option<Says> {
        let op = args(i).get("operation")?;
        if kind(i) != Some("Effect") || kind(op) != Some("ModifyEvent") {
            return None;
        }
        let change = args(op).get("change")?;
        if let Some(add) = change.get("AddCounters") {
            return Some(Says::Counters(add.clone()));
        }
        Some(Says::Is(change.get("Entry")?.get("Changes")?.clone()))
    };
    let said: Vec<Says> = parts.iter().map(said).collect::<Option<_>>()?;
    if said.is_empty() {
        return None;
    }
    Some(said.iter().try_fold(Entry::default(), |mut e, s| {
        match s {
            Says::Counters(add) => e.grants.push(grant(objects, add)?),
            Says::Is(changes) => e.becomes.extend(becomes(objects, changes)?),
        }
        Ok(e)
    }))
}

/// What one instruction of [`others_enter`] says.
enum Says {
    /// They have these counters.
    Counters(Value),
    /// They are this besides.
    Is(Value),
}

/// What the `objects` that enter are besides, by the `changes` of the text, for as long as they are there
/// (CR 614.12, 613.1).
fn becomes(objects: &Value, changes: &Value) -> Result<Vec<Becomes>, Refusal> {
    let who = filter::filter(&strip_not_same(objects, "Source"))?;
    let made = super::lanes::arrive_changes::changes_on(changes, 0)?;
    let one = |e| match e {
        Effect::Continuous(effect) => Ok(Becomes {
            who: who.clone(),
            effect,
        }),
        _ => Err(shape("entry change")),
    };
    made.into_iter().map(one).collect()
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
        // What an entry of its own counts too: a history of the turn, players, different values.
        Some("EventHistory" | "CountPlayers" | "CountDistinct" | "Aggregate" | "PlayerNumber") => {
            filter::number(v)
        }
        // CR 601.2h, 614.12: the mana spent to cast what enters, not its granter.
        Some("ManaSpentFrom") => match filter::number(v)? {
            n @ Num::Expr(_) if entering_spent(&n) => Ok(n),
            _ => Err(shape("entry grant")),
        },
        _ => Err(shape("entry grant")),
    }
}

/// Whether `n` is the mana spent to cast the object that enters (CR 601.2h).
fn entering_spent(n: &Num) -> bool {
    matches!(n, Num::Expr(e) if matches!(**e, Expr::ManaSpentFrom(gx_ir::filter::ObjRef::EventSubject, _)))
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
    // What is chosen before the price is asked of the same player ("choose a basic land type. Then you may pay").
    let (first, last) = ins.split_at(ins.len().saturating_sub(2));
    if let Some(r) = price::read(last) {
        let mut e = r?;
        body(first, &mut e)?;
        return Ok(e);
    }
    if let [i] = ins
        && kind(i) == Some("Optional")
    {
        return copy_entry(args(i));
    }
    if let Some(r) = becomes_coin(ins) {
        return r;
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
/// `a`, decided by its controller, with a `CopyOf` change of one set on the battlefield or in graveyards and maybe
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
    let (first, rest) = ins.split_first().ok_or_else(|| shape("enter copy"))?;
    let copy = change_of(first)
        .and_then(|c| c.get("Entry"))
        .and_then(|c| c.get("CopyOf"))
        .ok_or_else(|| shape("enter copy"))?;
    if !by_you {
        return Err(shape("enter copy"));
    }
    let mut except = copy
        .get("exceptions")
        .filter(|x| x.arr().is_some())
        .ok_or_else(|| shape("enter copy exceptions"))
        .and_then(super::lanes::m1p_copytok::except)?;
    let of = args(first).get("result").and_then(Value::int);
    let more = copy_additions(rest, of, &mut except)?;
    let until_end_of_turn = match copy.get("until") {
        None | Some(Value::Null) => false,
        Some(u) if u.str() == Some("EndOfTurn") => true,
        Some(_) => return Err(shape("enter copy until")),
    };
    Ok(Entry {
        copy: Some(CopyEntry {
            filter: copied(copy.get("objects").ok_or_else(|| shape("enter copy"))?)?,
            except,
            until_end_of_turn,
            except_if: None,
            ..more
        }),
        ..Entry::default()
    })
}

/// The change that the instruction `i` makes to the entry.
fn change_of(i: &Value) -> Option<&Value> {
    let op = args(i).get("operation")?;
    (kind(i) == Some("Effect") && kind(op) == Some("ModifyEvent"))
        .then(|| args(op).get("change"))
        .flatten()
}

/// What may be copied (CR 707.2): a permanent, or a card in a graveyard, everyone's or its controller's.
fn copied(objects: &Value) -> Result<Filter, Refusal> {
    Ok(match filter::set(objects)? {
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        } => filter,
        ObjSet::Zone {
            zone: Zone::Graveyard,
            players: None | Some(PlayerSet::All),
            filter,
        } => Filter::AllOf(vec![Filter::Zone(Zone::Graveyard), filter]),
        ObjSet::Zone {
            zone: Zone::Graveyard,
            players: Some(PlayerSet::One(PlayerRef::You)),
            filter,
        } => {
            let yours = Filter::Owner(Relation::You);
            Filter::AllOf(vec![Filter::Zone(Zone::Graveyard), yours, filter])
        }
        _ => return Err(shape("enter copy zone")),
    })
}

/// What `rest` says of the copy that result `of` records: whether it enters tapped, its counters (CR 614.1c,
/// 614.1d), and what follows "when you do" (CR 603.12); an ability it has goes to `except` (CR 707.9a).
fn copy_additions(
    rest: &[Value],
    of: Option<i64>,
    except: &mut CopyExcept,
) -> Result<CopyEntry, Refusal> {
    let mut out = CopyEntry::of(Filter::Any);
    for i in rest {
        if let Some(c) = change_of(i) {
            copy_change(c, of, &mut out)?;
            continue;
        }
        if let Some(body) = when_copied(i, of) {
            if out.then.replace(Box::new(body?)).is_some() {
                return Err(shape("enter copy"));
            }
            continue;
        }
        conditional_addition(i, of, &mut out, except)?;
    }
    Ok(out)
}

/// "If it's a creature, ...": what the instruction `i` says of the copy under a test ([`copy_additions`]).
fn conditional_addition(
    i: &Value,
    of: Option<i64>,
    out: &mut CopyEntry,
    except: &mut CopyExcept,
) -> Result<(), Refusal> {
    let (test, then) = copy_condition(i, of).ok_or_else(|| shape("enter copy"))?;
    let test = match filter::filter(test)? {
        // "If you control that creature" asks of the copied one, for the copy is always yours.
        f @ Filter::Controller(Relation::You) => CopyTest::Copied(f),
        f @ Filter::Type(_) => CopyTest::Result(f),
        _ => return Err(shape("enter copy condition")),
    };
    for i in then {
        let c = change_of(i).ok_or_else(|| shape("enter copy"))?;
        match copied_change(c) {
            // CR 707.9f: the one condition an exception has is that the copy is a creature.
            Some(a) if test == CopyTest::Result(Filter::Type(CardType::Creature)) => {
                super::lanes::m1p_copytok::if_creature(a, except)?;
            }
            Some(_) => return Err(shape("enter copy condition")),
            None => out.with.push(copy_counters(c, test.clone())?),
        }
    }
    Ok(())
}

/// One `EventChange` `c` of the copy that result `of` records into `out`.
fn copy_change(c: &Value, of: Option<i64>, out: &mut CopyEntry) -> Result<(), Refusal> {
    match c.get("SetTapped") {
        Some(Value::Bool(true)) if !out.tapped => out.tapped = true,
        Some(_) => return Err(shape("enter copy")),
        None if counters_of(c, of) && !out.counters_of => out.counters_of = true,
        None if gained_until(c).is_some() => {
            let one = gained_until(c).unwrap_or(&Value::Null);
            match super::statics::change(one)? {
                Change::GrantKeyword(k) => out.gains.push(k),
                _ => return Err(shape("enter copy")),
            }
        }
        None => out.with.push(copy_counters(c, CopyTest::Always)?),
    }
    Ok(())
}

/// Whether the change `c` adds the counters that the object which result `of` records has, as many of each kind
/// (CR 122.1).
fn counters_of(c: &Value, of: Option<i64>) -> bool {
    let Some(x) = c.get("Entry").and_then(|e| e.get("CountersOf")) else {
        return false;
    };
    let from = x.get("object").unwrap_or(&Value::Null);
    kind(from) == Some("Recorded")
        && args(from).get("result").and_then(Value::int) == of
        && of.is_some()
        && x.get("one_of_each") == Some(&Value::Bool(false))
}

/// "When you do, ..." of the copy that result `of` records (CR 603.12): the body of the instruction `i`, whose
/// event names the copied object. The object that enters is its source.
fn when_copied(i: &Value, of: Option<i64>) -> Option<Result<Body, Refusal>> {
    let op = (kind(i) == Some("Effect"))
        .then(|| args(i).get("operation"))
        .flatten()
        .filter(|op| kind(op) == Some("ReflexiveTrigger"))?;
    let a = args(op);
    let plain = a.get("condition").is_none_or(Value::is_null);
    if of.is_none() || a.get("performed").and_then(Value::int) != of || !plain {
        return Some(Err(shape("enter copy")));
    }
    let named = |k: &str| Value::Obj(vec![("kind".into(), Value::Str(k.into()))]);
    let copied = |v: &Value| match kind(v)? {
        "EventSubject" => Some(named("Source")),
        // "For as long as you control this creature": whose ability it is.
        "ControllerOf" if kind(args(v)) == Some("EventSubject") => Some(named("AbilityController")),
        "Result"
            if args(v).get("result").and_then(Value::int) == of
                && args(v).get("index").and_then(Value::int) == Some(0)
                && args(v).get("phase").and_then(Value::str) == Some("After") =>
        {
            Some(named("EventSubject"))
        }
        "Earlier" if args(v).get("what").and_then(Value::str) == Some("Selected") => {
            Some(named("EventSubject"))
        }
        _ => None,
    };
    let since = crate::fields::mark();
    let read = super::dmgtrig::recipient::replaced(a, &copied);
    let out = super::ability::announcement(read.get("announcement"))
        .and_then(|targets| super::ability::body(read.get("body"), targets));
    crate::fields::read_rewritten(since, a, &read);
    Some(out)
}

/// The counters that the change `c` adds to the copy under `test` (CR 614.1c, 122.6).
fn copy_counters(c: &Value, test: CopyTest) -> Result<CopyCounters, Refusal> {
    let a = c.get("AddCounters").ok_or_else(|| shape("enter copy"))?;
    Ok(CopyCounters {
        kind: counter(a.get("kind").unwrap_or(&Value::Null))?,
        n: amount(a.get("amount").unwrap_or(&Value::Null))?,
        test,
    })
}

/// The ability that the change `c` makes part of the copy (CR 707.9a).
fn copied_change(c: &Value) -> Option<&Value> {
    let [one] = c.get("Entry")?.get("Changes")?.arr()? else {
        return None;
    };
    let [a] = (kind(one) == Some("Copiable")).then(|| args(one).arr())?? else {
        return None;
    };
    (kind(a) == Some("GrantAbility")).then(|| args(a))
}

/// "If it's a creature, ...": the test of the `If` instruction `i` on what result `of` copied, and what holds
/// then; `None` for any other condition or an "otherwise".
fn copy_condition(i: &Value, of: Option<i64>) -> Option<(&Value, &[Value])> {
    let a = (kind(i) == Some("If")).then(|| args(i))?;
    let list = |k: &str| (a.get(k).and_then(|b| b.get("instructions"))).and_then(Value::arr);
    let c = a.get("condition")?;
    let some = c.get("args")?.get("test")?;
    let least = args(some);
    let set = args(c)
        .get("left")
        .filter(|l| kind(l) == Some("CountObjects"));
    let set = args(set?);
    let there = args(set).get("objects")?;
    let ok = kind(c) == Some("Compare")
        && kind(some) == Some("Compare")
        && least.get("comparison").and_then(Value::str) == Some("GreaterOrEqual")
        && amount(least.get("value")?) == Ok(Num::Fixed(1))
        && kind(set) == Some("Matching")
        && kind(there) == Some("Recorded")
        && args(there).int() == of
        && of.is_some()
        && list("otherwise").is_none_or(<[Value]>::is_empty);
    ok.then_some((args(set).get("filter")?, list("then")?))
}

/// An optional copy of the entering creature with an embalm exception: an `If` of the
/// entering object whose two branches are optional copies of the same set, the fallback
/// with no exceptions and the other with them (CR 614.1c, 702.128a, 707.9b).
fn conditional_copy(a: &Value) -> Option<Result<Entry, Refusal>> {
    let list = |k: &str| {
        a.get(k)
            .and_then(|b| b.get("instructions"))
            .and_then(Value::arr)
    };
    let ([then], [other]) = (list("then")?, list("otherwise")?) else {
        return None;
    };
    if kind(then) != Some("Optional") || kind(other) != Some("Optional") {
        return None;
    }
    let mut full = match copy_entry(args(then)) {
        Ok(e) => e,
        Err(r) => return Some(Err(r)),
    };
    let mut plain = match copy_entry(args(other)) {
        Ok(e) => e,
        Err(r) => return Some(Err(r)),
    };
    let (Some(full_copy), Some(plain_copy)) = (full.copy.take(), plain.copy.take()) else {
        return Some(Err(shape("enter condition")));
    };
    if !plain_copy.except.is_empty()
        || full_copy.except.is_empty()
        || full_copy.except_if.is_some()
        || full_copy.filter != plain_copy.filter
        || full_copy.tapped != plain_copy.tapped
        || full_copy.with != plain_copy.with
        || full_copy.counters_of != plain_copy.counters_of
        || full_copy.gains != plain_copy.gains
        || full_copy.then != plain_copy.then
        || full_copy.until_end_of_turn != plain_copy.until_end_of_turn
    {
        return Some(Err(shape("enter condition")));
    }
    let cond = match a.get("condition").map(flow::condition) {
        Some(Ok(c)) => c,
        Some(Err(r)) => return Some(Err(r)),
        None => return Some(Err(shape("enter condition"))),
    };
    let test = match cond {
        gx_ir::flow::Cond::Is(ObjRef::Source, f) => f,
        _ => return Some(Err(shape("enter condition"))),
    };
    let mut copy = full_copy;
    copy.except_if = Some(test);
    full.copy = Some(copy);
    Some(Ok(full))
}

/// "Enters tapped unless ...": the `If` arguments `a` with a condition, a
/// `then` that only sets it tapped and no `otherwise` (CR 614.1c, 608.2c).
fn conditional(a: &Value) -> Result<Entry, Refusal> {
    if let Some(r) = conditional_copy(a) {
        return r;
    }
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
    if then.tapped_if.is_some()
        || then.choose.is_some()
        || then.either.is_some()
        || !then.grants.is_empty()
    {
        return Err(shape("enter condition"));
    }
    let c = a.get("condition").ok_or_else(|| shape("enter condition"))?;
    if let Some(d) = then
        .neither_becomes
        .filter(|_| then.gives.is_none() && then.with.is_none())
    {
        return day::conditional(&then, d, flow::condition(c)?);
    }
    let gains = then.gives.is_some() || then.with.is_some();
    if gains && (then.tapped || then.counters.is_empty()) {
        return Err(shape("enter ability"));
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
            let cond = unpaid(cond);
            let counters = then
                .counters
                .into_iter()
                .map(|(k, n)| (k, Num::When(Box::new(cond.clone()), Box::new(n))))
                .collect();
            Ok(Entry {
                counters,
                gives: then.gives,
                with: then.with.map(|(_, a)| (Some(cond), a)),
                ..Entry::default()
            })
        }
        _ => Err(shape("enter condition")),
    }
}

/// "It wasn't cast or no mana was spent to cast it" as one number, the mana spent on it, which is none for a
/// permanent that was no spell (CR 601.2h, 614.12); any other condition as it is.
fn unpaid(cond: gx_ir::flow::Cond) -> gx_ir::flow::Cond {
    use gx_ir::flow::Cond;
    let not = |f| Filter::Not(Box::new(f));
    let either = Filter::AnyOf(vec![not(Filter::WasCast), not(Filter::ManaWasSpent)]);
    if cond != Cond::Is(ObjRef::Source, either) {
        return cond;
    }
    let spent = Expr::ManaSpent(ObjRef::Source, 0x3F);
    // Wrong lowering (scenario mutant): it asks for some mana.
    let test = match crate::toggle::on("unpaid-entry-asks-for-mana") {
        true => gx_ir::value::Cmp::Ne,
        false => gx_ir::value::Cmp::Eq,
    };
    Cond::Compare(Num::Expr(Box::new(spent)), test, Num::Fixed(0))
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
            Some("LookAt") => look(args(op), e)?,
            Some("ChooseValue") => choice(args(op), e)?,
            Some("PayAnyAmount") if super::pay::any_of(args(op), "Life") => {
                keep(Choose::AnyLife, e)?
            }
            Some("ChooseObjects") => return Err(shape("enter choice")),
            Some("Keyword") => day::action(args(op), e)?,
            other => return Err(format!("Operation::{}", other.unwrap_or("?"))),
        }
    }
    Ok(())
}

/// The look at an opponent's hand of a `LookAt` operation's arguments `a` into `e` (CR 701.20e, 614.1c):
/// which opponent is the entry's first choice, so a choice read before it refuses.
fn look(a: &Value, e: &mut Entry) -> Result<(), Refusal> {
    let you = a.get("player").and_then(kind) == Some("AbilityController");
    let opponent = a
        .get("objects")
        .and_then(|o| filter::zone_owner(o, "Hand"))
        .filter(|one| kind(one) == Some("OneOf"))
        .and_then(|one| filter::player_set(args(one)).ok())
        == Some(PlayerSet::Opponents(PlayerRef::You));
    if !you || !opponent || e.choose.is_some() {
        return Err(shape("enter look"));
    }
    e.choose = Some(Choose::Opponent);
    e.look_at_hand = true;
    Ok(())
}

/// The entry choice of a `ChooseValue` operation's arguments `a` into `e` (CR 614.1c), one at most;
/// `lower::choose_value` reads it.
fn choice(a: &Value, e: &mut Entry) -> Result<(), Refusal> {
    let chosen = super::choose_value::one(a).map_err(|r| match &r[..] {
        "shape:choice of a value" => shape("enter choice"),
        _ => r,
    })?;
    keep(chosen, e)
}

/// The choice `chosen` into `e`, after the one it may have.
fn keep(chosen: Choose, e: &mut Entry) -> Result<(), Refusal> {
    if e.choose.is_none() {
        e.choose = Some(chosen);
    } else if e.choose_also.is_none() {
        e.choose_also = Some(chosen);
    } else {
        return Err(shape("enter choice"));
    }
    Ok(())
}

/// "Choose a player" or "choose an opponent" (CR 614.1c, 102.3); `None` for any other set.
pub(super) fn player_choice(options: &[Value]) -> Option<Choose> {
    let [o] = options else { return None };
    if kind(o) != Some("Players") {
        return None;
    }
    match super::filter::player_set(args(o)).ok()? {
        PlayerSet::All => Some(Choose::Player),
        PlayerSet::Opponents(PlayerRef::You) => Some(Choose::Opponent),
        _ => None,
    }
}

/// The colour a "colour other than X" option names: one `Other` term of
/// `ChoosableColor` whose one operand is the colour word X (CR 105.1).
/// `None` for any other option.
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
    colour_word(w)
}

/// The 5-bit WUBRG mask of a `ChoosableColor::ColorList` option (e.g. "choose black or red",
/// CR 105.1); `None` for any other option or an empty list.
pub(crate) fn colour_list(o: &Value) -> Option<u8> {
    if kind(o) != Some("Term") {
        return None;
    }
    let x = args(o);
    if x.get("family").and_then(Value::str) != Some("ChoosableColor")
        || x.get("form").and_then(Value::str) != Some("ColorList")
    {
        return None;
    }
    let ops = x.get("operands").and_then(Value::arr)?;
    let mut mask = 0u8;
    for w in ops {
        mask |= 1 << (colour_word(w)? as u8);
    }
    (mask != 0).then_some(mask)
}

/// Lowers an entry/turn-up size choice (CR 614.1c, 613.2a, 707.2, 708.11).
fn pt_choice(ops: &[Value]) -> Result<Ability, Refusal> {
    if !(2..=3).contains(&ops.len()) {
        return Err(shape("enter becomes"));
    }
    let mut options = Vec::with_capacity(ops.len());
    for op in ops {
        let Some([p, t]) = term(op, "PT", "PT") else {
            return Err(shape("enter becomes"));
        };
        let int = |v: &Value| {
            (kind(v) == Some("Integer"))
                .then(|| args(v).int().and_then(|n| i16::try_from(n).ok()))
                .flatten()
        };
        let (Some(p), Some(t)) = (int(p), int(t)) else {
            return Err(shape("enter becomes"));
        };
        options.push(CopyExcept {
            set_pt: Some((p, t)),
            ..CopyExcept::default()
        });
    }
    Ok(Ability::Enter(Box::new(Entry {
        when: When::EntersOrTurnedUp,
        becomes_choice: Some(BecomesChoice {
            options,
            coin: false,
        }),
        ..Entry::default()
    })))
}

/// Lowers one list of `Copiable` entry changes into a [`CopyExcept`] (CR 613.2a, 707.2).
fn copiable_option(items: &[Value]) -> Result<CopyExcept, Refusal> {
    use gx_ir::cda::{CdaChange, Mode, Types};
    let mut out = CopyExcept::default();
    for item in items {
        let Some([inner]) = (kind(item) == Some("Copiable"))
            .then(|| args(item).arr())
            .flatten()
        else {
            return Err(shape("enter becomes"));
        };
        match super::statics::change(inner)? {
            Change::Cda(c) if !c.cda => match c.change {
                CdaChange::SetBasePt(p, t) if out.set_pt.is_none() => out.set_pt = Some((p, t)),
                CdaChange::AddTypes(ts) => out.add_types.extend(ts),
                CdaChange::CreatureTypes {
                    mode: Mode::Add,
                    set: Types::Listed(subs),
                } => out.add_subtypes.extend(subs),
                _ => return Err(shape("enter becomes")),
            },
            Change::GrantKeyword(k) => out.add_keywords.push(k),
            _ => return Err(shape("enter becomes")),
        }
    }
    if out.set_pt.is_none() {
        return Err(shape("enter becomes"));
    }
    Ok(out)
}

/// Lowers `Entry::ChooseChanges` (2 or 3 copiable options; CR 614.1c, 613.2a, 707.2).
fn choose_becomes(opts: &Value) -> Result<BecomesChoice, Refusal> {
    let list = opts.arr().ok_or_else(|| shape("enter becomes"))?;
    if !(2..=3).contains(&list.len()) {
        return Err(shape("enter becomes"));
    }
    let options = list
        .iter()
        .map(|o| copiable_option(o.arr().ok_or_else(|| shape("enter becomes"))?))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(BecomesChoice {
        options,
        coin: false,
    })
}

/// Lowers an uncalled entry coin-flip form choice (CR 614.1c, 613.2a, 705.2).
fn becomes_coin(ins: &[Value]) -> Option<Result<Entry, Refusal>> {
    let [flip, branch] = ins else { return None };
    let fop = (kind(flip) == Some("Effect")).then(|| args(flip).get("operation"))??;
    if kind(fop) != Some("FlipCoin") || kind(branch) != Some("If") {
        return None;
    }
    let fa = args(fop);
    let you = fa
        .get("player")
        .is_some_and(|p| kind(p) == Some("AbilityController"));
    let uncalled = fa.get("protocol").and_then(Value::str) == Some("Uncalled");
    let res = args(flip).get("result").and_then(Value::int)?;
    let ba = args(branch);
    let cond = ba.get("condition")?;
    let heads = kind(cond) == Some("CoinFlip")
        && args(cond).get("outcome").and_then(Value::str) == Some("Heads")
        && args(cond).get("result").and_then(Value::int) == Some(res);
    if !you || !uncalled || !heads {
        return None;
    }
    let arm = |k: &str| {
        let [i] = ba.get(k)?.get("instructions")?.arr()? else {
            return None;
        };
        change_of(i)?.get("Entry")?.get("Changes")?.arr()
    };
    let (then_arm, else_arm) = (arm("then")?, arm("otherwise")?);
    Some((|| {
        let options = vec![copiable_option(then_arm)?, copiable_option(else_arm)?];
        Ok(Entry {
            becomes_choice: Some(BecomesChoice {
                options,
                coin: true,
            }),
            ..Entry::default()
        })
    })())
}

/// The colour that the word `w` of a card names (CR 105.1), or `None` for any other word.
pub(crate) fn colour_word(w: &Value) -> Option<Colour> {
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

/// The one change that `c`, an `EventChange`, makes to what enters.
fn gained(c: &Value) -> Option<&Value> {
    let all = c.get("Entry").and_then(|x| x.get("Changes"))?;
    match all.arr() {
        Some([one]) => Some(one),
        _ => None,
    }
}

/// The one change that `c` makes to what enters until end of turn.
fn gained_until(c: &Value) -> Option<&Value> {
    let until = c.get("Entry").and_then(|x| x.get("ChangesUntil"))?;
    let turn = until.get("duration").and_then(Value::str) == Some("EndOfTurn");
    match until.get("changes").and_then(Value::arr) {
        Some([one]) if turn => Some(one),
        _ => None,
    }
}

/// "With flying" or "with '[ability]'" into `e` (CR 614.1c): `conditional` says when.
fn gains(one: &Value, e: &mut Entry) -> Result<(), Refusal> {
    match super::statics::change(one)? {
        Change::GrantKeyword(k) if e.gives.is_none() => e.gives = Some(k),
        Change::GrantAbility(a) if e.with.is_none() => e.with = Some((None, a)),
        _ => return Err(shape("enter ability")),
    }
    Ok(())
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
    // CR 616.1b, 102.3: `OneOf(OpponentsOf(AbilityController))`, chosen by the one it would enter under.
    if let Some(p) = c.get("SetController") {
        let of = (kind(p) == Some("OneOf")).then(|| args(p));
        let of = of.filter(|s| kind(s) == Some("OpponentsOf")).map(args);
        if of.and_then(kind) != Some("AbilityController") || e.choose.is_some() {
            return Err(shape("enter controller"));
        }
        e.choose = Some(Choose::Under);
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
        let n = amount(n)?;
        e.counters.push((k, n));
        return Ok(());
    }
    if let Some(a) = c.get("Entry").and_then(|x| x.get("CountersOfChoice")) {
        if e.either.is_some() {
            return Err(shape("enter counter choice"));
        }
        e.either = Some(counter_choice(a)?);
        return Ok(());
    }
    if let Some(opts) = c.get("Entry").and_then(|x| x.get("ChooseChanges")) {
        if e.becomes_choice.is_some() {
            return Err(shape("enter becomes"));
        }
        e.becomes_choice = Some(choose_becomes(opts)?);
        return Ok(());
    }
    if let Some(one) = gained(c) {
        return gains(one, e);
    }
    let name = match c {
        Value::Obj(m) => m.first().map(|(k, _)| k.as_str()).unwrap_or("?"),
        Value::Str(s) => s.as_str(),
        _ => "?",
    };
    Err(format!("EventChange::{name}"))
}

/// "Your choice of a flying counter or a first strike counter" (CR 614.1c, 614.12a): one counter of one
/// kind, or one counter each of several different kinds.
fn counter_choice(a: &Value) -> Result<CounterChoice, Refusal> {
    let refuse = || shape("enter counter choice");
    let take = match amount(a.get("amount").unwrap_or(&Value::Null))? {
        Num::Fixed(n) => u8::try_from(n).map_err(|_| refuse())?,
        _ => return Err(refuse()),
    };
    // Two counters of one chosen kind are another choice than one each of two kinds.
    match a.get("distinct") {
        Some(Value::Bool(true)) => {}
        Some(Value::Bool(false)) if take == 1 => {}
        _ => return Err(refuse()),
    }
    let kinds = a.get("kinds").and_then(Value::arr).ok_or_else(refuse)?;
    Ok(CounterChoice {
        kinds: kinds.iter().map(counter).collect::<Result<_, _>>()?,
        take,
        when: None,
    })
}

/// A counter kind (CR 122.1), as `PutCounters` reads it: `±1/±1` and the
/// named kinds the counter lowering knows (`lower::counter::kind`).
pub(super) fn counter(k: &Value) -> Result<Counter, Refusal> {
    super::counter::object_kind(k)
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
        Some("Add") => sums::amount(v), // CR 122.6, 614.1c
        Some("Subtract") => less_x(v),
        Some("Earlier") if webslung(args(v)) => Ok(web_slung()),
        // Each alone or times a constant ("two counters for each ...").
        Some(
            "CountObjects" | "Aggregate" | "TimesKicked" | "ManaSpent" | "ConvokeCount"
            | "Multiply" | "EventHistory" | "CountCounters" | "PlayerNumber",
        ) => entering(v),
        _ => Err(shape("enter counter amount")),
    }
}

/// Whether `x` is "the mana value of the returned creature": the one that the web-slinging cost returned (CR
/// 702.188a, 608.2h).
fn webslung(x: &Value) -> bool {
    let none = |k: &str| x.get(k).is_none_or(Value::is_null);
    x.get("measure")
        .and_then(|m| m.get("Of"))
        .and_then(Value::str)
        == Some("ManaValue")
        && x.get("what").and_then(Value::str) == Some("Webslung")
        && ["by", "filter", "result"].into_iter().all(none)
}

/// That number: the return is the second part of the cost (`mech::kw3::beam`).
fn web_slung() -> Num {
    Num::Expr(Box::new(Expr::Of(Prop::ManaValue, ObjRef::Paid(1))))
}

/// "Equal to three minus X" (CR 107.1b, 107.3m): a constant less the X of the spell the permanent was.
fn less_x(v: &Value) -> Result<Num, Refusal> {
    let refuse = || shape("enter counter amount");
    let [n, x] = args(v).arr().ok_or_else(refuse)? else {
        return Err(refuse());
    };
    match (amount(n)?, amount(x)?) {
        (n @ Num::Fixed(_), Num::X) => Ok(Num::Expr(Box::new(Expr::Sub(n, Num::X)))),
        _ => Err(refuse()),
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
            let base = amount(other).ok()?;
            (!matches!(base, Num::Fixed(_))).then(|| vec![base, Num::Fixed(c)])
        }
        _ => None,
    }
}

/// A number of the spell the permanent was or of its controller, alone or times
/// a constant from 1 to 255 (CR 614.1c, 614.12): the creatures that convoked it,
/// its controller's commander casts, or that player's this-turn tally
/// `gx-compile::enter::spell_fact` reads. The entering replacement names the
/// player as `ControllerOf(EventSubject)`, read here as `AbilityController`.
fn entering(v: &Value) -> Result<Num, Refusal> {
    let copy = subject_is_you(v);
    let since = crate::fields::mark();
    let n = sums::opponents(filter::number(&copy)?);
    let one = match &n {
        Num::Expr(e) => match &**e {
            Expr::Mul(Num::Fixed(1..=255), x) | Expr::Mul(x, Num::Fixed(1..=255)) => x,
            _ => &n,
        },
        _ => &n,
    };
    if !sums::held(one) {
        return Err(shape("enter counter amount"));
    }
    crate::fields::read_rewritten(since, v, &copy);
    Ok(n)
}
