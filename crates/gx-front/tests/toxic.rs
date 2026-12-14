//! Printed `Toxic N` lowers to `Ability::Keyword(Keyword::Toxic(N))` when `N`
//! is a constant in `1..=255` with null cost and filter, and refuses otherwise
//! as `engine:mechanic Toxic` (CR 702.164a). Two equal printed instances
//! both lower, on a card and on a token, so their toxic values add up
//! (CR 702.164b); two equal wards on a token both stay (CR 702.21a, 113.2c).

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{self, mech, tokens};
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::cost::ManaCost;
use gx_ir::effect::Effect;
use gx_ir::keyword::Keyword;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn a_printed_toxic_lowers_to_the_keyword() {
    assert!(mech::MECHANICS.contains(&"Toxic"));
    let v = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Toxic","filter":null,"amount":{"kind":"Constant","args":2},"cost":null}}"#,
    );
    assert_eq!(
        mech::ability(&v),
        Some(Ok(Ability::Keyword(Keyword::Toxic(2))))
    );
}

#[test]
fn a_toxic_without_a_constant_amount_refuses() {
    for sample in [
        r#"{"kind":"Mechanic","args":{"mechanic":"Toxic","filter":null,"amount":null,"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Toxic","filter":null,"amount":{"kind":"Constant","args":0},"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Toxic","filter":null,"amount":{"kind":"Constant","args":256},"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Toxic","filter":null,"amount":{"kind":"X","args":null},"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Toxic","filter":{"kind":"CardType","args":"Creature"},"amount":{"kind":"Constant","args":1},"cost":null}}"#,
    ] {
        let v = json(sample);
        assert_eq!(
            mech::ability(&v),
            Some(Err("engine:mechanic Toxic".to_owned())),
            "sample should refuse: {sample}"
        );
    }
}

const TOXIC_1: &str = r#"{"kind":"Mechanic","args":{"mechanic":"Toxic","filter":null,"amount":{"kind":"Constant","args":1},"cost":null}}"#;
const WARD_2: &str =
    r#"{"kind":"Keyword","args":{"kind":"Ward","args":{"parts":[{"Mana":[{"Generic":2}]}]}}}"#;

/// An invented creature face with `abilities`.
fn creature_face(abilities: &[&str]) -> FaceRec {
    let card = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":[],
            "color_indicator":[],"mana_cost":[{{"Generic":3}}],"power_toughness":[2,2]}},
            "abilities":[{}]}}"#,
        abilities.join(",")
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000702164".into(),
        name: "Stub Toxic Creature".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json(&card),
    }
}

/// The abilities of the one token a `CreateTokens` with a `Defined` recipe
/// carrying `abilities` makes.
fn token_abilities(abilities: &[&str]) -> Vec<Ability> {
    let a = json(&format!(
        r#"{{"entry":{{"controller":null,"counters":[],"states":[],"tapped":false}},
            "players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},
            "tokens":[{{"amount":{{"kind":"Constant","args":1}},"recipe":{{"Defined":{{
                "abilities":[{}],"abilities_of":null,"card_types":["Creature"],
                "chosen_color":false,"chosen_creature_type":false,"colors":["Black"],
                "name":"FromSubtypes",
                "power_toughness":[{{"kind":"Constant","args":1}},{{"kind":"Constant","args":1}}],
                "subtypes":["Mite"],"supertypes":[]}}}}}}]}}"#,
        abilities.join(",")
    ));
    match tokens::effects(&a).expect("the token lowers").as_slice() {
        [Effect::CreateTokens(t)] => t.face.abilities.clone(),
        other => panic!("not one CreateTokens: {other:?}"),
    }
}

/// CR 702.164b: a card with two toxic 1 has total toxic value 2, so both
/// printed instances lower (neither is dropped as redundant).
#[test]
fn two_equal_toxic_instances_both_lower_on_a_card() {
    let card = lower::lower(&creature_face(&[TOXIC_1, TOXIC_1])).expect("the face lowers");
    assert_eq!(card.abilities, vec![Ability::Keyword(Keyword::Toxic(1)); 2]);
}

/// CR 702.164b on a token's recipe: both toxic 1 instances stay.
#[test]
fn two_equal_toxic_instances_both_lower_on_a_token() {
    assert_eq!(
        token_abilities(&[TOXIC_1, TOXIC_1]),
        vec![Ability::Keyword(Keyword::Toxic(1)); 2]
    );
}

/// CR 702.21a, 113.2c: each ward is its own triggered ability, so a token
/// with two equal wards keeps both, as a card does.
#[test]
fn two_ward_instances_both_lower_on_a_token() {
    let two = ManaCost {
        generic: 2,
        ..ManaCost::default()
    };
    assert_eq!(
        token_abilities(&[WARD_2, WARD_2]),
        vec![Ability::Keyword(Keyword::Ward(two)); 2]
    );
}
