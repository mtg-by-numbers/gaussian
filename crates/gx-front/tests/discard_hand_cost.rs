//! "Discard your hand" as a cost (CR 118.3, 701.9a): the parser names it with
//! the bare part `DiscardHand`, lowered to `CostPart::DiscardHand`. On main it
//! refused `CostPart::DiscardHand`.
//!
//! The JSON literals are invented samples, never card text.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{LOWERED, ability};
use gx_ir::cost::CostPart;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn the_discard_hand_kind_is_lowered() {
    assert!(LOWERED.contains(&"CostPart::DiscardHand"));
}

#[test]
fn a_discard_hand_part_lowers_beside_mana_and_tap() {
    let c = ability::cost(&json(
        r#"{"parts":[{"Mana":[{"Generic":1}]},"TapSymbol","DiscardHand"]}"#,
    ))
    .expect("lowers");
    assert_eq!(c.parts.len(), 3);
    assert_eq!(c.parts[2], CostPart::DiscardHand);
}

#[test]
fn another_bare_part_keeps_its_refusal() {
    assert_eq!(
        ability::cost(&json(r#"{"parts":["DiscardAll"]}"#)).unwrap_err(),
        "CostPart::DiscardAll"
    );
}
