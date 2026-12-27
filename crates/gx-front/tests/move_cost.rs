//! A cost part that moves objects (CR 118.3, 602.2b): "{1}, {T}, return an
//! artifact you control to its owner's hand" and its exile form lower to
//! `CostPart::Move`. On main the parser kind refused as `CostPart::Move`.
//! "Return this to its owner's hand" and "exile this" are the same kind over
//! `ObjSet::One(ObjRef::Source)` (CR 602.2b, 608.2h).
//!
//! The JSON literals are invented samples, never card text.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, families};
use gx_ir::cost::CostPart;
use gx_ir::effect::Destination;
use gx_ir::filter::{ObjRef, ObjSet};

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
/// The ability's own source, as the parser names it.
const SOURCE: &str = r#"{"args":{"kind":"Source"},"kind":"One"}"#;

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
fn an_exile_lowers() {
    let p = part(EXILE, ONE, ARTIFACTS).expect("lowers");
    assert!(matches!(
        p,
        CostPart::Move {
            count: 1,
            to: Destination::Exile,
            ..
        }
    ));
}

/// CR 118.3: with no number chosen the cost moves every object of the set, which a part of one
/// number does not say.
#[test]
fn a_whole_set_is_no_move_of_one() {
    assert_eq!(
        part(EXILE, "null", ARTIFACTS).unwrap_err(),
        "shape:cost move all"
    );
}

/// A cost that moves the ability's own source: no choice, one object, and the
/// zone is named by the destination alone (CR 602.2b, 400.3, 406.2).
#[test]
fn the_source_itself_lowers_to_a_move_of_one() {
    let set = ObjSet::One(ObjRef::Source);
    assert_eq!(
        part(HAND, "null", SOURCE),
        Ok(CostPart::Move {
            set: set.clone(),
            count: 1,
            to: Destination::Hand
        })
    );
    assert_eq!(
        part(EXILE, "null", SOURCE),
        Ok(CostPart::Move {
            set,
            count: 1,
            to: Destination::Exile
        })
    );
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
