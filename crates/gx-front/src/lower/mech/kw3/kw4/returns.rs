//! Keyword mechanics that return a dying creature with a counter (02
//! "Keyword expansion"): undying (CR 702.93a) and persist (CR 702.79a). Each
//! is one dies trigger whose intervening "if" reads the creature's counters
//! as it last existed (`Cond::SubjectCounters`, CR 603.10a, 603.4) and whose
//! effect puts the card it became back under its owner's control with one
//! counter (`Effect::PutWithCounter`, CR 400.7, 110.2a, 122.6). Each
//! wrong-compile branch sits behind `gx_front::toggle` for the scenario
//! mutants (`cr_compile_kw2a`).

use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Cmp;

/// CR 702.93a: undying is a dies trigger, only if it had no +1/+1 counter: it
/// returns under its owner's control with one +1/+1 counter.
pub(super) fn undying() -> Ability {
    returns(Counter::PlusOne, "undying-ignores-counters")
}

/// CR 702.79a: persist is a dies trigger, only if it had no -1/-1 counter: it
/// returns under its owner's control with one -1/-1 counter.
pub(super) fn persist() -> Ability {
    returns(Counter::MinusOne, "persist-ignores-counters")
}

/// The dies trigger that returns the card with one `counter` when it had
/// none of that kind as it last existed. The wrong compile drops the
/// intervening "if" (`wrong`); the engine points of `eng_keyword` break the
/// counter read and the counter put.
fn returns(counter: Counter, wrong: &'static str) -> Ability {
    let back = Effect::PutWithCounter {
        set: ObjSet::One(ObjRef::SourceBecame),
        counter,
    };
    let mut effects = Vec::with_capacity(2);
    if !toggle::on(wrong) {
        // The wrong compile (`persist-reads-plus-counters`) tests the other
        // kind: persist's "if it had no -1/-1 counters" read as +1/+1.
        let read = if counter == Counter::MinusOne && toggle::on("persist-reads-plus-counters") {
            Counter::PlusOne
        } else {
            counter
        };
        effects.push(Effect::Intervening(Cond::SubjectCounters(read, Cmp::Eq, 0)));
    }
    effects.push(back);
    Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: Some(Zone::Battlefield),
            to: Zone::Graveyard,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            targets: Vec::new(),
            effects,
            ..Default::default()
        },
    }
}

/// Unwraps any `WithPresentation` wrapper around `v`.
fn unwrap_wp(mut v: &crate::json::Value) -> &crate::json::Value {
    while crate::lower::kind(v) == Some("WithPresentation") {
        let Some(inner) = crate::lower::args(v).get("ability") else {
            break;
        };
        v = inner;
    }
    v
}

/// Whether `v` is a plain `Mechanic::Haunt` node (CR 702.55a).
fn is_haunt_mech(v: &crate::json::Value) -> bool {
    let v = unwrap_wp(v);
    if crate::lower::kind(v) != Some("Mechanic") {
        return false;
    }
    let a = crate::lower::args(v);
    a.get("mechanic").and_then(crate::json::Value::str) == Some("Haunt")
        && crate::lower::null(a.get("amount"))
        && crate::lower::null(a.get("cost"))
        && crate::lower::null(a.get("filter"))
}

/// Whether `ev` is `ZoneChange { from: Battlefield, to: Graveyard, objects: HauntedBy(Source) | State(HauntedBySource) }`.
fn is_haunted_dies(ev: &crate::json::Value) -> bool {
    let Some(zc) = ev.get("ZoneChange") else {
        return false;
    };
    if zc.get("from").and_then(crate::json::Value::str) != Some("Battlefield")
        || zc.get("to").and_then(crate::json::Value::str) != Some("Graveyard")
    {
        return false;
    }
    let Some(objs) = zc.get("objects") else {
        return false;
    };
    match crate::lower::kind(objs) {
        Some("State") => crate::lower::args(objs).str() == Some("HauntedBySource"),
        Some("SameObject") => {
            let inner = crate::lower::args(objs);
            crate::lower::kind(inner) == Some("HauntedBy")
                && crate::lower::kind(crate::lower::args(inner)) == Some("Source")
        }
        _ => false,
    }
}

/// Whether `ev` is `ZoneChange { from: None, to: Battlefield, objects: SameObject(Source) }`.
fn is_source_enters(ev: &crate::json::Value) -> bool {
    let Some(zc) = ev.get("ZoneChange") else {
        return false;
    };
    zc.get("from").is_none_or(crate::json::Value::is_null)
        && zc.get("to").and_then(crate::json::Value::str) == Some("Battlefield")
        && zc.get("objects").is_some_and(|o| {
            crate::lower::kind(o) == Some("SameObject")
                && crate::lower::kind(crate::lower::args(o)) == Some("Source")
        })
}

