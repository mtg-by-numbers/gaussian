//! `PutCountersEach` of an object's own number lowers (CR 122.1, 608.2f): power,
//! toughness, mana value or colour count of the affected object is
//! `Effect::AddCountersEach`; any other amount or an `up_to` refuses by shape.

gx_alloc::install!();

use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::{Counter, Effect};
use gx_ir::filter::{ObjRef, ObjSet, Prop};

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
        card: json(card_json),
    }
}

/// A sorcery with two targets whose only instruction puts `+1/+1` counters on each
/// target, as many as `amount` and with `up_to`.
fn spell(amount: &str, up_to: bool) -> String {
    format!(
        r#"{{"characteristics":{{"card_types":["Sorcery"],"supertypes":[],"subtypes":[],
        "mana_cost":[{{"Generic":1}}],"power_toughness":null}},
        "abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[
        {{"chooser":null,"constraints":[],"count":{{"UpTo":{{"args":2,"kind":"Constant"}}}},
        "distribute":null,"filter":{{"args":"Creature","kind":"CardType"}},
        "kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},"players":null,"slot":0}}]}},
        "body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,"operation":
        {{"kind":"PutCountersEach","args":{{"amount":{amount},"kind":{{"PowerToughness":[1,1]}},
        "objects":{{"args":0,"kind":"Targets"}},"up_to":{up_to}}}}}}}}}]}}}}}}]}}"#
    )
}

fn own(property: &str) -> String {
    format!(
        r#"{{"args":{{"information":"CurrentOrLastKnown","object":{{"kind":"Affected"}},"property":"{property}"}},"kind":"ObjectProperty"}}"#
    )
}

fn effects(sample: &str) -> Vec<Effect> {
    let card = lower::lower(&face_rec(sample)).expect("the sample lowers");
    let [Ability::Spell(body)] = card.abilities.as_slice() else {
        panic!("one spell: {:?}", card.abilities);
    };
    body.effects.clone()
}

/// CR 122.1, 608.2f: each of the four properties lowers.
#[test]
fn each_property_lowers() {
    for (name, prop) in [
        ("Power", Prop::Power),
        ("Toughness", Prop::Toughness),
        ("ManaValue", Prop::ManaValue),
        ("ColorCount", Prop::ColorCount),
    ] {
        let got = effects(&spell(&own(name), false));
        let [Effect::AddCountersEach { on, counter, count }] = got.as_slice() else {
            panic!("one AddCountersEach for {name}");
        };
        assert_eq!(*on, ObjSet::Union(vec![ObjSet::One(ObjRef::Target(0)), ObjSet::One(ObjRef::Target(1))]));
        assert_eq!((*counter, *count), (Counter::PlusOne, prop), "{name}");
    }
}

/// Any other amount, and "up to", stay refused by name.
#[test]
fn other_amounts_refuse() {
    let constant = r#"{"kind":"Constant","args":2}"#;
    assert_eq!(
        lower::lower(&face_rec(&spell(constant, false))).unwrap_err(),
        "shape:counters each amount"
    );
    assert_eq!(
        lower::lower(&face_rec(&spell(&own("Power"), true))).unwrap_err(),
        "shape:counters each amount"
    );
    assert_eq!(
        lower::lower(&face_rec(&spell(&own("Loyalty"), false))).unwrap_err(),
        "shape:counters each amount"
    );
}
