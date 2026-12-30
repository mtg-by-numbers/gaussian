//! `gx-front::lower::lanes::arrive_changes`: a card chosen among those an
//! earlier destroy put into graveyards, put onto the battlefield with a
//! change to what it is (CR 608.2c, 608.2d, 400.7, 613.1d, 613.1e).
//!
//! | Instructions | Lowers to |
//! |---|---|
//! | `Destroy` (result `r`), then `ChooseObjects { player: you, count: AsManyAsCan 1, objects: the cards of every graveyard that pass a filter and `InSet(Transition { After, r })` }`, then `Move { Selected(c) -> Battlefield under you, arrival states: [Changes [..]] }` | `ChooseCards { player: You, set: MovedWhere(i, in a graveyard and filter), n: 1, to: None }` and one `Continuous` on `Entering(j)` per change set (a change that makes it a black Zombie as well), `i` the destroy's effect index, `j` the choice's | 608.2c, 608.2d, 400.7, 611.2c, 614.6 |
//!
//! The release writes a creature card put into a graveyard by the destroy as a
//! zone set of graveyard cards tested for membership of the destroy's
//! transition; the IR names the destroyed cards by the destroy's effect index
//! (`ObjSet::MovedWhere`), as `m1_thisway` does for a mill. The change to the
//! arrival is a resolved effect with no end on the object the choice puts onto
//! the battlefield, as it enters (CR 611.2e; `ObjSet::Entering`): an arrival
//! state is what the text says the permanent "is" or "has". Any other shape of the pair keeps the
//! refusal of its kinds.
//!
//! A `Move` of a target onto the battlefield under you whose arrival has the one state `Changes`, or several kinds of counter, lowers to the plain put and one `Continuous` on `Entering(i)` ([`moved`], CR 400.7, 611.2e, 613.1).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use super::m1_thisway::with;
use crate::lower::results::mover;
use super::pick_set::{KEPT_SET, KEPT_WHERE};
use crate::json::Value;
use crate::lower::results;
use crate::lower::{Refusal, args, kind, null, shape};
use gx_ir::effect::{ChooseCards, Effect, Recipient};
use gx_ir::filter::{Filter, ObjSet, PlayerRef};
use gx_ir::library::Library;

/// This lane's hooks: none, the chain is asked for by name.
pub const HOOKS: Hooks = Hooks::NONE;

fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// An `Effect` instruction's `(result, operation kind, operation arguments)`.
fn effect_op(inst: &Value) -> Option<(Option<i64>, &str, &Value)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    Some((a.get("result").and_then(Value::int), kind(at(a, "operation"))?, args(at(a, "operation"))))
}

/// The pieces of a matched chain.
struct Chain<'a> {
    /// The destroy's effect index.
    destroyed: usize,
    /// The graveyard set with the membership test taken out.
    zone: Value,
    /// The arrival's changes.
    changes: &'a Value,
}

/// The `InSet(Transition { After, r })` conjunct of `f`'s `AllOf`, and the
/// other conjuncts.
fn split(f: &Value) -> Option<(i64, Vec<Value>)> {
    if kind(f) != Some("AllOf") {
        return None;
    }
    let mut rest = Vec::new();
    let mut named = None;
    for x in args(f).arr()? {
        let t = args(x);
        if kind(x) == Some("InSet")
            && kind(t) == Some("Transition")
            && args(t).get("phase").and_then(Value::str) == Some("After")
        {
            if named.replace(args(t).get("result").and_then(Value::int)?).is_some() {
                return None;
            }
        } else {
            rest.push(x.clone());
        }
    }
    Some((named?, rest))
}

