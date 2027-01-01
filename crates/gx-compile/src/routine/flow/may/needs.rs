//! `gx-compile::routine::flow::may::needs`: what has to be true for an action to be possible (CR 608.2d), in one
//! list ([`needs`]) for the question of a "you may" and for each option of a choice.
//!
//! Design: [02-ir-program-filters.md](../../../../../../docs/hld/02-ir-program-filters.md) "Routine compile".

use super::{source_copies, up_to};
use crate::filter::Refusal;
use crate::routine::{Compiled, Text, evmember, flow::test, follow};
use gx_ir::arith::Expr;
use gx_ir::effect::{
    AttachHost, Counter, CounterAct, CounterHolder, Effect, KeywordAct, PickedCounter,
};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
use gx_ir::flow::Cond as C;
use gx_ir::value::{Cmp, Value};

/// One thing that has to be true for an action to be possible ([`needs`]).
enum Need {
    /// The object, the same as ever (CR 400.7), is on the battlefield and passes the filter.
    There(ObjRef, Filter),
    /// The condition holds.
    Holds(C),
    /// The card could enter attached to some permanent of the set, if it is an Aura; an Equipment enters unattached
    /// (CR 303.4i, 301.5e).
    AuraHost(ObjRef, ObjSet),
    /// Some object of the set is still where the ability finds it.
    Found(ObjSet),
    /// The object can make the `SET_FACE` change `code` (CR 701.27, 701.28, 710.4).
    Face(ObjRef, u8),
    /// The object can be turned face up: it is face down and its card is not an instant or
    /// sorcery (CR 701.40g, 701.58g, 708.8).
    TurnUp(ObjRef),
    /// Register `r` says so: the source was still there for this body to exile it (CR 400.7).
    Was(u8),
}

/// The one object `s` is, by a name [`Need::There`] can ask about.
fn one(s: &ObjSet) -> Option<ObjRef> {
    match s {
        ObjSet::One(o) => Some(*o),
        ObjSet::EventGroup => Some(ObjRef::EventSubject),
        _ => None,
    }
}

