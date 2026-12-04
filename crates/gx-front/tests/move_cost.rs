//! A cost part that moves objects (CR 118.3, 602.2b): "{1}, {T}, return an
//! artifact you control to its owner's hand" and its exile form lower to
//! `CostPart::Move`. On main the parser kind refused as `CostPart::Move`.
//!
//! The JSON literals are invented samples, never card text.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, families};
use gx_ir::cost::CostPart;
use gx_ir::effect::Destination;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const ARTIFACTS: &str = r#"{"args":{"filter":{"args":"Artifact","kind":"CardType"},"kind":"Permanent",
    "scope":{"Shared":"Battlefield"}},"kind":"Zone"}"#;

fn cost(dest: &str, choose: &str, objects: &str) -> String {
    format!(
        r#"{{"parts":[{{"Mana":[{{"Generic":1}}]}},"TapSymbol",{{"Move":{{"destination":{dest},
        "selections":[{{"choose":{choose},"objects":{objects}}}]}}}}]}}"#
    )
}

const HAND: &str = r#"{"OwnersHand":{"counters":[],"states":[]}}"#;
const EXILE: &str = r#"{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}}"#;
const ONE: &str = r#"{"Exactly":{"args":1,"kind":"Constant"}}"#;

fn part(dest: &str, choose: &str, objects: &str) -> Result<CostPart, String> {
    let c = ability::cost(&json(&cost(dest, choose, objects)))?;
    c.parts.into_iter().nth(2).ok_or_else(|| "no part".into())
}

#[test]
fn the_move_cost_kind_is_lowered() {
    assert!(families::lowered("CostPart::Move"));
}

#[test]
fn a_return_to_hand_lowers() {
    let p = part(HAND, ONE, ARTIFACTS).expect("lowers");
    assert!(matches!(
        p,
        CostPart::Move {
            count: 1,
            to: Destination::Hand,
            ..
        }
    ));
}

#[test]
fn an_exile_lowers_and_a_null_choice_is_one() {
    let p = part(EXILE, "null", ARTIFACTS).expect("lowers");
    assert!(matches!(
        p,
        CostPart::Move {
            count: 1,
            to: Destination::Exile,
            ..
        }
    ));
}

#[test]
fn a_face_down_exile_and_an_unbuilt_count_keep_their_refusals() {
    let down = r#"{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceDown"}}"#;
    assert_eq!(
        part(down, ONE, ARTIFACTS).unwrap_err(),
        "MovementDestination::Exile"
    );
    let x = r#"{"Exactly":{"kind":"AnnouncedX"}}"#;
    assert_eq!(
        part(HAND, x, ARTIFACTS).unwrap_err(),
        "shape:cost move count"
    );
}