/// Matches the chain whose choice is `ins[at]`.
fn matched(ins: &[Value], i: usize) -> Option<Chain<'_>> {
    let (Some(res), "ChooseObjects", ca) = effect_op(ins.get(i)?)? else {
        return None;
    };
    let count = at(ca, "count").obj()?;
    let one = matches!(count, [(k, n)] if k == "AsManyAsCan"
        && kind(n) == Some("Constant") && args(n).int() == Some(1));
    let objects = at(ca, "objects");
    let scope = at(at(args(objects), "scope"), "Players");
    if !one
        || kind(at(ca, "player")) != Some("AbilityController")
        || !at(ca, "constraints").arr().is_some_and(<[Value]>::is_empty)
        || kind(objects) != Some("Zone")
        || kind(at(scope, "players")) != Some("All")
        || scope.get("zone").and_then(Value::str) != Some("Graveyard")
    {
        return None;
    }
    let (r, rest) = split(at(args(objects), "filter"))?;
    let _ = mover(ins, i, r, &["Destroy"]).ok()??;
    let pos = ins.iter().position(|x| {
        kind(x) == Some("Effect") && args(x).get("result").and_then(Value::int) == Some(r)
    })?;
    let destroyed = results::start(&ins[..pos]).ok()?;
    let (_, "Move", ma) = effect_op(ins.get(i + 1)?)? else {
        return None;
    };
    let sel = at(ma, "objects");
    let dest = at(at(ma, "destination"), "Battlefield");
    let arrival = at(dest, "arrival");
    let one_state = matches!(at(arrival, "states").arr(), Some([s]) if s.get("Changes").is_some());
    if kind(sel) != Some("Selected")
        || args(sel).int() != Some(res)
        || !at(ma, "qualifiers").arr().is_some_and(<[Value]>::is_empty)
        || kind(at(at(dest, "controller"), "Player")) != Some("AbilityController")
        || !null(arrival.get("controller"))
        || !at(arrival, "counters").arr().is_some_and(<[Value]>::is_empty)
        || matches!(arrival.get("tapped"), Some(Value::Bool(true)))
        || !one_state
    {
        return None;
    }
    let all = Value::Obj(vec![("kind".into(), Value::Str("AllOf".into())), ("args".into(), Value::Arr(rest))]);
    let zone = with(objects, "args", with(args(objects), "filter", all));
    Some(Chain { destroyed, zone, changes: at(&at(arrival, "states").arr()?[0], "Changes") })
}

/// A linked-exile `ChooseObjects` + `Move { Selected -> Battlefield(states: [Changes]) }`
/// pair (CR 607.2a, 608.2d, 611.2e): strips `states` and `counters` to reuse `m1_t15::cards`, then
/// attaches `counters_on` and `changes_on` as what it enters with.
fn linked_changes(ins: &[Value], i: usize) -> Option<(Value, &Value, &Value)> {
    let (Some(_), "ChooseObjects", ca) = effect_op(ins.get(i)?)? else {
        return None;
    };
    crate::lower::filter::linked_set(at(ca, "objects"))?.ok()?;
    let mv = ins.get(i + 1)?;
    let (_, "Move", ma) = effect_op(mv)? else {
        return None;
    };
    let b = at(at(ma, "destination"), "Battlefield");
    let arrival = at(b, "arrival");
    let [state] = at(arrival, "states").arr()? else {
        return None;
    };
    let changes = state.get("Changes")?;
    let none = Value::Arr(Vec::new());
    let plain = with(&with(arrival, "states", none.clone()), "counters", none);
    let dest = with(at(ma, "destination"), "Battlefield", with(b, "arrival", plain));
    let op = with(at(args(mv), "operation"), "args", with(ma, "destination", dest));
    let plain_mv = with(mv, "args", with(args(mv), "operation", op));
    Some((plain_mv, changes, arrival))
}

/// The effects the chain at `ins[i]` lowers to and the instructions it uses.
pub(crate) fn run(ins: &[Value], i: usize) -> Option<(usize, Result<Vec<Effect>, Refusal>)> {
    if let Some(c) = matched(ins, i) {
        return Some((2, lower(ins, i, &c)));
    }
    let (plain_mv, changes, arrival) = linked_changes(ins, i)?;
    let pair = [ins[i].clone(), plain_mv];
    let res = super::m1_t15::cards(&super::m1_t15::matched(&pair, 0).filter(|p| p.cards)?);
    Some((
        2,
        (|| {
            let eff = res?;
            let idx = results::start(&ins[..i])?;
            let mut out = vec![eff];
            out.extend(counters_on(arrival, at(arrival, "counters").arr().unwrap_or_default(), idx)?);
            out.extend(changes_on(changes, idx)?);
            Ok(out)
        })(),
    ))
}

