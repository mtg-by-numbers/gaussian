//! Proliferate lowers from the card data (CR 701.34a): a
//! `KeywordAction::Proliferate` with `times` null (or 1) by one player lowers
//! to `Effect::Proliferate`; any other count refuses by its shape, and any
//! other actor refuses too.

gx_alloc::install!();

use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;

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

/// A sorcery whose only instruction is `operation`.
fn spell(operation: &str) -> String {
    let mut s = String::from(
        r#"{"characteristics":{"card_types":["Sorcery"],"supertypes":[],"subtypes":[],
            "mana_cost":[{"Generic":1}],"power_toughness":null},
            "abilities":[{"kind":"Spell","args":{"announcement":{"modes":null,"targets":[]},
            "body":{"instructions":[{"kind":"Effect","args":{"result":4294967295,
            "operation":"#,
    );
    s.push_str(operation);
    s.push_str("}}]}}}]}");
    s
}

/// A `KeywordAction::Proliferate` by `actor` (a whole `PlayerSet` value)
/// with `times`.
fn proliferate(times: &str, actor: &str) -> String {
    let mut s = String::from(r#"{"kind":"Keyword","args":{"action":{"Proliferate":{"times":"#);
    s.push_str(times);
    s.push_str(r#"}},"actor":"#);
    s.push_str(actor);
    s.push_str("}}");
    s
}

/// The actor `{"kind":"One","args":{"kind":<kind>}}`.
fn one(kind: &str) -> String {
    let mut s = String::from(r#"{"kind":"One","args":{"kind":""#);
    s.push_str(kind);
    s.push_str(r#""}}"#);
    s
}

fn body_effects(sample: &str) -> Vec<Effect> {
    let card = lower::lower(&face_rec(sample)).expect("the sample lowers");
    let [Ability::Spell(body)] = card.abilities.as_slice() else {
        panic!("one spell: {:?}", card.abilities);
    };
    body.effects.clone()
}

/// CR 701.34a: "proliferate" by the ability's controller is one
/// `Effect::Proliferate`, not a `KeywordAction::Proliferate` refusal.
#[test]
fn proliferate_lowers_to_its_effect() {
    let effects = body_effects(&spell(&proliferate("null", &one("AbilityController"))));
    assert_eq!(effects, vec![Effect::Proliferate(PlayerRef::You)]);
}

/// CR 701.34a: `times: 1` is the same one keyword action.
#[test]
fn proliferate_once_lowers() {
    let times = r#"{"kind":"Constant","args":1}"#;
    assert_eq!(
        body_effects(&spell(&proliferate(times, &one("AbilityController")))),
        vec![Effect::Proliferate(PlayerRef::You)]
    );
}

/// CR 701.34a, 107.3, 608.2h: fixed counts 0..=8 unroll, a counted number repeats the one
/// action, and more than eight printed times refuse.
#[test]
fn proliferate_fixed_times_unrolls_and_a_number_repeats() {
    let you = one("AbilityController");
    assert_eq!(
        body_effects(&spell(&proliferate(r#"{"kind":"Constant","args":2}"#, &you))),
        vec![Effect::Proliferate(PlayerRef::You); 2]
    );
    assert_eq!(body_effects(&spell(&proliferate(r#"{"kind":"Constant","args":0}"#, &you))), vec![]);
    let nine = r#"{"kind":"Constant","args":9}"#;
    let got = lower::lower(&face_rec(&spell(&proliferate(nine, &you))));
    assert_eq!(got.unwrap_err(), "shape:proliferate times");
    let x = body_effects(&spell(&proliferate(r#"{"kind":"AnnouncedX"}"#, &you)));
    let [Effect::Repeat(n, body)] = x.as_slice() else {
        panic!("one repeat: {x:?}");
    };
    assert!(!matches!(n, gx_ir::value::Value::Fixed(_)), "{n:?}");
    assert_eq!(body, &vec![Effect::Proliferate(PlayerRef::You)]);
}

/// CR 701.34a: an actor that is not one player is a shape this does not
/// lower.
#[test]
fn another_actor_refuses_by_shape() {
    let actor = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
    assert_eq!(
        lower::lower(&face_rec(&spell(&proliferate("null", actor)))).unwrap_err(),
        "shape:proliferate actor"
    );
}
