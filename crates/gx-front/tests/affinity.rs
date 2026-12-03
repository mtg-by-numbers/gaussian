//! Affinity for a card type or subtype lowers to
//! `Ability::Casting(Casting::Affinity(_))` or
//! `Ability::Casting(Casting::AffinitySubtype(_))`, while other filters and
//! non-null amounts stay refused as `engine:mechanic Affinity` (CR 702.41a).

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
fn affinity_for_card_type_and_subtype_lower() {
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

    let subtype = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Affinity","filter":{"kind":"Subtype","args":"Island"},"amount":null,"cost":null}}"#,
    );
    assert_eq!(
        mech::ability(&subtype),
        Some(Ok(Ability::Casting(Box::new(Casting::AffinitySubtype(
            "Island".to_owned()
        )))))
    );
}

#[test]
fn affinity_for_other_filter_or_with_amount_stays_refused() {
    let colour = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Affinity","filter":{"kind":"Color","args":"Blue"},"amount":null,"cost":null}}"#,
    );
    assert_eq!(
        mech::ability(&colour),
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
