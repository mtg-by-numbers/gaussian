//! A state trigger (`EventSpec::State`, CR 603.8) over the source's own
//! counters lowers to [`TriggerEvent::State`]; any other condition refuses by
//! name. The samples are hand-written in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability::trigger_event;
use gx_ir::ability::TriggerEvent;
use gx_ir::filter::{Filter, ObjRef};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn state(cond: &str) -> Value {
    json(&format!(r#"{{"State":{{"condition":{cond}}}}}"#))
}

const PAGES: &str = r#"{"kind":"ObjectMatches","args":{"object":{"kind":"Source"},
    "filter":{"kind":"Counters","args":{"kind":{"Named":"PageCounter"},
    "comparison":"GreaterOrEqual","value":{"kind":"Constant","args":4}}}}}"#;

/// CR 603.8, 122.1: four or more page counters on the source.
#[test]
fn the_sources_counters_lower_to_a_state_event() {
    let TriggerEvent::State(Filter::AllOf(v)) = trigger_event(&state(PAGES)).expect("lowers")
    else {
        panic!("not a state event");
    };
    assert!(matches!(v[0], Filter::Counters { .. }));
    assert_eq!(v[1], Filter::SameObject(ObjRef::Source));
}

/// Another state condition refuses by its kind, never as this one.
#[test]
fn another_condition_refuses_by_name() {
    let c = r#"{"kind":"PlayerIsActive","args":{}}"#;
    assert_eq!(
        trigger_event(&state(c)).err().as_deref(),
        Some("shape:state trigger PlayerIsActive")
    );
}
