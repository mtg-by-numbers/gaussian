//! Populate lowers from the card data (CR 701.36a): a `KeywordAction::Populate`
//! with `times` null (or 1) by the ability's controller lowers to
//! `Effect::Populate`; any other count or actor refuses by its shape.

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

/// A `KeywordAction::Populate` by `actor` (a whole `PlayerSet` value)
/// with `times`.
fn populate(times: &str, actor: &str) -> String {
    let mut s = String::from(r#"{"kind":"Keyword","args":{"action":{"Populate":{"times":"#);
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

/// CR 701.36a: "populate" by the ability's controller is one
/// `Effect::Populate`, not a `KeywordAction::Populate` refusal.
#[test]
fn populate_lowers_to_its_effect() {
    let effects = body_effects(&spell(&populate("null", &one("AbilityController"))));
    assert_eq!(effects, vec![Effect::Populate(PlayerRef::You)]);
}

/// CR 701.36a: `times: 1` is the same one keyword action.
#[test]
fn populate_once_lowers() {
    let times = r#"{"kind":"Constant","args":1}"#;
    assert_eq!(
        body_effects(&spell(&populate(times, &one("AbilityController")))),
        vec![Effect::Populate(PlayerRef::You)]
    );
}

/// A repeat count other than one refuses by its shape: it is no one choice.
#[test]
fn a_repeat_refuses_by_shape() {
    let you = one("AbilityController");
    for bad in [r#"{"kind":"Constant","args":2}"#, r#"{"kind":"AnnouncedX"}"#] {
        assert_eq!(
            lower::lower(&face_rec(&spell(&populate(bad, &you)))).unwrap_err(),
            "shape:populate"
        );
    }
}

/// An actor other than the ability's controller refuses by its shape.
#[test]
fn another_actor_refuses_by_shape() {
    let actor = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
    assert_eq!(
        lower::lower(&face_rec(&spell(&populate("null", actor)))).unwrap_err(),
        "shape:populate"
    );
}
