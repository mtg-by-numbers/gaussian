//! Cache-key and custom-variant unit tests for [`super`].

use super::*;

#[test]
fn creature_types_lower_but_custom_variants_refuse() {
    assert!(lowered("CreatureType::Stub"));
    assert!(lowered("SubType::Stub"));
    assert!(!lowered("CreatureType::Custom"));
    assert!(!lowered("SubType::Custom"));
    assert!(!lowered("CounterName::Custom"));
    let custom = crate::json::parse(
        br#"{"kind":"Subtype","args":{"Custom":{"domain":"Creature","name":"Stub"}}}"#,
    )
    .expect("json");
    assert_eq!(filter::filter(&custom), Err("SubType::Custom".into()));
}
