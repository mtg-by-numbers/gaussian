//! `gx-front::lower::effects`: an oracle-grammar `CreateContinuousEffect`
//! lowered to `gx-ir::continuous` (CR 611.2).
//!
//! Lowered: an effect until end of turn (CR 611.2a, 514.2) or with no stated
//! end (`Duration::Indefinite`, CR 611.2a-b) whose
//! evaluation is a snapshot (its set is fixed when it is made, CR 611.2c),
//! or live on exactly one designated object (the source or one target: both
//! readings name that object, so it lowers as the snapshot) or, when it only
//! changes the rules, on a battlefield set read live (`Recipient::Live`), made by the
//! ability's source, on objects: one target, the source, or an object set.
//! Its changes are power and toughness by fixed numbers or X (layer 7c,
//! CR 613.4c, 611.2d), grants of the keywords `gx-ir` has (layer 6,
//! CR 613.1f) and "the ability's controller gains control" (layer 2,
//! CR 613.1b). "Double" its power or toughness, and a pump whose two amounts are
//! a multiple of the affected object's own or 0, is `Change::Times`
//! (CR 613.4c, 701.10a, 701.11a): the walk
//! reads each object's value, so no single number carries it. Everything else
//! refuses by its kind name: another duration
//! (`Duration::*`), a live evaluation of any other set
//! (`EffectEvaluation::LiveObjects`), players as the subject
//! (`EffectSubjects::*`), another change (`Change::*`), a control change to
//! another player (`PlayerRef::*`) and an amount that is neither a constant
//! nor X (`Expr::*`). Whether the engine can run what lowers is decided by
//! `gx-compile::effects`.
//!
//! A `ChangeSpell` of one spell is the same effect on that spell ([`spell_change`]); of the next
//! spell a player casts, only cascade or storm lowers (`mech::kw3::cast_grant`), and every other
//! change refuses as `shape:next spell cast`. "It enters with more counters" is
//! `super::counter::spell_enters_with`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md), [06-layers.md](../../../../docs/hld/06-layers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{number, set};
use super::lanes::m1_thisway::with;
use super::{Refusal, any_node, args, kind, shape};
use crate::json::Value;
use gx_ir::arith::Expr;
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, Prop};
use gx_ir::flow::Cond;
use gx_ir::keyword::Keyword;
use gx_ir::rule::Rule;
use gx_ir::value::{Cmp, Value as Num};

/// The name of a unit variant (`"EndOfTurn"`) or of a one-key object.
fn tag(v: &Value) -> &str {
    v.str().unwrap_or_else(|| {
        v.obj()
            .and_then(|o| o.first())
            .map_or("?", |(k, _)| k.as_str())
    })
}

/// A pump amount: a constant, or X as announced (CR 107.3, 611.2d).
fn amount(v: &Value) -> Result<Amount, Refusal> {
    match kind(v) {
        Some("Constant") => args(v)
            .int()
            .and_then(|n| i16::try_from(n).ok())
            .map(Amount::Fixed)
            .ok_or_else(|| shape("pump amount")),
        Some("AnnouncedX") => Ok(Amount::X),
        other => Err(format!("Expr::{}", other.unwrap_or("?"))),
    }
}

/// Whether `v` mentions `ObjectRef::Affected` anywhere below it: an
/// `ObjectProperty` whose object is the affected object. `ObjectSet::Affected`
/// and `PlayerRef::Affected` share the name and are not this reference.
fn mentions_affected(v: &Value) -> bool {
    any_node(v, &|v| {
        let object = args(v).get("object").unwrap_or(&Value::Null);
        kind(v) == Some("ObjectProperty") && kind(object) == Some("Affected")
    })
}

/// How many times its `property` the affected object has once a pump by `v` is added: 1 for a
/// pump by 0, `n` + 1 by `n` times it (CR 701.11a).
fn times(v: &Value, property: Prop) -> Option<u8> {
    let own = |v: &Value| super::arith::own_property(v) == Some(property);
    let fixed = |v: &Value| {
        (kind(v) == Some("Constant"))
            .then(|| args(v).int())
            .flatten()
    };
    if fixed(v) == Some(0) {
        return Some(1);
    }
    let [n, of] = args(v).arr()? else {
        return None;
    };
    let n = u8::try_from(fixed(n)?).ok().filter(|&n| n > 0)?;
    (kind(v) == Some("Multiply") && own(of)).then(|| n.checked_add(1))?
}

/// A `Pump` of the affected object by a multiple of its own power and toughness (CR 613.4c,
/// 701.11a): `Change::Times` when each side is a multiple of its own amount or 0, a
/// shape refusal when either side names `Affected` some other way, and `None`
/// when neither does. Its amount itself is not [`doubled`]'s: that X is 0 for a negative
/// power (CR 107.1b).
///
/// `filter::obj_ref` still refuses `Affected` and must keep refusing it: the
/// reference means "the object this effect affects" only here, where the walk
/// reads each object's own value. A later lane reading this comment should not
/// "fix" `obj_ref`; this arm is the one home of the reference.
pub(super) fn pump_of_affected(
    power: &Value,
    toughness: &Value,
) -> Option<Result<Change, Refusal>> {
    if !mentions_affected(power) && !mentions_affected(toughness) {
        return None;
    }
    let sides = times(power, Prop::Power).zip(times(toughness, Prop::Toughness));
    Some(
        sides
            .map(|(power, toughness)| Change::Times { power, toughness })
            .ok_or_else(|| shape("pump of the affected object")),
    )
}