fn lower(ins: &[Value], i: usize, c: &Chain<'_>) -> Result<Vec<Effect>, Refusal> {
    let ObjSet::Zone { zone, filter, .. } = crate::lower::filter::set(&c.zone)? else {
        return Err(shape("choose objects set"));
    };
    let idx = results::start(&ins[..i])?;
    let k = u8::try_from(c.destroyed).map_err(|_| shape("this way source"))?;
    // A card a replacement sent elsewhere was not put into a graveyard (CR 614.6, 400.7).
    let filter = Filter::AllOf(vec![Filter::Zone(zone), filter]);
    let mut out = vec![Effect::ChooseCards(Box::new(ChooseCards {
        player: PlayerRef::You,
        set: ObjSet::MovedWhere(k, Box::new(filter)),
        n: 1,
        upto: false,
        to: None,
        tapped: false,
    }))];
    out.extend(changes_on(c.changes, idx)?);
    Ok(out)
}

/// The `counters` of the `arrival` on what the put at body index `idx` makes, as it enters (CR 122.6).
fn counters_on(arrival: &Value, counters: &[Value], idx: usize) -> Result<Vec<Effect>, Refusal> {
    let on = ObjSet::Entering(u8::try_from(idx).map_err(|_| shape("arrival"))?);
    let one = |c: &Value| {
        let one = with(arrival, "counters", Value::Arr(vec![c.clone()]));
        let (counter, count) =
            crate::lower::library::arrival_counter(&one)?.ok_or_else(|| shape("arrival"))?;
        Ok(Effect::AddCounters { on: on.clone(), counter, count })
    };
    counters.iter().map(one).collect()
}

/// The effects of the arrival's `changes` on the objects the effect at `idx` makes, as they enter (CR 611.2e, 613.1).
pub(crate) fn changes_on(changes: &Value, idx: usize) -> Result<Vec<Effect>, Refusal> {
    changes_for(changes, &Value::Str("Indefinite".into()), idx)
}

/// [`changes_on`] for the `duration` the words give (CR 611.2a).
pub(crate) fn changes_for(
    changes: &Value,
    duration: &Value,
    idx: usize,
) -> Result<Vec<Effect>, Refusal> {
    // Wrong engine (scenario mutant, CR 611.2e): it enters as its card says and nothing more.
    if crate::toggle::on("arrival-changes-missing") {
        return Ok(Vec::new());
    }
    let s = |x: &str| Value::Str(x.into());
    let created = Value::Obj(vec![("kind".into(), s("Created")), ("args".into(), Value::Int(i64::try_from(idx).map_err(|_| shape("this way source"))?))]);
    let make = Value::Obj(vec![
        ("affected".into(), Value::Obj(vec![("Objects".into(), created)])),
        ("changes".into(), changes.clone()),
        ("duration".into(), duration.clone()),
        ("evaluation".into(), s("Snapshot")),
        ("source".into(), Value::Obj(vec![("kind".into(), s("Source"))])),
    ]);
    let mut out = crate::lower::effects::effects_of(&make)?;
    // What it "gains" for a time it gains once it has entered, but what a rule asks of it for a time, such as
    // to attack a player, is asked of it as it enters (CR 611.2e).
    let ruled = changes.arr().is_some_and(|c| c.iter().all(|x| kind(x) == Some("Rule")));
    if ruled || duration.str() == Some("Indefinite") {
        out.iter_mut().for_each(enters);
    }
    Ok(out)
}

/// Reads the effect `e` over what a put made as one over what it makes, as it enters: its text says
/// the permanent "is" or "has" something (CR 611.2e).
pub(super) fn enters(e: &mut Effect) {
    if let Effect::Continuous(x) = e
        && let Recipient::Objects(on @ ObjSet::Created(_)) = &mut x.on
        && let ObjSet::Created(i) = *on
    {
        *on = ObjSet::Entering(i);
    }
}

/// What a move onto the battlefield says of the arrival, for [`moved`].
struct Arrives<'a> {
    /// The move, its destination and the arrival.
    ma: &'a Value,
    b: &'a Value,
    arrival: &'a Value,
    /// The lasting change, with `null` for none, and how long it lasts, with `None` for no end.
    changes: &'a Value,
    until: Option<&'a Value>,
    /// The state beside the change: that it attacks, or that it is transformed.
    beside: Option<&'a Value>,
}

/// Whether the state `s` of an arrival is that the permanent enters transformed (CR 712.11a).
fn transformed(s: &Value) -> bool {
    s.str() == Some("Transformed")
}