/// Extracts the inner `Triggered` ability of a Haunt face's paired trigger, and whether it also
/// triggers on ETB (`true` for creatures, `false` for exile-scoped instants/sorceries).
fn haunt_trigger_node(v: &crate::json::Value) -> Option<(&crate::json::Value, bool)> {
    let v = unwrap_wp(v);
    match crate::lower::kind(v) {
        Some("Scoped") => {
            let a = crate::lower::args(v);
            let zones = a.get("zones").and_then(crate::json::Value::arr)?;
            if zones.len() != 1 || zones[0].str() != Some("Exile") {
                return None;
            }
            let inner = unwrap_wp(a.get("ability")?);
            if crate::lower::kind(inner) != Some("Triggered") {
                return None;
            }
            let ev = crate::lower::args(inner).get("event")?;
            is_haunted_dies(ev).then_some((inner, false))
        }
        Some("Triggered") => {
            let ev = crate::lower::args(v).get("event")?;
            let list = ev.get("AnyOf").and_then(crate::json::Value::arr)?;
            if list.len() == 2
                && ((is_haunted_dies(&list[0]) && is_source_enters(&list[1]))
                    || (is_source_enters(&list[0]) && is_haunted_dies(&list[1])))
            {
                Some((v, true))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Lowers a face with Haunt (CR 702.55a-c) when `abs` contains `Mechanic::Haunt` and its paired
/// Lowers the paired Haunt trigger's announcement and body via a synthetic ETB trigger node so
/// targets, modes, and effects reuse the existing lowering path verbatim.
fn lower_haunt_body(trig_node: &crate::json::Value) -> Option<Result<Body, crate::lower::Refusal>> {
    let etb_ev = crate::json::parse(
        br#"{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}}"#,
    )
    .ok()?;
    let mut trig_args = crate::lower::args(trig_node).clone();
    let crate::json::Value::Obj(ref mut map) = trig_args else {
        return None;
    };
    if let Some((_, v)) = map.iter_mut().find(|(k, _)| k == "event") {
        *v = etb_ev;
    }
    let synth = crate::json::Value::Obj(vec![
        ("kind".into(), crate::json::Value::Str("Triggered".into())),
        ("args".into(), trig_args),
    ]);
    Some(match crate::lower::ability::ability(&synth) {
        Ok(Ability::Triggered { body, .. }) => Ok(body),
        Ok(_) => Err("engine:mechanic Haunt".into()),
        Err(e) => Err(e),
    })
}

/// Builds the Haunt trigger (exile from graveyard haunting target creature, CR 702.55a-c).
fn build_haunt_trigger(one_shot: bool, body: Body) -> Ability {
    use gx_ir::ability::{DelayedTrigger, Followed, Waits};
    use gx_ir::effect::{Destination, Players, Target, TargetKind};
    use gx_ir::filter::CardType;
    let haunt_from = if one_shot {
        Zone::Stack
    } else {
        Zone::Battlefield
    };
    let trig = Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: Some(haunt_from),
            to: Zone::Graveyard,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Type(CardType::Creature),
                players: Players::All,
            }],
            effects: vec![
                Effect::Move(ObjSet::One(ObjRef::SourceBecame), Destination::Exile),
                Effect::DelayedTrigger(Box::new(DelayedTrigger {
                    event: TriggerEvent::ZoneChange {
                        from: Some(Zone::Battlefield),
                        to: Zone::Graveyard,
                        objects: Filter::Any,
                    },
                    body,
                    subject: Some(Followed::Target(0)),
                    once: true,
                    next: true,
                    hold: Some(ObjSet::Moved(0)),
                    player: None,
                    number: None,
                    first: false,
                    waits: Some(Waits::Haunt),
                    combat: false,
                })),
            ],
            ..Default::default()
        },
    };
    if one_shot {
        Ability::Scoped(Box::new(gx_ir::scoped::Scoped {
            zone: gx_ir::scoped::ScopeZone::Graveyard,
            cycling: false,
            ability: trig,
            reinforce: false,
        }))
    } else {
        trig
    }
}

/// Lowers a face with Haunt (CR 702.55a-c) when `abs` contains `Mechanic::Haunt` and its paired
/// haunted-dies trigger, returning `Some(Ok(()))` if handled or `None` if the face has no Haunt.
pub(crate) fn haunt_face(
    card: &mut gx_ir::card::Card,
    one_shot: bool,
    abs: &[crate::json::Value],
) -> Option<Result<(), crate::lower::Refusal>> {
    let mech_idx = abs.iter().position(is_haunt_mech)?;
    let (trig_idx, (trig_node, also_etb)) = abs
        .iter()
        .enumerate()
        .find_map(|(i, a)| haunt_trigger_node(a).map(|pair| (i, pair)))?;
    if one_shot && also_etb {
        return None;
    }
    for (i, a) in abs.iter().enumerate() {
        if i != mech_idx
            && i != trig_idx
            && let Err(e) = crate::lower::dedup::push_printed(card, one_shot, a)
        {
            return Some(Err(e));
        }
    }
    let body = match lower_haunt_body(trig_node)? {
        Ok(b) => b,
        Err(e) => return Some(Err(e)),
    };
    if also_etb {
        card.abilities.push(Ability::Triggered {
            event: TriggerEvent::ZoneChange {
                from: None,
                to: Zone::Battlefield,
                objects: Filter::SameObject(ObjRef::Source),
            },
            body: body.clone(),
        });
    }
    card.abilities.push(build_haunt_trigger(one_shot, body));
    Some(Ok(()))
}