/// "Double its power", its toughness or both, once (CR 701.10a to 701.10c): what is below zero goes
/// further down.
fn doubled(a: &Value) -> Result<Change, Refusal> {
    let times = a.get("times").unwrap_or(&Value::Null);
    if kind(times) != Some("Constant") || args(times).int() != Some(1) {
        return Err(shape("a size doubled a number of times"));
    }
    let (power, toughness) = match a.get("stats").and_then(Value::str) {
        Some("Power") => (2, 1),
        Some("Toughness") => (1, 2),
        Some("PowerAndToughness") => (2, 2),
        other => return Err(format!("DoubledStats::{}", other.unwrap_or("?"))),
    };
    Ok(Change::Times { power, toughness })
}

/// One `Change`.
fn change(c: &Value) -> Result<Change, Refusal> {
    let a = args(c);
    match kind(c) {
        Some("DoubleStats") => doubled(a),
        Some("Pump") => {
            let p = a.get("power").unwrap_or(&Value::Null);
            let t = a.get("toughness").unwrap_or(&Value::Null);
            if let Some(c) = pump_of_affected(p, t) {
                return c;
            }
            if let (Ok(power), Ok(toughness)) = (amount(p), amount(t)) {
                Ok(Change::Pump { power, toughness })
            } else {
                Ok(Change::PumpExpr {
                    power: super::filter::number(p)?,
                    toughness: super::filter::number(t)?,
                })
            }
        }
        Some("GrantKeyword") => {
            let k = super::ability::keyword_node(a);
            if let Some(k) = super::mech::with_quality(k) {
                return k.map(Change::GrantKeyword);
            }
            let n = kind(k).unwrap_or("?");
            let k = Keyword::of(n).ok_or_else(|| format!("Keyword::{n}"))?;
            super::statics::grantable(k).map(Change::GrantKeyword)
        }
        Some("GrantAbility") => super::grant::change(a),
        // Layer 6 (CR 613.1f): loses a keyword.
        Some("LosesAbility") => super::statics::lose::change(a),
        Some("GainAbilitiesOf") => super::statics::gain_of(a),
        Some("SetController") => match kind(a) {
            Some("AbilityController") => Ok(Change::Control),
            other => Err(format!("PlayerRef::{}", other.unwrap_or("?"))),
        },
        // A resolved effect's "becomes the colour of your choice" is rewritten
        // by `super::chosen`; without a choice before it, keep the refusal.
        Some("ChosenColor") => Err("Change::ChosenColor".to_owned()),
        other => super::cda::change(c)
            .or_else(|| super::rule::change(c))
            .unwrap_or_else(|| Err(format!("Change::{}", other.unwrap_or("?")))),
    }
}

/// Whom: `EffectSubjects::Objects` of one target, the source or a set. A
/// lane that lowers one change of the effect (`lanes::core_copy`) asks the
/// same question here, so its recipient is the shared lowering's.
pub(crate) fn on(affected: &Value) -> Result<Recipient, Refusal> {
    let Some([(k, objs)]) = affected.obj() else {
        return Err(format!("EffectSubjects::{}", tag(affected)));
    };
    if k != "Objects" {
        return Err(format!("EffectSubjects::{k}"));
    }
    Ok(recipient(set(objs)?))
}

/// Whether `affected` is made only of designated objects: the source, targets
/// (one, or those of one slot), or a union of them ("target creature and
/// target creature", "those creatures"). Targets are fixed as the ability is
/// put on the stack (CR 115.1, 601.2c), so a live effect on them names the
/// same objects a snapshot one does (CR 611.2c), and it lowers as the
/// snapshot. Every other set is read live and refuses.
fn live_designated(affected: &Value) -> bool {
    let Some([(k, objs)]) = affected.obj() else {
        return false;
    };
    k == "Objects" && designated(objs)
}

/// Whether the object reference `o` is one object, known as the effect resolves.
fn fixed(o: &Value) -> bool {
    matches!(
        kind(o),
        Some(
            "Source"
                | "Target"
                | "AttachedTo"
                | "AttachedToCurrentOrLastKnown"
                | "BlockPair"
                | "EventSubject"
                | "Result"
                | "SourceOf"
        )
    )
}

/// The objects of "this creature and target creature": a set of battlefield permanents whose
/// filter names each one, known as the effect resolves (CR 611.2c).
pub(super) fn each_named(objs: &Value) -> Option<Vec<&Value>> {
    let zone = args(objs);
    let shared = zone
        .get("scope")
        .and_then(|s| s.get("Shared"))
        .and_then(Value::str);
    let f = zone
        .get("filter")
        .filter(|_| kind(objs) == Some("Zone") && shared == Some("Battlefield"))
        .filter(|_| zone.get("kind").and_then(Value::str) == Some("Permanent"))?;
    let xs = args(f)
        .arr()
        .filter(|xs| kind(f) == Some("AnyOf") && !xs.is_empty())?;
    let one = |x| Some(args(x)).filter(|o| kind(x) == Some("SameObject") && fixed(o));
    xs.iter().map(one).collect()
}

