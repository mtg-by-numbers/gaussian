//! `gx-front::lower::effect_on::resolves`: where a spell goes instead of to a graveyard as it resolves,
//! and what is done with the card there (CR 608.2n, 614.1a, 614.6).
//!
//! | Parser form of the one effect on the spell | what the replacement does |
//! |---|---|
//! | `ResolvesIntoExileInsteadOfGraveyard`; `AsResolves [ExileResolvingSpell]` | exile, and the card is exiled with the source (CR 607.2a) |
//! | `ResolvesIntoExileInsteadOfGraveyardWithACounter [counter]` | exile with the counter on it |
//! | `AsResolves [ExileResolvingSpellAndPlotIt]` | exile, and it becomes plotted (CR 702.170d) |
//! | `AsResolves [ExileResolvingSpellWithNumberCountersOfTypeAndEffects [n, counter, [suspend]]]` | exile with the counters, and it gains suspend (CR 702.62a) |
//! | `AsResolves [Program: exile it, then instructions]` | exile, and the instructions are followed about the card there |
//! | `GrantAbility(Rebound)` (a `ChangeSpell`) | rebound (CR 702.88a) |
//!
//! Each is an `Effect::MakePrinted` of `Repl::AsResolves` for that one spell: a replacement effect of its
//! own, which the spell's controller orders with any other (CR 616.1), and which is over with the turn, for
//! no spell outlives it (CR 514.3a, 724.1b).

use super::super::{Refusal, ability, args, counter, evsubj, filter, kind, null, shape};
use super::{field, gain, node};
use crate::fields;
use crate::json::Value;
use gx_ir::ability::{Repl, ResolvesTo};
use gx_ir::continuous::Duration;
use gx_ir::effect::{Body, Effect, ExiledGain};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Relation};
use gx_ir::flow::Cond;
use gx_ir::shield::{BodyAct, BodyOn, BodyStep, MadePrinted};

/// The operands of the one `Term` of `family` that `v` lists, with its form.
fn term<'a>(v: &'a Value, family: &str) -> Option<(&'a str, &'a [Value])> {
    let t = args(v);
    let of = kind(v) == Some("Term") && field(t, "family").str() == Some(family);
    of.then(|| Some((field(t, "form").str()?, field(t, "operands").arr()?)))?
}

/// `n` counters of the kind `k` on the card, as it arrives.
fn put(k: &Value, n: u8) -> Result<BodyStep, Refusal> {
    Ok(BodyStep {
        act: BodyAct::Put(counter::object_kind(k)?, BodyOn::Affected),
        times: 0,
        fixed: n,
        prevented: false,
    })
}

/// The text `body` about the card, which it names as the object beside its event's.
fn text(body: Body) -> BodyStep {
    BodyStep {
        act: BodyAct::Run(Box::new(body)),
        times: 0,
        fixed: 1,
        prevented: false,
    }
}

/// The card gains `what` in exile.
fn gains(what: ExiledGain) -> BodyStep {
    let it = ObjSet::One(ObjRef::EventOther);
    text(Body {
        effects: vec![Effect::ExiledGains(it, what)],
        ..Body::default()
    })
}

/// What is done with the card that the one effect `e` of an `EffectOn` exiles; `None` for any other effect.
fn then(e: &Value) -> Option<Result<Vec<BodyStep>, Refusal>> {
    let refused = || Some(Err(shape("what a spell does as it resolves")));
    match term(e, "SpellEffect")? {
        ("ResolvesIntoExileInsteadOfGraveyard", []) => Some(Ok(vec![gains(ExiledGain::Linked)])),
        ("ResolvesIntoExileInsteadOfGraveyardWithACounter", [k]) => {
            Some(put(k, 1).map(|s| vec![s]))
        }
        ("AsResolves", [does]) if kind(does) == Some("Program") => Some(program(args(does))),
        ("AsResolves", [does]) if kind(does) == Some("List") => {
            let Some([one]) = args(does).arr() else {
                return refused();
            };
            match term(one, "ResolveAction") {
                Some(("ExileResolvingSpell", [])) => Some(Ok(vec![gains(ExiledGain::Linked)])),
                Some(("ExileResolvingSpellAndPlotIt", [])) => {
                    Some(Ok(vec![gains(ExiledGain::Plotted)]))
                }
                Some((
                    "ExileResolvingSpellWithNumberCountersOfTypeAndEffects",
                    [n, k, effects],
                )) => Some(with_counters(n, k, effects)),
                _ => refused(),
            }
        }
        ("AsResolves", _) => refused(),
        _ => None,
    }
}

/// `n` counters `k` on the card, and the one thing it gains.
fn with_counters(n: &Value, k: &Value, effects: &Value) -> Result<Vec<BodyStep>, Refusal> {
    let refused = || shape("what a spell does as it resolves");
    let n = (kind(n) == Some("Number"))
        .then(|| args(n))
        .ok_or_else(refused)?;
    let n = super::super::replace_body::constant(n).ok_or_else(refused)?;
    let gives = Value::Obj(vec![("effects".into(), args(effects).clone())]);
    let what = (kind(effects) == Some("List"))
        .then(|| gain(&gives))
        .flatten();
    Ok(vec![put(k, n)?, gains(what.ok_or_else(refused)?)])
}

