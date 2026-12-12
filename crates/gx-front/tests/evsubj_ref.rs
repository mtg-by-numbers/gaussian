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