/// One `ObjectSet` of designated objects, or a non-empty union of them.
fn designated(objs: &Value) -> bool {
    match kind(objs) {
        // A single fixed object determined as the effect resolves (CR 608.2c, 608.2h, 611.2c).
        Some("One") => fixed(args(objs)),
        // Those an earlier instruction moved or dealt damage to are fixed as well (CR 608.2c).
        Some("Zone") => each_named(objs).is_some() || super::results::marked(objs),
        // The objects an earlier instruction made or selected are fixed too (CR 608.2c, 611.2c).
        Some(
            "Targets" | "Created" | "Selected" | "Unselected" | super::lanes::pick_set::KEPT_SET,
        ) => args(objs).int().is_some(),
        // A resolved `Transition` or `Affected` names the specific objects an earlier
        // instruction acted on, not a live zone query (CR 611.2c).
        Some("Transition" | "Affected") => objs.get(super::lanes::m1_thisway::EFFECT).is_some(),
        Some("Union") => {
            let xs = args(objs).arr().unwrap_or(&[]);
            !xs.is_empty() && xs.iter().all(designated)
        }
        _ => false,
    }
}

/// The recipient of one designated set.
pub(crate) fn recipient(s: ObjSet) -> Recipient {
    match s {
        // Wrong on purpose under a mutant: the effect lands on its source.
        ObjSet::One(ObjRef::Target(_)) if crate::toggle::on("targets-effect-on-source") => {
            Recipient::Objects(ObjSet::One(ObjRef::Source))
        }
        ObjSet::One(ObjRef::Target(i)) => Recipient::Target(i),
        s => Recipient::Objects(s),
    }
}

/// The effect's evaluation: a snapshot, or a live one on designated objects
/// (`live_designated`); any other live set refuses.
pub(crate) fn evaluation(a: &Value) -> Result<(), Refusal> {
    let e = a.get("evaluation").unwrap_or(&Value::Null);
    match e.str() {
        Some("Snapshot") => Ok(()),
        Some("LiveObjects") if live_designated(a.get("affected").unwrap_or(&Value::Null)) => Ok(()),
        Some("LiveObjects") if live_rules(a) => Ok(()),
        _ => Err(match a.get("affected").and_then(|on| on.get("Players")) {
            // No set of objects: a rule about a player that no reader took.
            Some(_) => shape("rule about a player"),
            None => format!("EffectEvaluation::{}", tag(e)),
        }),
    }
}

/// Whether `a` is a live evaluation over a battlefield set whose every change
/// only changes the rules ("creatures your opponents control attack this turn
/// if able"). CR 611.2c locks the affected set of an effect that changes
/// characteristics, abilities or control; a rules-only one applies to whatever
/// matches when it is checked, so it is not lowered as a snapshot
/// ([`Recipient::Live`]). A live set with any other change refuses.
fn live_rules(a: &Value) -> bool {
    let Some([(k, objs)]) = a.get("affected").unwrap_or(&Value::Null).obj() else {
        return false;
    };
    let rules_only = a
        .get("changes")
        .and_then(Value::arr)
        .is_some_and(|cs| !cs.is_empty() && cs.iter().all(|c| kind(c) == Some("Rule")));
    k == "Objects" && kind(objs) == Some("Zone") && rules_only
}

/// `on` read under the effect's evaluation: a rules-only live set is
/// [`Recipient::Live`], every other recipient is as [`on`] gives.
pub(crate) fn read_as(a: &Value, on: Recipient) -> Recipient {
    match on {
        Recipient::Objects(s)
            if a.get("evaluation").and_then(Value::str) == Some("LiveObjects")
                && !live_designated(a.get("affected").unwrap_or(&Value::Null))
                && live_rules(a) =>
        {
            Recipient::Live(s)
        }
        on => on,
    }
}

/// Whether `d` is `UntilNextTurn` of the ability's controller, with no
/// argument beyond that (CR 611.2a, 500.1). Another player's turn is not.
pub(crate) fn your_next_turn(d: &Value) -> bool {
    d.obj().is_some_and(|o| o.len() == 1)
        && d.get("UntilNextTurn").is_some_and(|p| {
            kind(p) == Some("AbilityController") && p.get("args").is_none_or(Value::is_null)
        })
}

/// Whether `d` is "until the end of your next turn" (CR 611.2a, 514.2).
pub(crate) fn end_of_your_next_turn(d: &Value) -> bool {
    d.obj().is_some_and(|o| o.len() == 1)
        && d.get("UntilEndOfNextTurn").is_some_and(|p| {
            kind(p) == Some("AbilityController") && p.get("args").is_none_or(Value::is_null)
        })
}

/// Whether `d` is "until the next end step", any player's (CR 611.2a, 513.1).
fn next_end_step(d: &Value) -> bool {
    d.obj().is_some_and(|o| o.len() == 1)
        && d.get("UntilNext").is_some_and(|n| {
            n.obj().is_some_and(|o| o.len() == 2)
                && n.get("players").and_then(kind) == Some("All")
                && n.get("point").and_then(Value::str) == Some("EndStepBegins")
        })
}

/// Whether `d` is "until the next combat phase of its controller ends", of the one target of the effect (CR
/// 611.2a, 511.3).
fn its_next_combat(d: &Value) -> bool {
    let of = |n: &Value| {
        let one = n.get("players").unwrap_or(&Value::Null);
        let object = args(args(one));
        let target = n.obj().is_some_and(|o| o.len() == 2)
            && kind(one) == Some("One")
            && kind(args(one)) == Some("ControllerOf")
            && kind(object) == Some("Target");
        target && n.get("point").and_then(Value::str) == Some("CombatEnds")
    };
    d.obj().is_some_and(|o| o.len() == 1) && d.get("UntilNext").is_some_and(of)
}