/// What has to be true for the action `e` to be possible, all of it (CR 608.2d: an impossible option can't be
/// chosen); empty for an action the state of the objects it names can't make impossible. This is the one list:
/// an optional step (`first_can`) and an option of a choice ([`crate::routine::choose_among`]) ask it.
///
/// Only an untapped permanent can be tapped and only a tapped one untapped (CR 701.26a, 701.26b), only a
/// face-down one turned face up (CR 708.8). Counters are removed where that many are (CR 122.1). A permanent that
/// has left is not transformed, flipped, attached or attached to (CR 701.3b), exchanged (CR 701.12a) or suspected,
/// and gets no counter.
///
/// What effects forbid is asked by the engine as it comes to the question, and so are a fight (CR 701.14b) and
/// moved counters (CR 122.5), which hang on more than what is named here: `gx_core::exec::choice`.
///
/// A question is withheld only when nothing at all could happen; in doubt it is asked. What reads an object as it last
/// existed (CR 608.2h) needs nothing of it here, and several of one action are asked while one can be done ([`run`]).
///
/// An action on all of a set is never impossible: it applies to however many there are, none too (as the
/// discard of an empty hand). The wrong compile asks about a set as well. An attachment to the permanent it is
/// attached to does nothing (CR 701.3b), but the rules don't call it impossible, so it is offered.
fn needs(e: &Effect, t: &Text<'_>) -> Vec<Need> {
    let not = |f| Filter::Not(Box::new(f));
    let is = |o: ObjRef, f| match o {
        // A required target that is gone leaves the instruction nothing to do, and the ability doesn't resolve
        // for it alone (CR 608.2b); an "up to one" target may be none.
        ObjRef::Target(i) if f == Filter::Any && !up_to(i, t) => None,
        ObjRef::Source | ObjRef::EventSubject | ObjRef::Target(_) => Some(Need::There(o, f)),
        _ if f == Filter::Any => None,
        _ => Some(Need::There(o, f)),
    };
    let there = |list: &[ObjRef]| list.iter().filter_map(|o| is(*o, Filter::Any)).collect();
    let state = |s: &ObjSet, f| match one(s) {
        Some(o) => is(o, f).into_iter().collect(),
        None if crate::toggle::on("all-of-none-is-impossible") => {
            some_member(s, f).map(Need::Holds).into_iter().collect()
        }
        None => Vec::new(),
    };
    match e {
        Effect::Tap(s) => state(s, not(Filter::Tapped)),
        Effect::Untap(s) => state(s, Filter::Tapped),
        Effect::RemoveCounters(ObjSet::One(o), k, n) => {
            vec![Need::Holds(holds(*o, Some(*k), n.clone()))]
        }
        // One counter of whatever kind is picked.
        Effect::PickedCounter(PickedCounter {
            on: CounterHolder::Object(o),
            act: CounterAct::Remove,
            ..
        }) => vec![Need::Holds(holds(*o, None, Value::Fixed(1)))],
        Effect::AddCounters { on: s, .. } => there(one(s).as_slice()),
        Effect::Transform(s) => one(s)
            .map(|o| Need::Face(o, crate::routine::transform::TRANSFORM))
            .into_iter()
            .collect(),
        Effect::Convert(s) => one(s)
            .map(|o| Need::Face(o, crate::routine::transform::CONVERT))
            .into_iter()
            .collect(),
        Effect::Flip(s) => one(s)
            .map(|o| Need::Face(o, crate::routine::transform::FLIP))
            .into_iter()
            .collect(),
        Effect::RemoveFromCombat(o) => there(&[*o]),
        Effect::Attach { what: a, to: b } | Effect::ExchangeControl(a, b) => there(&[*a, *b]),
        Effect::PutAttached {
            set: set @ ObjSet::One(card @ (ObjRef::Source | ObjRef::SourceBecame)),
            host,
            ..
        } => {
            // A player stays. A permanent still to be chosen is one of a set: there has to be one.
            let hosts = match host {
                AttachHost::Object(ObjRef::EventSubject) => Some(ObjSet::EventGroup),
                AttachHost::Object(o @ (ObjRef::Source | ObjRef::Target(_))) => {
                    Some(ObjSet::One(*o))
                }
                AttachHost::Among(among @ ObjSet::Zone { .. }) => Some(among.clone()),
                _ => None,
            };
            let host = hosts.map(|among| Need::AuraHost(*card, among));
            host.into_iter().chain([Need::Found(set.clone())]).collect()
        }
        // The card the source became by this body's exile: there to be cast only if the source
        // was still there, and where the exile put it.
        Effect::PlayCards(x) if x.set == ObjSet::One(ObjRef::SourceBecame) => became(&x.set, t),
        Effect::KeywordAct(k) => match &**k {
            KeywordAct::TurnFaceUp(s) => turn_up(s).unwrap_or_else(|| state(s, Filter::FaceDown)),
            KeywordAct::Suspect(s) => there(one(s).as_slice()),
            _ => Vec::new(),
        },
        // What has left can still be copied, as it last existed (CR 608.2h), but an "up to one" target may be none.
        Effect::Continuous(_) => source_copies(e)
            .map(|of| match of {
                ObjRef::Target(_) => there(&[ObjRef::Source, of]),
                // Wrong compile (scenario mutant): what has left can't be copied.
                _ if crate::toggle::on("what-has-left-cannot-be-copied") => {
                    there(&[ObjRef::Source, of])
                }
                _ => there(&[ObjRef::Source]),
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// What a cast of `set`, the card the source became, needs, when this body exiled it.
fn became(set: &ObjSet, t: &Text<'_>) -> Vec<Need> {
    let found = |r| vec![Need::Was(r), Need::Found(set.clone())];
    t.was_there.map(found).unwrap_or_default()
}

/// What "turn it face up" needs of one object; `None` for a set, and for the event's object,
/// which is asked about as a set of one (`evmember`), as for any state.
fn turn_up(s: &ObjSet) -> Option<Vec<Need>> {
    one(s)
        .filter(|o| *o != ObjRef::EventSubject)
        .map(|o| vec![Need::TurnUp(o)])
}

/// Whether `s` is a union of targets and of sets that are none.
pub(super) fn beside_target(s: &ObjSet) -> bool {
    let target = |p: &ObjSet| matches!(p, ObjSet::One(ObjRef::Target(_)));
    // Test-only wrong compile (CR 608.2b): the pick is asked only while the target is there.
    matches!(s, ObjSet::Union(v) if v.iter().any(target) && !v.iter().all(target))
        && !crate::toggle::on("pick-beside-target-waits-for-target")
}

/// Whether [`can`] has a test for `e`: an action the state of the objects it names can make impossible
/// ([`needs`]).
pub(in crate::routine) fn can_be_impossible(e: &Effect, t: &Text<'_>) -> bool {
    !needs(e, t).is_empty()
}

/// "The source is on the battlefield" still (CR 400.7).
pub(in crate::routine) fn source_there() -> C {
    C::Is(ObjRef::Source, Filter::Zone(Zone::Battlefield))
}

/// The register that says whether the action `e` can be done, for one [`can_be_impossible`] names: all it
/// [`needs`].
pub(in crate::routine) fn can(
    e: &Effect,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let mut all: Option<String> = None;
    for need in needs(e, t) {
        let r = met(need, c, t)?;
        all = Some(match all {
            None => r,
            Some(d) => {
                t.lines.push(format!("MIN {d}, {d}, {r}"));
                d
            }
        });
    }
    all.ok_or_else(|| "compile:option that can be impossible".into())
}

/// How many of `steps` are the action of the first again, as counters put on each of several targets.
pub(super) fn run(steps: &[Effect], t: &Text<'_>) -> usize {
    let same = |e: &&Effect| {
        core::mem::discriminant(*e) == core::mem::discriminant(&steps[0]) && can_be_impossible(e, t)
    };
    // Wrong compile (scenario mutant): one that can't be done takes the question away.
    let most = if crate::toggle::on("one-impossible-part-is-enough") {
        1
    } else {
        steps.len()
    };
    steps.iter().take(most).take_while(same).count()
}

/// The register that says whether `need` is met.
fn met(need: Need, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    let on = |f| Filter::AllOf(vec![Filter::Zone(Zone::Battlefield), f]);
    match need {
        Need::There(o @ ObjRef::Source, Filter::Any) => {
            test(&C::Is(o, Filter::Zone(Zone::Battlefield)), c, t)
        }
        Need::There(o @ ObjRef::Source, f) => test(&C::Is(o, on(f)), c, t),
        Need::There(ObjRef::EventSubject, f) => evmember::any(&f, c, t),
        Need::There(o, f) => test(&C::Is(o, f), c, t),
        Need::Holds(k) => test(&k, c, t),
        Need::AuraHost(o, among) => {
            let aura = Filter::Subtype("Aura".into());
            let other = test(&C::Is(o, Filter::Not(Box::new(aura))), c, t)?;
            let card = match o {
                ObjRef::SourceBecame => follow::source_destination(t)?,
                o => crate::routine::resolve_obj(o, t)?,
            };
            let (r, n) = (t.reg()?, t.reg()?);
            t.lines.push(format!("LOAD r{r}, {card}"));
            let s = crate::routine::attach::may_enter_on(r, &among, c, t)?;
            t.lines.push(format!("COUNT_SET r{n}, s{s}, #0"));
            t.lines.push(format!("MAX r{n}, r{n}, {other}"));
            Ok(format!("r{n}"))
        }
        Need::Found(set) => found(&set, c, t),
        Need::Was(r) => Ok(format!("r{r}")),
        Need::Face(ObjRef::EventSubject, code) => {
            let some = t.reg()?;
            t.lines.push(format!("LOAD r{some}, #0"));
            evmember::each(c, t, |_, t, m| {
                let one = t.reg()?;
                let probe = gx_prog::op::face_can::pack(one);
                t.lines.push(format!("SET_FACE {m}, #{code}, #{probe}"));
                t.lines.push(format!("MAX r{some}, r{some}, r{one}"));
                Ok(())
            })?;
            Ok(format!("r{some}"))
        }
        Need::Face(o, code) => {
            let obj = crate::routine::resolve_obj(o, t)?;
            let d = t.reg()?;
            let probe = gx_prog::op::face_can::pack(d);
            crate::routine::if_there(&obj, t, |t| {
                t.lines.push(format!("SET_FACE {obj}, #{code}, #{probe}"));
                Ok(())
            })?;
            Ok(format!("r{d}"))
        }
        Need::TurnUp(o) => {
            let obj = crate::routine::resolve_obj(o, t)?;
            let d = t.reg()?;
            let probe = gx_prog::op::face_can::pack_turn_up(d);
            crate::routine::if_there(&obj, t, |t| {
                t.lines.push(format!("SET_FACE {obj}, #0, #{probe}"));
                Ok(())
            })?;
            Ok(format!("r{d}"))
        }
    }
}

/// The register that counts the objects of `set` that are still where the ability finds them (CR 400.7).
pub(super) fn found(set: &ObjSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    let s = follow::gathered(set, "may move", c, t)?;
    let n = t.reg()?;
    t.lines.push(format!("COUNT_SET r{n}, s{s}, #0"));
    Ok(format!("r{n}"))
}

/// "`o` has `n` counters of kind `k`", of any kind for `None`; the source while it is on the
/// battlefield (CR 122.1, 400.7).
fn holds(o: ObjRef, k: Option<Counter>, n: Value) -> C {
    let have = Value::Expr(Box::new(Expr::CountersOn(k, o)));
    let enough = C::Compare(have, Cmp::Ge, n);
    match o {
        ObjRef::Source => C::All(vec![source_there(), enough]),
        _ => enough,
    }
}

/// "A member of `s` that passes `f` is on the battlefield"; `None` for a set not counted here.
fn some_member(s: &ObjSet, f: Filter) -> Option<C> {
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players,
        filter,
    } = s
    else {
        return None;
    };
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: *players,
        filter: Filter::AllOf(vec![filter.clone(), f]),
    };
    let have = Value::Count(Box::new(set));
    Some(C::Compare(have, Cmp::Ge, Value::Fixed(1)))
}

/// Whether `e` can be impossible for what it [`needs`] of the source or the event's object alone: a target that is
/// none leaves no answer to join with another's.
pub(super) fn no_target(e: &Effect, t: &Text<'_>) -> bool {
    let needs = needs(e, t);
    let known = |n: &Need| {
        let on = [ObjRef::Source, ObjRef::EventSubject];
        matches!(n, Need::There(o, _) | Need::Face(o, _) | Need::TurnUp(o) if on.contains(o))
    };
    !needs.is_empty() && needs.iter().all(known)
}
