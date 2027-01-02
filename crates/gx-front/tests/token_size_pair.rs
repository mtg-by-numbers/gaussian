//! A token whose power and toughness are two numbers, one of them maybe a
//! constant, lowers to `Effect::CreateTokensSized(tokens, power, toughness)`
//! (CR 111.3, 208.2, 608.2h); a size that does not lower, or one on a token
//! tapped or attached, refuses `engine:token pt`. Hand-written samples.

gx_alloc::install!();

use gx_front::ir::effect::Effect;
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower::ability::effects_of;

const ONE: &str = r#"{"args":1,"kind":"Constant"}"#;
const X: &str = r#"{"kind":"AnnouncedX"}"#;
const SELF_COUNT: &str = r#"{"args":{"information":"CurrentOrLastKnown","property":"Power","object":{"args":{"index":0,"slot":0},"kind":"Target"}},"kind":"ObjectProperty"}"#;

fn op(size: &str, entry: &str) -> Value {
    let s = format!(
        r#"{{"kind":"CreateTokens","args":{{"entry":{entry},"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},
        "tokens":[{{"amount":{ONE},"recipe":{{"Defined":{{
        "abilities":[],"abilities_of":null,"card_types":["Creature"],"chosen_color":false,
        "chosen_creature_type":false,"colors":["Green"],"name":"FromSubtypes",
        "power_toughness":{size},"subtypes":["Beast"],"supertypes":[]}}}},"words":"CreatingEffect"}}]}}}}"#
    );
    parse(s.as_bytes()).expect("sample JSON parses")
}

const PLAIN: &str = r#"{"controller":null,"counters":[],"states":[],"tapped":false}"#;
const TAPPED: &str = r#"{"controller":null,"counters":[],"states":[],"tapped":true}"#;

fn sizes(v: &Value) -> Result<(Num, Num), String> {
    match effects_of(v)?.as_slice() {
        [Effect::CreateTokensSized(k, (p, t))] => {
            assert_eq!(k.face.pt, Some((0, 0)), "the face is a 0/0 the effect sets");
            Ok((p.clone(), t.clone()))
        }
        x => Err(format!("{x:?}")),
    }
}

#[test]
fn a_constant_power_and_a_number_toughness_are_two_numbers() {
    let v = op(&format!("[{ONE},{X}]"), PLAIN);
    assert_eq!(sizes(&v), Ok((Num::Fixed(1), Num::X)));
    let v = op(&format!("[{X},{ONE}]"), PLAIN);
    assert_eq!(sizes(&v), Ok((Num::X, Num::Fixed(1))));
}

#[test]
fn two_different_numbers_are_read_in_order() {
    let v = op(&format!("[{SELF_COUNT},{X}]"), PLAIN);
    let (p, t) = sizes(&v).unwrap();
    assert_ne!(p, t);
    assert_eq!(t, Num::X);
}

#[test]
fn two_equal_numbers_stay_two_equal_values() {
    let v = op(&format!("[{X},{X}]"), PLAIN);
    assert_eq!(sizes(&v), Ok((Num::X, Num::X)));
}

#[test]
fn two_constants_stay_a_face_constant() {
    let v = op(&format!("[{ONE},{ONE}]"), PLAIN);
    assert!(matches!(effects_of(&v).unwrap().as_slice(), [Effect::CreateTokens(k)] if k.face.pt == Some((1, 1))));
}

#[test]
fn a_size_on_a_tapped_token_lowers_and_a_number_not_lowered_refuses() {
    // CR 614.1c, 111.3: the token's face says that it enters tapped, and the effect its size.
    let v = op(&format!("[{ONE},{X}]"), TAPPED);
    assert!(matches!(effects_of(&v).unwrap().as_slice(),
        [Effect::CreateTokensSized(k, (Num::Fixed(1), Num::X))] if k.face.tapped));
    let bad = r#"{"kind":"NoSuchNumber"}"#;
    assert!(effects_of(&op(&format!("[{ONE},{bad}]"), PLAIN)).is_err());
}

/// Backstop `computed-size-face-is-zero`: a face that says its size is the
/// effect's ("an X/X token") is a 0/0 whatever the numbers are, so nothing
/// that read the face instead of the token could show the size (CR 111.3).
#[test]
fn backstop_computed_size_face_is_zero() {
    for size in [
        format!("[{X},{X}]"),
        format!("[{ONE},{X}]"),
        format!("[{SELF_COUNT},{X}]"),
    ] {
        let v = op(&size, PLAIN);
        let made = effects_of(&v).unwrap_or_default();
        let [Effect::CreateTokensSized(k, ..)] = made.as_slice() else {
            panic!("{size} does not lower");
        };
        assert_eq!(k.face.pt, Some((0, 0)), "{size}");
    }
}