/// The player whose next turn `d`, "during that player's next turn", is (CR 611.2a, 500.7).
pub(crate) fn next_turn_of(d: &Value) -> Option<gx_ir::filter::PlayerRef> {
    let p = d.get("DuringNextTurn")?;
    let one = d.obj().is_some_and(|o| o.len() == 1);
    one.then(|| super::filter::player_ref(p).ok()).flatten()
}

/// Whether `d` is `WhileOnBattlefield(Source)`: "for as long as this stays on
/// the battlefield" (CR 611.2b, 610.3). It ends as the source phases out (CR
/// 702.26f), which [`until_source_leaves`] does not.
pub(crate) fn while_source(d: &Value) -> bool {
    d.get("WhileOnBattlefield")
        .is_some_and(|w| kind(w) == Some("Source"))
}

/// Whether `d` is `UntilEvent(Object { LeavesBattlefield, SameObject(Source) })`.
pub(crate) fn until_source_leaves(d: &Value) -> bool {
    d.get("UntilEvent")
        .and_then(|u| u.get("Object"))
        .is_some_and(|o| {
            o.get("event").and_then(Value::str) == Some("LeavesBattlefield")
                && o.get("objects").is_some_and(|x| {
                    kind(x) == Some("SameObject") && kind(args(x)) == Some("Source")
                })
        })
}

/// Whether `d` is `WhileControlled` of the source by the ability's controller:
/// "for as long as you control this" (CR 611.2b, 610.3).
pub(crate) fn while_you_control_source(d: &Value) -> bool {
    d.get("WhileControlled").is_some_and(|w| {
        w.get("object").is_some_and(|o| kind(o) == Some("Source"))
            && w.get("player")
                .is_some_and(|p| kind(p) == Some("AbilityController"))
    })
}

/// Whether `d` is `WhileMatches { object: Source, filter: Tapped }`: "for as
/// long as this remains tapped" (CR 611.2b).
pub(crate) fn while_source_tapped(d: &Value) -> bool {
    d.get("WhileMatches").is_some_and(|w| {
        w.obj().is_some_and(|p| p.len() == 2)
            && w.get("object")
                .is_some_and(|o| kind(o) == Some("Source") && o.obj().is_some_and(|p| p.len() == 1))
            && w.get("filter")
                .is_some_and(|f| kind(f) == Some("Tapped") && f.obj().is_some_and(|p| p.len() == 1))
    })
}

/// The counter kind of `WhileMatches { object, filter: Counters { Greater, k, 0 } }`
/// when `object` is the one object the effect `a` affects, whether written as
/// `Affected` or as the target `affected` names: "for as long as it has a
/// counter on it" (CR 611.2b, 122.1).
pub(crate) fn while_counter(a: &Value) -> Option<&Value> {
    let w = a.get("duration")?.get("WhileMatches")?;
    let (o, f) = (w.get("object")?, w.get("filter")?);
    let one = a.get("affected")?.get("Objects")?;
    let same = match kind(o) {
        Some("Affected") => o.obj()?.len() == 1,
        _ => kind(one) == Some("One") && Some(o) == one.get("args"),
    };
    let fa = args(f);
    let zero = fa
        .get("value")
        .is_some_and(|v| kind(v) == Some("Constant") && args(v).int() == Some(0));
    (w.obj()?.len() == 2
        && same
        && kind(f) == Some("Counters")
        && fa.get("comparison").and_then(Value::str) == Some("Greater")
        && zero)
        .then(|| fa.get("kind"))?
}

/// Whether `a`'s duration is `WhileMatches { object, filter: Tapped }` where `object` is the
/// one object `a` affects: "for as long as it remains tapped" (CR 611.2b).
pub(crate) fn while_affected_tapped(a: &Value) -> bool {
    let Some(w) = a.get("duration").and_then(|d| d.get("WhileMatches")) else {
        return false;
    };
    let (Some(o), Some(f)) = (w.get("object"), w.get("filter")) else {
        return false;
    };
    let Some(one) = a.get("affected").and_then(|x| x.get("Objects")) else {
        return false;
    };
    let same = match kind(o) {
        Some("Affected") => o.obj().is_some_and(|p| p.len() == 1),
        _ => kind(one) == Some("One") && Some(o) == one.get("args"),
    };
    w.obj().is_some_and(|p| p.len() == 2)
        && same
        && kind(f) == Some("Tapped")
        && f.obj().is_some_and(|p| p.len() == 1)
}

/// Credits the `WhileMatches` object of `a` that [`while_counter`] or [`while_affected_tapped`]
/// found equal to the target `affected` names: what lowering `affected` read since `since`
/// is that object, read (#3536).
fn read_counter_object(a: &Value, since: crate::fields::Mark) {
    let one = a.get("affected").and_then(|x| x.get("Objects"));
    let w = a.get("duration").and_then(|d| d.get("WhileMatches"));
    if let (Some(one), Some(o)) = (one, w.and_then(|w| w.get("object")))
        && kind(o) != Some("Affected")
        && (while_counter(a).is_some() || while_affected_tapped(a))
    {
        crate::fields::read_rewritten(since, o, args(one));
    }
}

/// The duration of `a` read by [`while_counter`]: its counter kind lowered, or
/// the refusal naming the kind the engine has no id for.
fn counter_duration(a: &Value) -> Result<Duration, Refusal> {
    let k = while_counter(a).ok_or_else(|| shape("counter duration"))?;
    let on = crate::toggle::on;
    Ok(match () {
        _ if on("while-source-never-ends") => Duration::Indefinite,
        _ if on("while-counter-ends-with-turn") => Duration::EndOfTurn,
        _ => Duration::WhileAffectedHasCounter(super::counter::object_kind(k)?),
    })
}

