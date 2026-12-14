//! Annihilator N (`gx_front::lower::mech`, `gx_front::lower::grant`; CR 702.86a,
//! 702.86b): printed and granted constant-N annihilator lower to
//! `Keyword::Annihilator(n)` (non-redundant); invalid amounts refuse.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::change::Change;
use gx_front::ir::keyword::Keyword;
use gx_front::json::{Value, parse};
use gx_front::lower::{self, mech};
use gx_front::ogram::FaceRec;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn face(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000702086".into(),
        name: "Stub Annihilator".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json(card),
    }
}

#[test]
fn printed_annihilator_lowers_and_invalid_amounts_refuse() {
    let node = |amt: &str| {
        json(&format!(
            r#"{{"kind":"WithPresentation","args":{{"label":null,"reminder":true,"ability":
            {{"kind":"Mechanic","args":{{"amount":{amt},"cost":null,"filter":null,"mechanic":"Annihilator"}}}}}}}}"#
        ))
    };
    assert_eq!(
        mech::ability(&node(r#"{"kind":"Constant","args":2}"#)),
        Some(Ok(Ability::Keyword(Keyword::Annihilator(2))))
    );
    for bad in [
        r#"{"kind":"Constant","args":0}"#,
        r#"{"kind":"Constant","args":128}"#,
        r#"{"kind":"X","args":null}"#,
        "null",
    ] {
        assert_eq!(
            mech::ability(&node(bad)).expect("taken"),
            Err("engine:mechanic Annihilator".to_owned())
        );
    }
}

#[test]
fn multiple_printed_and_granted_annihilator_lower() {
    let dup = r#"{"abilities":[
        {"kind":"Mechanic","args":{"amount":{"kind":"Constant","args":1},"cost":null,"filter":null,"mechanic":"Annihilator"}},
        {"kind":"Mechanic","args":{"amount":{"kind":"Constant","args":1},"cost":null,"filter":null,"mechanic":"Annihilator"}}
    ],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":5}],"power_toughness":[4,4],"subtypes":["Eldrazi"],"supertypes":[]}}"#;
    assert_eq!(
        lower::lower(&face(dup)).expect("lowers").abilities,
        vec![Ability::Keyword(Keyword::Annihilator(1)); 2]
    );

    let grant = r#"{"abilities":[{"kind":"Static","args":{"affected":{"Objects":{"kind":"Zone","args":{
        "filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]},
        "kind":"Permanent","scope":{"Shared":"Battlefield"}}}},"changes":[{"kind":"GrantAbility","args":{
        "kind":"Mechanic","args":{"amount":{"kind":"Constant","args":2},"cost":null,"filter":null,"mechanic":"Annihilator"}}}],"kind":"Ordinary"}}],
        "characteristics":{"card_types":["Enchantment"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":4}],"power_toughness":null,"subtypes":[],"supertypes":[]}}"#;
    let card = lower::lower(&face(grant)).expect("lowers");
    let [Ability::Static(s)] = card.abilities.as_slice() else {
        panic!("expected one static");
    };
    assert_eq!(
        s.changes,
        vec![Change::GrantAbility(Box::new(Ability::Keyword(
            Keyword::Annihilator(2)
        )))]
    );
}
