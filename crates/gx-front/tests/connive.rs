//! `KeywordAction::Connive` lowers to `KeywordAct::Connive` (CR 701.50a,
//! 701.50e): the object named connives, its controller is the actor. The
//! samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::effect::{Effect, KeywordAct};
use gx_front::ir::filter::ObjRef;
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower::ability::effects_of;

fn op(amount: &str, actor_of: &str) -> Value {
    let s = format!(
        r#"{{"kind":"Keyword","args":{{"action":{{"Connive":{{"amount":{amount},
        "object":{{"kind":"Source"}}}}}},"actor":{{"kind":"One","args":
        {{"kind":"ControllerOf","args":{{"kind":"{actor_of}"}}}}}}}}}}"#
    );
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// Red on origin/main: `KeywordAction::Connive` refuses.
#[test]
fn it_connives_once() {
    let want = Effect::KeywordAct(Box::new(KeywordAct::Connive(
        ObjRef::Source,
        Num::Fixed(1),
    )));
    assert_eq!(effects_of(&op("null", "Source")), Ok(vec![want]));
}

#[test]
fn a_count_is_the_number_of_cards() {
    let amount = r#"{"kind":"Constant","args":2}"#;
    let want = Effect::KeywordAct(Box::new(KeywordAct::Connive(
        ObjRef::Source,
        Num::Fixed(2),
    )));
    assert_eq!(effects_of(&op(amount, "Source")), Ok(vec![want]));
}

#[test]
fn another_actor_refuses_by_its_shape() {
    assert!(effects_of(&op("null", "Target")).is_err());
}

#[test]
fn connives_event_lowers() {
    let ev = parse(
        br#"{"Object":{"event":"Connives","objects":{"kind":"CardType","args":"Creature"}}}"#,
    )
    .expect("sample JSON parses");
    assert_eq!(
        gx_front::lower::ability::trigger_event(&ev),
        Ok(gx_front::ir::ability::TriggerEvent::Connives(
            gx_front::ir::filter::Filter::Type(gx_front::ir::filter::CardType::Creature)
        ))
    );
}