/// "Until the source leaves the battlefield" (CR 611.2a, 702.26d), with its wrong lowerings.
fn leaves_duration(d: &Value) -> Option<Duration> {
    let on = crate::toggle::on;
    until_source_leaves(d).then(|| match () {
        _ if on("while-source-never-ends") => Duration::Indefinite,
        _ if on("while-source-ends-with-turn") => Duration::EndOfTurn,
        _ if on("until-leaves-is-while-here") => Duration::WhileSourcePhasedIn,
        _ => Duration::WhileSourceOnBattlefield,
    })
}

/// The "for as long as" durations of the source (CR 611.2b): it stays on the
/// battlefield, its ability's controller controls it, or it remains tapped.
/// Wrong lowerings sit behind toggles for the scenarios' wrong engines.
pub(super) fn while_duration(d: &Value) -> Option<Duration> {
    let on = crate::toggle::on;
    if while_source(d) {
        return Some(match () {
            _ if on("while-source-never-ends") => Duration::Indefinite,
            _ if on("while-source-ends-with-turn") => Duration::EndOfTurn,
            // What saves from before CR 702.26f was kept hold.
            _ if on("while-here-is-until-leaves") => Duration::WhileSourceOnBattlefield,
            _ => Duration::WhileSourcePhasedIn,
        });
    }
    if while_you_control_source(d) {
        return Some(match () {
            _ if on("while-source-never-ends") => Duration::Indefinite,
            _ if on("while-controlled-ends-with-turn") => Duration::EndOfTurn,
            _ if on("while-controlled-ignores-control") => Duration::WhileSourcePhasedIn,
            _ => Duration::WhileYouControlSource,
        });
    }
    while_tapped(d)
}

/// The durations that end as the source untaps (CR 611.2b): alone, or with its control.
fn while_tapped(d: &Value) -> Option<Duration> {
    let on = crate::toggle::on;
    let alone = while_source_tapped(d);
    if !alone && !while_controlled_and_tapped(d) {
        return None;
    }
    Some(match () {
        _ if on("while-source-never-ends") => Duration::Indefinite,
        _ if on("while-tapped-ends-with-turn") => Duration::EndOfTurn,
        _ if alone => Duration::WhileSourceTapped,
        _ => Duration::WhileYouControlTappedSource,
    })
}

/// Whether `d` is "for as long as you control this and it remains tapped", which ends with either
/// (CR 611.2b).
fn while_controlled_and_tapped(d: &Value) -> bool {
    let Some([a, b]) = d.get("Either").and_then(Value::arr) else {
        return false;
    };
    while_you_control_source(a) && while_source_tapped(b)
        || while_source_tapped(a) && while_you_control_source(b)
}

/// A `ChangeSpell` of one spell, written as the continuous effect it makes: with no stated end
/// (CR 611.2a), or until the end its one `Continuing` change names. It goes with the spell to the
/// permanent it becomes (CR 400.7a). `None` for the next spell a player casts.
pub(crate) fn spell_change(a: &Value) -> Option<Value> {
    let one = a.get("subject")?.get("One")?;
    let changes = a.get("changes")?;
    let (changes, until) = match changes.arr()? {
        [c] if kind(c) == Some("Continuing") => {
            (args(c).get("changes")?, args(c).get("until")?.clone())
        }
        _ => (changes, Value::Str("Indefinite".into())),
    };
    let node = |k: &str| Value::Obj(vec![("kind".into(), Value::Str(k.into()))]);
    let objects = Value::Obj(vec![
        ("args".into(), one.clone()),
        ("kind".into(), Value::Str("One".into())),
    ]);
    Some(Value::Obj(vec![
        (
            "affected".into(),
            Value::Obj(vec![("Objects".into(), objects)]),
        ),
        ("changes".into(), changes.clone()),
        ("duration".into(), until),
        ("evaluation".into(), Value::Str("Snapshot".into())),
        ("source".into(), node("Source")),
    ]))
}

/// The effect of a `ChangeSpell` ([`spell_change`]).
pub(crate) fn spell_effect(a: &Value) -> Result<Effect, Refusal> {
    if let Some(e) = super::costred::next_spell(a) {
        return e;
    }
    if let Some(e) = super::mech::kw3::cast_grant::next_spell(a) {
        return e;
    }
    if let Some(e) = super::counter::spell_enters_with(a) {
        return e;
    }
    if let Some(e) = super::effect_on::resolves::rebound(a) {
        return e;
    }
    let since = crate::fields::mark();
    let made = spell_change(a).ok_or_else(|| shape("next spell cast"))?;
    let mut e = effect(&made)?;
    // The one spell, not the event's group: what it was given it keeps (CR 400.7a).
    if let Effect::Continuous(c) = &mut e
        && c.on == Recipient::Objects(ObjSet::EventGroup)
    {
        c.on = Recipient::Objects(ObjSet::One(ObjRef::EventSubject));
    }
    let (on, new) = (a.get("subject"), made.get("affected"));
    if let (Some(x), Some(y)) = (
        on.and_then(|s| s.get("One")),
        new.and_then(|s| s.get("Objects")),
    ) {
        crate::fields::read_rewritten(since, x, args(y));
    }
    let whole = a.get("changes");
    let from = match whole.and_then(Value::arr) {
        Some([c]) if kind(c) == Some("Continuing") => args(c).get("changes"),
        _ => whole,
    };
    if let (Some(x), Some(y)) = (from, made.get("changes")) {
        crate::fields::read_rewritten(since, x, y);
    }
    Ok(e)
}

