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

fn intrinsic_colours(types: Vec<CardType>, subtypes: &[&str]) -> Vec<Mana> {
    let mut card = Card {
        types,
        subtypes: subtypes.iter().map(|s| (*s).to_owned()).collect(),
        ..Card::default()
    };
    intrinsic(&mut card);
    card.abilities
        .iter()
        .map(|a| match a {
            Ability::Activated { cost, body, .. } => {
                assert_eq!(cost.parts, [CostPart::Tap]);
                match body.effects.as_slice() {
                    [Effect::AddMana(v)] if v.len() == 1 && v[0].1 == 1 => v[0].0,
                    other => panic!("unexpected intrinsic effects: {other:?}"),
                }
            }
            other => panic!("unexpected intrinsic ability: {other:?}"),
        })
        .collect()
}

#[test]
fn intrinsic_basic_land_mana_emits_in_canonical_wubrg_order() {
    // Non-WUBRG two-basic-type dual lands emit WUBRG order (CR 305.6).
    assert_eq!(
        intrinsic_colours(vec![CardType::Land], &["Forest", "Plains"]),
        vec![Mana::W, Mana::G]
    );
    assert_eq!(
        intrinsic_colours(vec![CardType::Land], &["Mountain", "Plains"]),
        vec![Mana::W, Mana::R]
    );
    assert_eq!(
        intrinsic_colours(vec![CardType::Land], &["Forest", "Island"]),
        vec![Mana::U, Mana::G]
    );
    // Multi-basic and reversed five-type lands also emit in WUBRG order, once per type.
    assert_eq!(
        intrinsic_colours(vec![CardType::Land], &["Forest", "Plains", "Island"]),
        vec![Mana::W, Mana::U, Mana::G]
    );
    assert_eq!(
        intrinsic_colours(
            vec![CardType::Land],
            &["Forest", "Mountain", "Swamp", "Island", "Plains", "Forest"],
        ),
        vec![Mana::W, Mana::U, Mana::B, Mana::R, Mana::G]
    );
    // Non-lands never gain intrinsic basic-land mana abilities.
    assert_eq!(
        intrinsic_colours(vec![CardType::Creature], &["Forest", "Plains"]),
        vec![]
    );
}
