//! A token the effect names (CR 111.4): the `Explicit` token name of a
//! `Defined` recipe lowers to `TokenFace::name`, and the face's name is that
//! name, not its subtypes plus "Token". The samples are written by hand in
//! the parser's shape, with an invented name: no card text.

gx_alloc::install!();

use gx_front::ir::effect::Effect;
use gx_front::json::{Value, parse};
use gx_front::lower::ability::effects_of;

const OP: &str = r#"{"kind":"CreateTokens","args":{"entry":{"controller":null,"counters":[],
    "states":[],"tapped":false},"players":{"args":{"kind":"AbilityController"},"kind":"One"},
    "tokens":[{"amount":{"args":1,"kind":"Constant"},"recipe":{"Defined":{"abilities":[],
    "abilities_of":null,"card_types":["Creature"],"chosen_color":false,
    "chosen_creature_type":false,"colors":[],"name":__NAME,"power_toughness":[
    {"args":2,"kind":"Constant"},{"args":2,"kind":"Constant"}],"subtypes":["Wizard","Soldier"],
    "supertypes":[]}},"words":"CreatingEffect"}]}}"#;

fn op(name: &str) -> Value {
    parse(OP.replace("__NAME", name).as_bytes()).expect("sample JSON parses")
}

fn face_name(v: &Value) -> Result<(Option<String>, String), String> {
    match effects_of(v)?.as_slice() {
        [Effect::CreateTokens(k)] => Ok((k.face.name.clone(), k.face.name())),
        other => Err(format!("unexpected effects {other:?}")),
    }
}

/// Red on origin/main: the shared token lowering refused `TokenName::Explicit`.
#[test]
fn a_named_token_keeps_its_name() {
    let got = face_name(&op(r#"{"Explicit":"Brass Recruit"}"#));
    let want = (Some("Brass Recruit".to_owned()), "Brass Recruit".to_owned());
    assert_eq!(got, Ok(want));
}

#[test]
fn a_token_named_by_its_subtypes_is_unchanged() {
    let got = face_name(&op(r#""FromSubtypes""#));
    assert_eq!(got, Ok((None, "Wizard Soldier Token".to_owned())));
}

#[test]
fn another_token_name_keeps_its_refusal() {
    assert_eq!(
        face_name(&op(r#"{"Explicit":""}"#)),
        Err("TokenName::Explicit".to_owned())
    );
    assert_eq!(
        face_name(&op(r#"{"Chosen":"x"}"#)),
        Err("TokenName::Chosen".to_owned())
    );
}