/// The duration `d` of an effect that a point of the game ends, whatever becomes of its source
/// (CR 611.2a): the one reader of these for continuous and for replacement effects.
pub(super) fn clock(d: &Value) -> Option<Duration> {
    match d.str() {
        Some("EndOfTurn") => Some(Duration::EndOfTurn),
        // CR 500.5a, 511.2: "this combat" and "until end of combat" end as the combat phase ends.
        // Wrong lowering: they last the turn.
        Some("EndOfCombat") if crate::toggle::on("end-of-combat-lasts-the-turn") => {
            Some(Duration::EndOfTurn)
        }
        Some("EndOfCombat") => Some(Duration::EndOfCombat),
        _ if end_of_your_next_turn(d) => Some(Duration::EndOfYourNextTurn),
        // Wrong lowering: it lasts through this turn's cleanup.
        _ if next_end_step(d) && crate::toggle::on("until-next-end-step-is-this-turn") => {
            Some(Duration::EndOfTurn)
        }
        _ if next_end_step(d) => Some(Duration::UntilNextEndStep),
        _ if its_next_combat(d) => Some(Duration::EndOfItsNextCombat),
        _ if let Some(p) = next_turn_of(d) => Some(Duration::DuringNextTurnOf(p)),
        _ => your_next_turn(d).then_some(Duration::UntilYourNextTurn),
    }
}

/// The parts of one `CreateContinuousEffect` that every change shares: an
/// until-end-of-turn duration (CR 611.2a), its evaluation, and its source.
pub(crate) fn check_effect(a: &Value) -> Result<Duration, Refusal> {
    let d = a.get("duration").unwrap_or(&Value::Null);
    let dur = match d.str() {
        _ if let Some(dur) = clock(d) => dur,
        // CR 611.2a: no stated end; the effect lasts as long as the game does.
        Some("Indefinite") => Duration::Indefinite,
        // CR 611.2a, 400.7j: "until this card is cast from exile".
        _ if d.get("UntilCast").and_then(kind) == Some("Source") => Duration::UntilSourceCast,
        _ if while_counter(a).is_some() => counter_duration(a)?,
        _ if while_affected_tapped(a) => Duration::WhileAffectedTapped,
        _ if d.get("UntilPaid").is_some() => until_paid(a, d.get("UntilPaid").unwrap_or(d))?,
        _ => while_duration(d)
            .or_else(|| leaves_duration(d))
            .ok_or_else(|| format!("Duration::{}", tag(d)))?,
    };
    evaluation(a)?;
    if kind(a.get("source").unwrap_or(&Value::Null)) != Some("Source") {
        return Err(shape("effect source"));
    }
    Ok(dur)
}

/// "You may pay `cost` to end this effect" (CR 116.2c, 611.2a), of an effect `a` by which its source loses the
/// ability that makes it: the cost, of mana alone, and the one who may pay, the ability's controller.
fn until_paid(a: &Value, paid: &Value) -> Result<Duration, Refusal> {
    let bad = || shape("effect until paid");
    super::statics::check_keys(paid, &["cost", "player"])?;
    let who = paid.get("player").and_then(kind) == Some("AbilityController");
    let gone = a.get("changes").and_then(Value::arr).unwrap_or(&[]);
    if !who || !gone.iter().any(loses_this) {
        return Err(bad());
    }
    let Some([part]) = paid.get("cost").and_then(|c| c.get("parts")?.arr()) else {
        return Err(bad());
    };
    let mana = part.get("Mana").ok_or_else(bad)?;
    Ok(Duration::UntilPaid(super::ability::costs::mana_cost(mana)?))
}

/// Whether the change `c` is "loses this ability" (CR 613.1f), which [`Duration::UntilPaid`] says.
fn loses_this(c: &Value) -> bool {
    let t = args(args(c));
    kind(c) == Some("LosesAbility")
        && kind(args(c)) == Some("Term")
        && t.get("family").and_then(Value::str) == Some("CheckHasable")
        && t.get("form").and_then(Value::str) == Some("ThisAbility")
        && (t.get("operands").and_then(Value::arr)).is_some_and(<[Value]>::is_empty)
}

/// The changes of the effect `a`, but for the loss of the ability that `duration` says ([`until_paid`]).
fn changes_of(a: &Value, duration: Duration) -> Result<Vec<Change>, Refusal> {
    let paid = matches!(duration, Duration::UntilPaid(_));
    let changes = (a.get("changes").and_then(Value::arr).unwrap_or(&[]).iter())
        .filter(|c| !(paid && loses_this(c)))
        .map(|c| super::grant::expand(c, change))
        .collect::<Result<Vec<_>, _>>()?
        .concat();
    if changes.is_empty() {
        return Err(shape("effect with no change"));
    }
    // CR 613.4b: a base power and a base toughness that are worked out apart are one size, set at once.
    if let [
        Change::SetBasePtExpr {
            power: power @ Some(_),
            toughness: None,
        },
        Change::SetBasePtExpr {
            power: None,
            toughness: toughness @ Some(_),
        },
    ] = &changes[..]
    {
        let (power, toughness) = (power.clone(), toughness.clone());
        return Ok(vec![Change::SetBasePtExpr { power, toughness }]);
    }
    Ok(changes)
}