/// Whether `v` is a `Move` onto the battlefield with a state `Changes(..)` or `ChangesUntil {..}`, alone or
/// beside `Attacking`, or with no state and more than one kind of counter, or transformed with counters, and no
/// qualifiers or arrival-controller override.
fn moved_parts(inst: &Value) -> Option<Arrives<'_>> {
    let (_, "Move", ma) = effect_op(inst)? else {
        return None;
    };
    let b = at(at(ma, "destination"), "Battlefield");
    let arrival = at(b, "arrival");
    let (beside, state) = match at(arrival, "states").arr()? {
        [a] if transformed(a) && !at(arrival, "counters").arr()?.is_empty() => {
            (Some(a), &Value::Null)
        }
        [state] => (None, state),
        [a, state] if a.get("Attacking").is_some() => (Some(a), state),
        [] if at(arrival, "counters").arr()?.len() > 1 => (None, &Value::Null),
        _ => return None,
    };
    let (changes, until) = match (state.get("Changes"), state.get("ChangesUntil")) {
        (Some(c), _) => (c, None),
        (_, Some(u)) => (at(u, "changes"), Some(at(u, "duration"))),
        _ if null(Some(state)) => (&Value::Null, None),
        _ => return None,
    };
    let sel = at(ma, "objects");
    let ctrl = at(b, "controller");
    let ctrl_ok = ctrl.get("Player").is_some() || ctrl.str() == Some("Owner");
    if !matches!(
        kind(sel),
        Some("Targets" | "One" | "Union" | "Zone" | "InZone" | "DelayedHeldSet" | KEPT_SET | KEPT_WHERE)
    )
        || !at(ma, "qualifiers").arr().is_some_and(<[Value]>::is_empty)
        || !ctrl_ok
        || !null(arrival.get("controller"))
    {
        return None;
    }
    Some(Arrives { ma, b, arrival, changes, until, beside })
}

/// [`moved`] for `ins[i]`, whose put has body index `at`.
pub(crate) fn run_moved(ins: &[Value], i: usize, at: usize) -> Option<(usize, Result<Vec<Effect>, Refusal>)> {
    moved(ins.get(i)?, at).map(|r| (1, r))
}

/// A `Move` of objects onto the battlefield whose arrival has the one state
/// `Changes` or `ChangesUntil` (CR 400.7, 608.2c, 613.1), or it and `Attacking`: the put at body index
/// `idx` without the change (with any arrival counters, tapped flag or attack kept on the put), then
/// the changes as an effect on what arrives, with no end as it enters, or for a time once it has (CR 611.2e).
/// `None` for any other instruction.
pub(crate) fn moved(inst: &Value, idx: usize) -> Option<Result<Vec<Effect>, Refusal>> {
    let Arrives { ma, b, arrival, changes, until, beside } = moved_parts(inst)?;
    Some((|| {
        let mut plain = with(arrival, "states", Value::Arr(beside.into_iter().cloned().collect()));
        // CR 122.6: the put has room for one kind of counter, the others are beside it; one that turns the
        // permanent over (CR 712.11a) has room for none.
        let kinds = at(arrival, "counters").arr().unwrap_or_default();
        let room = usize::from(!beside.is_some_and(transformed));
        let (first, others) = kinds.split_at(kinds.len().min(room));
        if !others.is_empty() {
            plain = with(&plain, "counters", Value::Arr(first.to_vec()));
        }
        let dest = with(at(ma, "destination"), "Battlefield", with(b, "arrival", plain));
        let op = with(at(args(inst), "operation"), "args", with(ma, "destination", dest));
        let mut out = crate::lower::ability::effects(&op)?;
        let is_put = matches!(out.as_slice(), [Effect::Library(l)] if matches!(**l, Library::Put { .. } | Library::PutAttacking { .. }))
            || matches!(
                out.as_slice(),
                [Effect::PutOntoBattlefieldWithCounters { .. } | Effect::PutWithCounter { .. }]
            );
        if !is_put {
            return Err(shape("arrival"));
        }
        // Wrong lowering (scenario mutant, CR 122.6): what turns over gets no counters.
        if room > 0 || !crate::toggle::on("turned-arrival-loses-its-counters") {
            out.extend(counters_on(arrival, others, idx)?);
        }
        match until {
            _ if null(Some(changes)) => {}
            None => out.extend(changes_on(changes, idx)?),
            Some(until) => out.extend(changes_for(changes, until, idx)?),
        }
        Ok(out)
    })())
}