/// "Exile that card instead ... If you do, ...": the move of the program `p` is the replacement's own, and the
/// rest is followed about the card it made.
fn program(p: &Value) -> Result<Vec<BodyStep>, Refusal> {
    let refused = || shape("what a spell does as it resolves");
    let [first, rest @ ..] = field(p, "instructions").arr().unwrap_or(&[]) else {
        return Err(refused());
    };
    let op = field(args(first), "operation");
    let of = field(args(op), "objects");
    let exiled = kind(first) == Some("Effect")
        && kind(op) == Some("Move")
        && super::exiles(args(op))
        && field(field(field(args(op), "destination"), "Exile"), "visibility").str()
            == Some("FaceUp")
        && kind(of) == Some("One")
        && kind(args(of)) == Some("Affected");
    if !exiled || rest.is_empty() {
        return Err(refused());
    }
    let moved = super::in_exile(field(args(first), "result"));
    let there = node("One", node("EventStackObject", Value::Null));
    let whole = Value::Obj(vec![("instructions".into(), Value::Arr(rest.to_vec()))]);
    // From the original, not from `whole`: what is compared there is noted as read there.
    let named: Vec<Value> = rest.iter().map(|v| named(v, &moved, &there)).collect();
    let copy = Value::Obj(vec![("instructions".into(), Value::Arr(named))]);
    let since = fields::mark();
    let body = evsubj::beside(|| ability::body(Some(&copy), Vec::new()))?;
    fields::read_rewritten(since, &whole, &copy);
    Ok(vec![text(body)])
}

/// `v` with each `from` in it written as `to`.
fn named(v: &Value, from: &Value, to: &Value) -> Value {
    match v {
        // Equal in every member, so it names what this very exile moved.
        v if v == from => {
            fields::consume(v, "CR 400.7: the card this exile made, compared whole");
            to.clone()
        }
        Value::Obj(m) => {
            let each = |(k, v): &(String, Value)| (k.clone(), named(v, from, to));
            Value::Obj(m.iter().map(each).collect())
        }
        Value::Arr(all) => Value::Arr(all.iter().map(|v| named(v, from, to)).collect()),
        v => v.clone(),
    }
}

/// The replacement of where the one spell `spell` goes as it resolves.
pub(super) fn made(spell: ObjRef, to: ResolvesTo, then: Vec<BodyStep>) -> Effect {
    let moved = Repl::AsResolves(Filter::SameObject(ObjRef::Source), to);
    let repl = match then.as_slice() {
        [] => moved,
        _ => Repl::MovedThen {
            moved: Box::new(moved),
            then,
        },
    };
    Effect::MakePrinted(Box::new(MadePrinted {
        repl,
        on: None,
        it: Some(spell),
        until: Duration::EndOfTurn,
        once: true,
        whole: false,
    }))
}

/// The spell of the event that `objects` names: one is cast at a time (CR 601.2i), so the group of it is that
/// spell.
fn one(objects: &Value) -> Result<ObjRef, Refusal> {
    match filter::set(objects)? {
        ObjSet::One(ObjRef::EventSubject) | ObjSet::EventGroup => Ok(ObjRef::EventSubject),
        _ => Err(shape("effect on an object subject")),
    }
}

/// The `EffectOn` `a` that sends one spell elsewhere as it resolves, or `None` for any other.
pub(super) fn effect(a: &Value) -> Option<Result<Effect, Refusal>> {
    let [e] = field(a, "effects").arr()? else {
        return None;
    };
    let then = then(e)?;
    // "Instead of putting it into your graveyard": a spell of another owner never goes there (CR 608.2n), and the
    // tree does not say it. The other texts are about a spell cast from its owner's hand, or name any graveyard.
    // Wrong lowering (scenario mutant): another player's card is exiled too.
    let yours = term(e, "SpellEffect")
        .is_some_and(|(_, of)| of.first().is_some_and(|p| kind(p) == Some("Program")))
        && !crate::toggle::on("resolved-spell-of-any-owner");
    let objects = field(a, "subject").get("Objects");
    let Some(objects) = objects.filter(|_| null(a.get("until"))) else {
        return Some(Err(shape("effect on an object subject")));
    };
    let read = || {
        let spell = one(objects)?;
        let e = made(spell, ResolvesTo::Exile, then?);
        Ok(if yours {
            Effect::If {
                cond: Cond::EventSubjectIs(Filter::Owner(Relation::You)),
                then: vec![e],
                otherwise: Vec::new(),
            }
        } else {
            e
        })
    };
    Some(read())
}

/// The `ChangeSpell` `a` that gives one spell rebound (CR 702.88a), or `None` for any other. It says nothing of
/// a spell that was not cast from a hand, and whoever gives it to one is refused by the trigger's own event.
pub(in crate::lower) fn rebound(a: &Value) -> Option<Result<Effect, Refusal>> {
    let [c] = field(a, "changes").arr()? else {
        return None;
    };
    let x = args(args(c));
    let gives = kind(c) == Some("GrantAbility")
        && kind(args(c)) == Some("Mechanic")
        && field(x, "mechanic").str() == Some("Rebound")
        && ["amount", "cost", "filter"].iter().all(|k| null(x.get(k)));
    let it = field(a, "subject").get("One").filter(|_| gives)?;
    let set = node("One", it.clone());
    Some(one(&set).map(|o| made(o, ResolvesTo::Rebound, Vec::new())))
}
