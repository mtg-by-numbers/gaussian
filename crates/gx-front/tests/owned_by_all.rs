//! Lowering for `ObjectFilter::OwnedBy(PlayerSet::All)` (CR 108.3, 111.2):
//! every object has an owner, so `OwnedBy(All)` simplifies to `Filter::Any`.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, filter};
use gx_ir::ability::TriggerEvent;
use gx_ir::filter::{Filter, ObjRef, Zone};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn owned_by_all_lowers_to_any() {
    let f = json(r#"{"kind":"OwnedBy","args":{"kind":"All"}}"#);
    assert_eq!(filter::filter(&f), Ok(Filter::Any));

    let ev = json(
        r#"{"ZoneChange":{"from":"Battlefield","to":"Graveyard","objects":{
            "kind":"AllOf","args":[
                {"kind":"OwnedBy","args":{"kind":"All"}},
                {"kind":"SameObject","args":{"kind":"Source"}}
            ]
        }}}"#,
    );
    assert_eq!(
        ability::trigger_event(&ev),
        Ok(TriggerEvent::ZoneChange {
            from: Some(Zone::Battlefield),
            to: Zone::Graveyard,
            objects: Filter::AllOf(vec![Filter::Any, Filter::SameObject(ObjRef::Source)]),
        })
    );
}

#[test]
fn controlled_by_all_still_refuses_shape_relation() {
    let f = json(r#"{"kind":"ControlledBy","args":{"kind":"All"}}"#);
    assert_eq!(filter::filter(&f), Err("shape:relation".into()));
}
