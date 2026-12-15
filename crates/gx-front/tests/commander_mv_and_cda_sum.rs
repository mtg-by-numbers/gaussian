//! A counted size that adds a battlefield count and a graveyard count
//! (CR 604.3a, 613.4a, 107.1a), as the release spells it: an `Add` of two
//! `CountObjects`. Invented JSON literals only, in the release's shapes.

gx_alloc::install!();

use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::cda::CdaChange;
use gx_ir::change::Change;
use gx_ir::statics::StaticAbility;
use gx_ir::value::Value as Num;

fn parse(s: &str) -> Value {
    json::parse(s.as_bytes()).expect("sample JSON parses")
}

const SELF: &str = r#"{"Objects":{"kind":"One","args":{"kind":"Source"}}}"#;

fn face(types: &str, sides: &str, abilities: &str) -> FaceRec {
    let card = format!(
        r#"{{"characteristics":{{"card_types":[{types}],"supertypes":[],"subtypes":[],
            "color_indicator":[],"mana_cost":[{{"Generic":1}}],
            "power_toughness":{sides}}},"abilities":[{abilities}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-4000-8000-000000000000".into(),
        name: "Stub Sweep".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: if sides.contains("Star") {
            "Variable"
        } else {
            "Known"
        }
        .into(),
        card: parse(&card),
        meld: None,
    }
}

fn statics(f: &FaceRec) -> Vec<StaticAbility> {
    let card = lower::lower(f).expect("the face lowers");
    card.abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Static(s) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_size_adding_a_battlefield_count_and_a_graveyard_count_lowers() {
    let bf = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{"kind":"Permanent",
        "scope":{"Shared":"Battlefield"},"filter":{"kind":"Subtype","args":"Stub"}}}}"#;
    let gy = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{"kind":"Card",
        "scope":{"Shared":"Graveyard"},"filter":{"kind":"Subtype","args":"Stub"}}}}"#;
    let size = format!(r#"{{"kind":"Add","args":[{bf},{gy}]}}"#);
    let ab = format!(
        r#"{{"kind":"Static","args":{{
        "kind":{{"CharacteristicDefining":{{"contributes_to_color_identity":true,"keyword":null}}}},
        "affected":{SELF},
        "changes":[{{"kind":"SetBasePowerToughness","args":{{"power":{size},"toughness":{size}}}}}]}}}}"#
    );
    let star = r#"{"Star":{"offset":0,"subtract":false}}"#;
    let s = statics(&face(r#""Creature""#, &format!("[{star},{star}]"), &ab));
    let [st] = s.as_slice() else {
        panic!("one static")
    };
    let [Change::Cda(c)] = st.changes.as_slice() else {
        panic!("expected a Cda change, got {:?}", st.changes);
    };
    let CdaChange::SetBasePtCount(Num::Expr(e)) = &c.change else {
        panic!("expected a carried sum, got {:?}", c.change);
    };
    assert!(matches!(**e, Expr::Add(..)), "a sum of two counts: {e:?}");
}

#[test]
fn a_sum_of_a_count_and_a_non_count_keeps_its_refusal() {
    let bf = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{"kind":"Permanent",
        "scope":{"Shared":"Battlefield"},"filter":{"kind":"Subtype","args":"Stub"}}}}"#;
    let size = format!(r#"{{"kind":"Add","args":[{bf},{{"kind":"Constant","args":1}}]}}"#);
    let ab = format!(
        r#"{{"kind":"Static","args":{{
        "kind":{{"CharacteristicDefining":{{"contributes_to_color_identity":true,"keyword":null}}}},
        "affected":{SELF},
        "changes":[{{"kind":"SetBasePowerToughness","args":{{"power":{size},"toughness":{size}}}}}]}}}}"#
    );
    let star = r#"{"Star":{"offset":0,"subtract":false}}"#;
    let f = face(r#""Creature""#, &format!("[{star},{star}]"), &ab);
    assert!(lower::lower(&f).is_err());
}
