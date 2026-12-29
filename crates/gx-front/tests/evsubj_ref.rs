//! The object a trigger's event is about, named by an effect in the trigger's
//! body (`gx_front::lower::lanes::evsubj_ref`; CR 603.2, 608.2h): "create a
//! token that's a copy of that creature", "that creature explores" and "it
//! fights target creature" lower to `ObjRef::EventSubject` inside a
//! single-object trigger's body, and refuse outside one. The samples are
//! written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::TriggerEvent;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{Filter, ObjRef, PlayerRef};
use gx_front::ir::tokens::{CopyExcept, CopyTokens};
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower::ability::effects_of;
use gx_front::lower::evsubj;

const SUBJECT: &str = r#"{"kind":"EventSubject"}"#;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// "Whenever a creature enters": a single zone-change event.
fn enters() -> TriggerEvent {
    TriggerEvent::ZoneChange {
        from: None,
        to: gx_front::ir::filter::Zone::Battlefield,
        objects: Filter::Any,
    }
}

/// A trigger no body can read an event object from: a batch.
fn batch() -> TriggerEvent {
    TriggerEvent::Batch(Box::new(enters()))
}

fn copy_op() -> Value {
    json(&format!(
        r#"{{"kind":"CreateTokens","args":{{"entry":{{"controller":null,"counters":[],
        "states":[],"tapped":false}},"players":{{"args":{{"kind":"AbilityController"}},
        "kind":"One"}},"tokens":[{{"amount":{{"args":1,"kind":"Constant"}},
        "recipe":{{"Copy":{{"exceptions":[],"object":{SUBJECT}}}}},"words":"CreatingEffect"}}]}}}}"#
    ))
}

fn explore_op() -> Value {
    json(&format!(
        r#"{{"kind":"Keyword","args":{{"action":{{"Explore":{{"object":{SUBJECT},"times":null}}}},
        "actor":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}}"#
    ))
}

fn fight_op() -> Value {
    json(&format!(
        r#"{{"kind":"Keyword","args":{{"action":{{"Fight":{{"first":{SUBJECT},
        "second":{{"kind":"Source"}}}}}},"actor":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}}"#
    ))
}

/// Red on origin/main: the shared `obj_ref` refuses `ObjectRef::EventSubject`.
#[test]
fn a_copy_of_that_creature_lowers_in_a_trigger_body() {
    let got = evsubj::body(&enters(), || effects_of(&copy_op()));
    let want = Effect::CreateTokenCopies(Box::new(CopyTokens {
        count: Num::Fixed(1),
        who: PlayerRef::You,
        of: ObjRef::EventSubject,
        except: CopyExcept::default(),
        tapped: false,
    }));
    assert_eq!(got, Ok(vec![want]));
}

#[test]
fn that_creature_explores_in_a_trigger_body() {
    let got = evsubj::body(&enters(), || effects_of(&explore_op()));
    assert_eq!(got, Ok(vec![Effect::Explore(ObjRef::EventSubject)]));
}

#[test]
fn it_fights_in_a_trigger_body() {
    let got = evsubj::body(&enters(), || effects_of(&fight_op()));
    let want = Effect::Fight {
        a: ObjRef::EventSubject,
        b: ObjRef::Source,
    };
    assert_eq!(got, Ok(vec![want]));
}

/// Outside a trigger body, and in a body with no one object, the reference
/// keeps its refusal by kind.
#[test]
fn outside_a_single_object_body_the_refusal_stays() {
    for op in [copy_op(), explore_op(), fight_op()] {
        let bare = effects_of(&op);
        assert_eq!(bare, Err("ObjectRef::EventSubject".to_owned()));
        let batched = evsubj::body(&batch(), || effects_of(&op));
        assert_eq!(batched, bare);
    }
}

/// "Whenever a creature you control enters, if it has greater power or
/// toughness than this creature, put a +1/+1 counter on this creature": the
/// intervening "if" names the subject. Invented sample, in the parser's shape.
const ENTERS_EVENT: &str = r#"{"Player":{"event":"EntersUnderControl","objects":{"args":"Creature","kind":"CardType"},"players":{"kind":"All"}}}"#;

fn greater(prop: &str) -> String {
    format!(
        r#"{{"args":{{"property":"{prop}","test":{{"args":{{"comparison":"Greater","value":{{"args":{{"information":"CurrentOrLastKnown","object":{{"kind":"Source"}},"property":"{prop}"}},"kind":"ObjectProperty"}}}},"kind":"Compare"}}}},"kind":"Property"}}"#
    )
}

fn bigger_trigger(subject: &str) -> Value {
    let bigger = format!(
        r#"{{"args":[{},{}],"kind":"AnyOf"}}"#,
        greater("Power"),
        greater("Toughness")
    );
    trigger_if(&bigger, subject)
}

