//! A flashback cost of mana and a fixed life payment (#2913 slice C, CR
//! 702.34a, 118.3): it lowers to `FlashCost::Cost`; a life part alone, a zero or
//! X amount, or a second life part keeps `shape:flashback cost`.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::casting;
use gx_ir::ability::Ability;
use gx_ir::casting::{Casting, FlashCost};
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::value::Value as V;

const OWNER: &str = r#"{"args":{"kind":"Source"},"kind":"OwnerOf"}"#;
const REQUIRE: &str = r#"{"args":[{"args":"Instant","kind":"CardType"},{"args":"Sorcery","kind":"CardType"}],"kind":"AnyOf"}"#;
const TWO_RED: &str = r#"{"Mana":[{"Generic":2},{"Color":"Red"}]}"#;
const LIFE_3: &str = r#"{"Life":{"args":3,"kind":"Constant"}}"#;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn flashback(parts: &str) -> String {
    format!(
        r#"{{"Permission":{{"cost":{{"parts":[{parts}]}},"from":{{"Players":{{"players":{{"args":{OWNER},"kind":"One"}},"zone":"Graveyard"}}}},"leave_stack":"Exile","origin":"Flashback","player":{OWNER},"require":{REQUIRE}}}}}"#
    )
}

fn lowered(parts: &str) -> Casting {
    match casting::ability(&json(&flashback(parts))) {
        Some(Ok(Ability::Casting(c))) => *c,
        other => panic!("not a casting ability: {other:?}"),
    }
}

fn refusal(parts: &str) -> String {
    match casting::ability(&json(&flashback(parts))) {
        Some(Err(e)) => e,
        other => panic!("not refused: {other:?}"),
    }
}

/// "Flashback {2}{R}, Pay 3 life", the parts in either order.
#[test]
fn a_flashback_with_life_beside_the_mana_lowers() {
    let want = Casting::Flashback(FlashCost::Cost(Box::new(Cost {
        parts: vec![
            CostPart::Mana(ManaCost {
                pips: [0, 0, 0, 1, 0, 0],
                generic: 2,
                ..Default::default()
            }),
            CostPart::PayLife(V::Fixed(3)),
        ],
    })));
    assert_eq!(lowered(&format!("{TWO_RED},{LIFE_3}")), want);
    assert_eq!(lowered(&format!("{LIFE_3},{TWO_RED}")), want);
}

#[test]
fn a_flashback_with_a_bad_life_part_keeps_its_refusal() {
    for parts in [
        LIFE_3.to_string(),
        format!(r#"{TWO_RED},{{"Life":{{"args":0,"kind":"Constant"}}}}"#),
        format!(r#"{TWO_RED},{{"Life":{{"kind":"AnnouncedX"}}}}"#),
        format!("{TWO_RED},{LIFE_3},{LIFE_3}"),
    ] {
        assert_eq!(refusal(&parts), "shape:flashback cost", "{parts}");
    }
}
