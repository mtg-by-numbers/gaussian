//! Lowering for `Operation::Meld` (CR 701.42a) and `ObjectFilter::Name` on
//! invented input: a plain arrival lowers, any other arrival refuses by name.

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower::{self};
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjSet};

const STAND_IN: &str = "00000000-0000-0000-0000-000000003940";

fn face(op_args: &str) -> FaceRec {
    let s = format!(
        r#"{{"characteristics":{{"card_types":["Sorcery"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":1}}],"power_toughness":null}},"abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Meld","args":{op_args}}}}}}}]}}}}}}]}}"#
    );
    FaceRec {
        oracle_id: STAND_IN.into(),
        name: "Stand In".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Absent".into(),
        card: parse(s.as_bytes()).expect("sample JSON parses"),
    }
}

const PAIR: &str = r#"{"kind":"Zone","args":{"scope":{"Shared":"Battlefield"},"kind":"Permanent","filter":{"kind":"Name","args":"Left Half"}}}"#;

fn args(entry: &str, into: &str) -> String {
    format!(r#"{{"objects":{PAIR},"into":{into},"entry":{entry}}}"#)
}

const PLAIN: &str = r#"{"controller":null,"tapped":false,"counters":[],"states":[]}"#;

#[test]
fn name_filter_lowers_and_an_empty_name_refuses() {
    let v = parse(br#"{"kind":"Name","args":"Left Half"}"#).unwrap();
    assert_eq!(lower::filter::filter(&v), Ok(Filter::Named("Left Half".into())));
    let v = parse(br#"{"kind":"Name","args":""}"#).unwrap();
    assert!(lower::filter::filter(&v).is_err());
}

#[test]
fn plain_meld_lowers() {
    let r = lower::lower(&face(&args(PLAIN, r#""Whole Stand In""#)));
    let Ability::Spell(b) = r.expect("lowers").abilities.remove(0) else {
        panic!("expected spell");
    };
    let [Effect::Meld { objects, into }] = b.effects.as_slice() else {
        panic!("one meld: {:?}", b.effects);
    };
    assert_eq!(into, "Whole Stand In");
    let ObjSet::Zone { filter, .. } = objects else {
        panic!("a zone set: {objects:?}");
    };
    assert_eq!(filter, &Filter::AllOf(vec![Filter::Permanent, Filter::Named("Left Half".into())]));
}

#[test]
fn any_other_arrival_or_no_name_refuses() {
    let tapped = r#"{"controller":null,"tapped":true,"counters":[],"states":[]}"#;
    let state = r#"{"controller":null,"tapped":false,"counters":[],"states":[{"kind":"Attacking"}]}"#;
    let owner = r#"{"controller":{"kind":"Owner"},"tapped":false,"counters":[],"states":[]}"#;
    for entry in [tapped, state, owner] {
        assert!(lower::lower(&face(&args(entry, r#""Whole Stand In""#))).is_err(), "{entry}");
    }
    assert!(lower::lower(&face(&args(PLAIN, r#""""#))).is_err());
}
