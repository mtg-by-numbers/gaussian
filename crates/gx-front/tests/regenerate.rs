//! "Regenerate" lowers from the card data (CR 701.19a): an
//! `Operation::CreateRegenerationShields` over an object set is one
//! `Effect::Regenerate` of that set.

gx_alloc::install!();

use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, ObjSet};

fn json(s: &str) -> Value {
    json::parse(s.as_bytes()).unwrap_or_else(|e| panic!("sample JSON parses: {e:?}\n{s}"))
}

fn face_rec(card_json: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json(card_json),
    }
}

/// A creature whose activated ability, for `{G}`, regenerates `objects`.
fn sample(objects: &str) -> String {
    let mut s = String::from(
        r#"{"characteristics":{"card_types":["Creature"],"supertypes":[],"subtypes":["Troll"],
            "mana_cost":[{"Generic":1},{"Color":"Green"}],"power_toughness":[3,3]},
            "abilities":[{"kind":"Activated","args":{"announcement":{"modes":null,"targets":[]},
            "cost":{"parts":[{"Mana":[{"Color":"Green"}]}]},
            "limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],
                "once":false,"once_each_turn":false,"sorcery":false},"origin":"Ordinary",
            "body":{"instructions":[{"kind":"Effect","args":{"result":4294967295,
            "operation":{"kind":"CreateRegenerationShields","args":{"objects":"#,
    );
    s.push_str(objects);
    s.push_str("}}}}]}}}]}");
    s
}

/// CR 701.19a: "regenerate this creature" is `Effect::Regenerate` of the source.
#[test]
fn regenerate_this_lowers_to_its_effect() {
    let src = sample(r#"{"kind":"One","args":{"kind":"Source"}}"#);
    let card = lower::lower(&face_rec(&src)).expect("the sample lowers");
    let [Ability::Activated { body, .. }] = card.abilities.as_slice() else {
        panic!("one activated ability: {:?}", card.abilities);
    };
    assert_eq!(
        body.effects,
        vec![Effect::Regenerate(ObjSet::One(ObjRef::Source))]
    );
}