/// The trigger with the "if" that `filter` holds of `subject`.
fn trigger_if(filter: &str, subject: &str) -> Value {
    json(&format!(
        r#"{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{{"args":{{"operation":{{"args":{{"placements":[{{"amount":{{"args":1,"kind":"Constant"}},"kind":{{"PowerToughness":[1,1]}},"recipients":{{"args":{{"args":{{"kind":"Source"}},"kind":"One"}},"kind":"Objects"}},"selection":null}}]}},"kind":"PutCounters"}},"result":4294967295}},"kind":"Effect"}}]}},"intervening_if":{{"args":{{"filter":{filter},"object":{subject}}},"kind":"ObjectMatches"}},"limits":{{"per_turn":null,"total":null}}}}"#
    ))
}

/// Red on origin/main: the condition's `EventSubject` refuses outside a body.
/// CR 603.4: tested on the event's objects, then again on resolution.
#[test]
fn an_intervening_if_on_the_subject_tests_the_event_and_the_resolution() {
    use gx_front::ir::ability::Ability;
    use gx_front::ir::filter::{ObjSet, Prop};
    use gx_front::ir::flow::Cond;
    use gx_front::ir::value::Cmp;
    let got = gx_front::lower::ability::triggered(&bigger_trigger(SUBJECT), &json(ENTERS_EVENT))
        .expect("the trigger lowers");
    let Ability::Triggered { event, body } = got else {
        panic!("a triggered ability");
    };
    let TriggerEvent::ZoneChange { objects, .. } = event else {
        panic!("an enters event");
    };
    let Filter::AllOf(parts) = objects else {
        panic!("the event's objects hold the subject's test: {objects:?}");
    };
    let Some(Filter::AnyOf(cmps)) = parts.last() else {
        panic!("the subject's test is last: {parts:?}");
    };
    assert!(matches!(cmps[0], Filter::Compare(Prop::Power, Cmp::Gt, _)), "{cmps:?}");
    assert!(matches!(cmps[1], Filter::Compare(Prop::Toughness, Cmp::Gt, _)), "{cmps:?}");
    let [Effect::If { cond: Cond::Any(again), then, otherwise }] = &body.effects[..] else {
        panic!("the body is guarded by the resolution test: {:?}", body.effects);
    };
    assert_eq!(again.len(), 2);
    for (c, p) in again.iter().zip([Prop::Power, Prop::Toughness]) {
        let Cond::Compare(Num::Expr(e), Cmp::Gt, _) = c else {
            panic!("a comparison: {c:?}");
        };
        assert_eq!(**e, gx_front::ir::arith::Expr::Sum(p, ObjSet::EventGroup));
    }
    assert_eq!(then.len(), 1);
    assert!(otherwise.is_empty());
}

/// CR 603.4: a spell cast, a land played and a permanent whose control is lost are asked the same way, once as
/// the event occurs and once on resolution. A test nobody reads there keeps the refusal of the test.
#[test]
fn an_intervening_if_on_a_spell_or_a_land_tests_the_event_and_the_resolution() {
    use gx_front::ir::ability::Ability;
    use gx_front::ir::flow::Cond;
    let all = r#"{"kind":"All"}"#;
    let player = |e: &str| {
        format!(r#"{{"Player":{{"event":"{e}","objects":{{"kind":"Any"}},"players":{all}}}}}"#)
    };
    let cast = format!(r#"{{"Spell":{{"event":"Cast","players":{all},"spells":{{"kind":"Any"}}}}}}"#);
    for ev in [cast.clone(), player("PlaysLand"), player("LosesControl")] {
        let got = gx_front::lower::ability::triggered(&bigger_trigger(SUBJECT), &json(&ev));
        let Ok(Ability::Triggered { event, body }) = got else {
            panic!("{ev}: {got:?}");
        };
        let (TriggerEvent::Cast { spells: of, .. }
        | TriggerEvent::PlaysLand { objects: of, .. }
        | TriggerEvent::ControlChange { objects: of, .. }) = event
        else {
            panic!("{ev}: {event:?}");
        };
        assert!(matches!(&of, Filter::AllOf(v) if matches!(v.last(), Some(Filter::AnyOf(_)))), "{of:?}");
        assert!(matches!(&body.effects[..], [Effect::If { cond: Cond::Any(_), .. }]), "{body:?}");
    }
    let odd = trigger_if(r#"{"kind":"State","args":"NoSuchState"}"#, SUBJECT);
    let got = gx_front::lower::ability::triggered(&odd, &json(&cast));
    assert!(got.is_err(), "{got:?}");
}

/// The same condition on the source is the shared lowering's: a leading
/// intervening effect, no change to the event's objects.
#[test]
fn an_intervening_if_on_the_source_is_unchanged() {
    use gx_front::ir::ability::Ability;
    let got = gx_front::lower::ability::triggered(
        &bigger_trigger(r#"{"kind":"Source"}"#),
        &json(ENTERS_EVENT),
    )
    .expect("the shared lowering");
    let Ability::Triggered { event, body } = got else {
        panic!("a triggered ability");
    };
    assert!(matches!(body.effects[0], Effect::Intervening(_)), "{:?}", body.effects);
    assert!(
        matches!(event, TriggerEvent::ZoneChange { objects: Filter::Type(_), .. }),
        "{event:?}"
    );
}
