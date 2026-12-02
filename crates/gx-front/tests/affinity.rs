//! Affinity for a card type lowers to `Ability::Casting(Casting::Affinity(_))`
//! while non-card-type filters and non-null amounts stay refused as
//! `engine:mechanic Affinity` (CR 702.41a).

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::mech;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::filter::CardType;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn affinity_for_card_type_lowers() {
    assert!(mech::MECHANICS.contains(&"Affinity"));
    let v = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Affinity","filter":{"kind":"CardType","args":"Artifact"},"amount":null,"cost":null}}"#,
    );
    assert_eq!(
        mech::ability(&v),
        Some(Ok(Ability::Casting(Box::new(Casting::Affinity(
            CardType::Artifact
        )))))
    );
}

#[test]
fn affinity_for_subtype_or_with_amount_stays_refused() {
    let subtype = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Affinity","filter":{"kind":"Subtype","args":"Plains"},"amount":null,"cost":null}}"#,
    );
    assert_eq!(
        mech::ability(&subtype),
        Some(Err("engine:mechanic Affinity".to_owned()))
    );

    let with_amount = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Affinity","filter":{"kind":"CardType","args":"Artifact"},"amount":{"kind":"Constant","args":2},"cost":null}}"#,
    );
    assert_eq!(
        mech::ability(&with_amount),
        Some(Err("engine:mechanic Affinity".to_owned()))
    );
}
