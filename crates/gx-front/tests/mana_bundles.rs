//! A mana production that is a choice among bundles ("two of A, one each of A
//! and B, or two of B", CR 106.1) lowers to `Effect::ChooseAmong`, each arm one
//! `AddMana` of the bundle in printed order; the compile splits it into one
//! ability per bundle (CR 605.1a). A bundle naming the colour its source
//! chose keeps the refusal `shape:mana production`. Invented shapes only.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_ir::effect::{Effect, Mana};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn lower(mana: &str, restriction: &str) -> Result<Effect, String> {
    ability::effect(&json(&format!(
        r#"{{"kind":"AddMana","args":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},
        "restriction":{restriction},"mana":{mana}}}}}"#
    )))
}

fn amount(colour: &str, n: u8) -> String {
    format!(r#"{{"Amount":{{"amount":{{"kind":"Constant","args":{n}}},"color":"{colour}"}}}}"#)
}

fn all(parts: &[String]) -> String {
    format!(r#"{{"All":[{}]}}"#, parts.join(","))
}

fn choose(parts: &[String]) -> String {
    format!(r#"{{"ChooseOne":[{}]}}"#, parts.join(","))
}

fn arm(list: &[(Mana, u8)]) -> Vec<Effect> {
    vec![Effect::AddMana(list.to_vec())]
}

/// CR 106.1: the six rows' shape: two of the first, one of each, two of the
/// second.
#[test]
fn a_choice_of_pairs_lowers_to_one_arm_per_bundle() {
    let m = choose(&[
        amount("Red", 2),
        all(&[amount("Red", 1), amount("Green", 1)]),
        amount("Green", 2),
    ]);
    assert_eq!(
        lower(&m, "null"),
        Ok(Effect::ChooseAmong(vec![
            arm(&[(Mana::R, 2)]),
            arm(&[(Mana::R, 1), (Mana::G, 1)]),
            arm(&[(Mana::G, 2)]),
        ]))
    );
}

/// Equal single amounts stay the one-type choice, not bundles.
#[test]
fn equal_single_types_keep_the_type_choice() {
    let m = choose(&[amount("Red", 1), amount("Green", 1)]);
    assert!(matches!(
        lower(&m, "null"),
        Ok(Effect::AddManaChoice { amount: 1, .. })
    ));
}

/// CR 607.2: a bundle naming the chosen colour is not a fixed production.
#[test]
fn a_bundle_naming_the_chosen_colour_refuses() {
    let m = choose(&[
        amount("Red", 2),
        all(&[amount("Red", 1), amount("Chosen", 1)]),
    ]);
    assert_eq!(lower(&m, "null"), Err("shape:mana production".to_owned()));
}

/// A restricted production keeps its own refusal: bundles are lowered for
/// unrestricted mana only.
#[test]
fn a_restricted_bundle_refuses() {
    let m = choose(&[
        amount("Red", 2),
        all(&[amount("Red", 1), amount("Green", 1)]),
    ]);
    let r = r#"{"Spell":{"kind":"CardType","args":"Creature"}}"#;
    assert!(lower(&m, r).is_err());
}