/// The effect that gives `changes` to `on` for `duration`: a continuous one, but "can't be regenerated
/// this turn" is noted on the objects it names now (CR 701.19c, 611.2a). A set read live keeps its refusal.
fn made(duration: Duration, changes: Vec<Change>, on: Recipient) -> Effect {
    let ban = matches!(&changes[..], [Change::Rule(r)] if **r == Rule::CantBeRegenerated);
    if ban && duration == Duration::EndOfTurn {
        match on {
            Recipient::Target(i) => {
                return Effect::CantBeRegenerated(ObjSet::One(ObjRef::Target(i)));
            }
            Recipient::Objects(s) => return Effect::CantBeRegenerated(s),
            _ => {}
        }
    }
    Effect::Continuous(Continuous {
        duration,
        changes,
        on,
    })
}

/// An effect that gives protection from each of the colours of one object (CR 702.16a): what else it
/// does, then for each colour the object has as the effect begins protection from that colour (CR
/// 611.2c, 608.2h). `None` for any other effect.
pub(super) fn protection_from_colours(a: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    use super::mech::{ColoursOf, each_colour, node};
    let changes = a.get("changes")?.arr()?;
    let at = changes.iter().position(|c| each_colour(c).is_some())?;
    let (ColoursOf::One(object), each) = each_colour(changes.get(at)?)? else {
        return None;
    };
    let giving = |changes: Vec<Value>| -> Result<Vec<Effect>, Refusal> {
        let since = crate::fields::mark();
        let whole = super::anyof::with(a, "changes", &Value::Arr(changes));
        let made = effects_of(&whole)?;
        crate::fields::read_rewritten(since, a, &whole);
        Ok(made)
    };
    Some((|| {
        let mut rest = changes.to_vec();
        rest.remove(at);
        let mut out = if rest.is_empty() {
            Vec::new()
        } else {
            giving(rest)?
        };
        for (test, change) in each {
            // Wrong lowering (scenario mutant): from every colour, whatever the object has.
            if crate::toggle::on("protection-from-colours-it-lacks") {
                out.extend(giving(vec![change])?);
                continue;
            }
            let test = Value::Obj(vec![
                ("filter".into(), test),
                ("object".into(), object.clone()),
            ]);
            out.push(Effect::If {
                cond: super::flow::condition(&node("ObjectMatches", test))?,
                then: giving(vec![change])?,
                otherwise: Vec::new(),
            });
        }
        Ok(out)
    })())
}

/// The arguments of one `CreateContinuousEffect`, expanding an
/// `ObjectSet::Union` into one effect per arm.
pub fn effects_of(a: &Value) -> Result<Vec<Effect>, Refusal> {
    let duration = check_effect(a)?;
    let affected = a.get("affected").unwrap_or(&Value::Null);
    let Some([(k, objs)]) = affected.obj() else {
        return Err(format!("EffectSubjects::{}", tag(affected)));
    };
    if k != "Objects" {
        return Err(format!("EffectSubjects::{k}"));
    }
    let mut sets = Vec::new();
    let since = crate::fields::mark();
    match each_named(objs) {
        Some(xs) => {
            for x in xs {
                sets.push(ObjSet::One(super::filter::obj_ref(x)?));
            }
        }
        None => super::filter::set_list(objs, &mut sets)?,
    }
    read_counter_object(a, since);
    let changes = changes_of(a, duration)?;
    Ok(sets
        .into_iter()
        .map(|s| {
            let on = read_as(a, recipient(s));
            made(duration, changes.clone(), on)
        })
        .collect())
}

/// `e`, or where it gives protection from the colour its source chose (CR 607.2d, 702.16a) one effect
/// for each colour, made if it is the chosen one: the colour is fixed as the effect begins (CR 611.2c,
/// 608.2h), and none is given by a source that chose none.
pub(super) fn of_chosen_colour(e: Effect) -> Vec<Effect> {
    let chosen = |c: &Change| matches!(c, Change::GrantKeyword(Keyword::ProtectionFrom(q)) if **q == Filter::ChosenColour);
    let Effect::Continuous(x) = &e else {
        return vec![e];
    };
    if !x.changes.iter().any(chosen) {
        return vec![e];
    }
    let of = |n: u8| {
        let mut x = x.clone();
        for c in x.changes.iter_mut().filter(|c| chosen(c)) {
            *c = Change::GrantKeyword(Keyword::Protection(1 << n));
        }
        // Wrong lowering (scenario mutant): white is the chosen colour.
        let is = if crate::toggle::on("source-colour-is-white") {
            Num::Fixed(0)
        } else {
            Num::Expr(Box::new(Expr::ChosenColour))
        };
        Effect::If {
            cond: Cond::Compare(is, Cmp::Eq, Num::Fixed(n.into())),
            then: vec![Effect::Continuous(x)],
            otherwise: Vec::new(),
        }
    };
    (0..5).map(of).collect()
}

/// A control change with no end of the source or of one target permanent, to a target player,
/// or of the source to the player who attacked, in the body of a batch of unblocked attackers
/// (CR 613.1b, 611.2a, 608.2c): `GainControlThen` with nothing after it. `None` for any other
/// effect.
fn player_gains_one(a: &Value) -> Option<Result<Effect, Refusal>> {
    let [ch] = a.get("changes")?.arr()? else {
        return None;
    };
    let one = a.get("affected")?.get("Objects")?;
    let ok = kind(ch) == Some("SetController")
        && match kind(args(ch)) {
            Some("Target") => true,
            // CR 603.2: the player the event is about, whoever controls the source by then.
            Some("EventSubject") => true,
            // CR 608.2h: who controls the object, or last controlled it.
            Some("ControllerOf") => true,
            // CR 506.2: the active player of the combat phase.
            Some("AttackingPlayer") => true,
            _ => false,
        }
        && a.get("duration").and_then(Value::str) == Some("Indefinite")
        && a.get("evaluation").and_then(Value::str) == Some("Snapshot")
        && kind(a.get("source")?) == Some("Source")
        && kind(one) == Some("One")
        // "Bound": each of a word's picks in turn (`xrun::of_given`).
        && matches!(kind(args(one)), Some("Source" | "Target" | "EventSubject" | "Bound"));
    ok.then(|| {
        let to = super::filter::player_ref(args(ch))?;
        // Scoped wrong compile (CR 613.1b): the ability's controller gains control instead.
        let to = if kind(args(ch)) == Some("ControllerOf")
            && crate::toggle::on("that-controller-gains-is-you")
        {
            PlayerRef::You
        } else {
            to
        };
        Ok(Effect::GainControlThen(
            to,
            super::filter::obj_ref(args(one))?,
            Vec::new(),
        ))
    })
}

/// A player chosen as the ability resolves gains control of the source or of a target, for good
/// (CR 608.2d, 613.1b, 611.2a): `GainControlThen` to that player (`players::chosen` binds them).
/// `None` for any other effect.
pub(super) fn chosen_gains(a: &Value) -> Option<Result<Effect, Refusal>> {
    crate::fields::attempt(|| {
        let [ch] = a.get("changes")?.arr()? else {
            return None;
        };
        let to = args(ch);
        let ok = kind(ch) == Some("SetController")
            && kind(to) == Some("Bound")
            && a.get("duration").and_then(Value::str) == Some("Indefinite")
            && a.get("evaluation").and_then(Value::str) == Some("Snapshot")
            && kind(a.get("source")?) == Some("Source");
        let object = match on(a.get("affected").filter(|_| ok)?).ok()? {
            Recipient::Target(i) => ObjRef::Target(i),
            Recipient::Objects(ObjSet::One(o @ (ObjRef::Source | ObjRef::Target(_)))) => o,
            _ => return None,
        };
        let to = super::filter::player_ref(to);
        Some(to.map(|p| Effect::GainControlThen(p, object, Vec::new())))
    })
}

/// `Repeat { body, times }` of a `CreateContinuousEffect` until end of turn (CR 608.2c). The sizes add up and a keyword gained twice
/// is one keyword (CR 613.4c, 702.19g), so it is one effect of `times` in each size of 1, and
/// no effect at all when `times` is 0. Any other body refuses `shape:repeat`.
pub(super) fn repeated(a: &Value) -> Result<Effect, Refusal> {
    let (body, times) = (
        a.get("body").unwrap_or(&Value::Null),
        a.get("times").unwrap_or(&Value::Null),
    );
    let e = args(body);
    if kind(body) != Some("CreateContinuousEffect")
        || e.get("duration").and_then(Value::str) != Some("EndOfTurn")
        || e.get("evaluation").and_then(Value::str) != Some("Snapshot")
    {
        return Err(shape("repeat"));
    }
    let size = |c: &Value, k: &str| -> Result<Value, Refusal> {
        let n = args(c).get(k).unwrap_or(&Value::Null);
        match args(n).int().filter(|_| kind(n) == Some("Constant")) {
            Some(0) => Ok(n.clone()),
            Some(1) => Ok(times.clone()),
            _ => Err(shape("repeat")),
        }
    };
    let changes = e.get("changes").and_then(Value::arr).unwrap_or(&[]);
    let changes = changes.iter().map(|c| match kind(c) {
        Some("GrantKeyword") => Ok(c.clone()),
        Some("Pump") => {
            let sized = with(args(c), "power", size(c, "power")?);
            Ok(with(
                c,
                "args",
                with(&sized, "toughness", size(c, "toughness")?),
            ))
        }
        _ => Err(shape("repeat")),
    });
    let whole = with(e, "changes", Value::Arr(changes.collect::<Result<_, _>>()?));
    let since = crate::fields::mark();
    let once = effect(&whole)?;
    crate::fields::read_rewritten(since, e, &whole);
    let least = if crate::toggle::on("repeated-at-least-once") {
        0
    } else {
        1
    };
    Ok(Effect::If {
        cond: Cond::Compare(number(times)?, Cmp::Ge, Num::Fixed(least)),
        then: vec![once],
        otherwise: Vec::new(),
    })
}

/// The arguments of one `CreateContinuousEffect`.
pub fn effect(a: &Value) -> Result<Effect, Refusal> {
    if let Some(r) = super::each_object::by_its_defender(a) {
        return r;
    }
    if let Some(r) = chosen_gains(a) {
        return r;
    }
    if let Some(r) = super::players::chosen::most_gains(a) {
        return r;
    }
    if let Some(r) = player_gains_one(a) {
        return r;
    }
    let duration = check_effect(a)?;
    let since = crate::fields::mark();
    let on = read_as(a, on(a.get("affected").unwrap_or(&Value::Null))?);
    read_counter_object(a, since);
    let changes = changes_of(a, duration)?;
    if super::cda::adds_for_becomes(&changes) {
        return Err(shape("named artifact with its other types"));
    }
    // A wrong lowering for a scenario's wrong engine: "may attack although it
    // has defender" lasts as long as the game does, not until end of turn.
    let duration = if crate::toggle::on("ignore-defender-never-ends")
        && changes.contains(&Change::Rule(Box::new(Rule::IgnoreDefender)))
    {
        Duration::Indefinite
    } else {
        duration
    };
    Ok(made(duration, changes, on))
}
