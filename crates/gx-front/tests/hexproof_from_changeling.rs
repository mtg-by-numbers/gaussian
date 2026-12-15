//! The M1P-12a keywords through `lower::judge` (the census path): changeling
//! as a characteristic-defining static (CR 702.73a, 604.3, 205.3m) and
//! "hexproof from <quality>" (CR 702.11d), on the release's own JSON shapes
//! for the Oracle ids named beside each.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::Ability;
use gx_ir::filter::{CardType, Colour, Filter};
use gx_ir::keyword::Keyword;

/// 6cb9d153: changeling, as the CDA static with its reminder text.
const CHANGELING: &str = r#"{"abilities":[{"args":{"affected":{"Objects":{"args":{"kind":"Source"},"kind":"One"}},"changes":[{"kind":"AllCreatureTypes"}],"kind":{"CharacteristicDefining":{"contributes_to_color_identity":true,"keyword":{"args":{"keyword":{"kind":"Changeling"},"reminder":true},"kind":"WithReminder"}}}},"kind":"Static"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":2}],"power_toughness":[2,2],"subtypes":[],"supertypes":[]}}"#;

/// 7b51a979: hexproof from black, with reminder text.
const FROM_BLACK: &str = r#"{"abilities":[{"args":{"args":{"keyword":{"args":{"Objects":{"filter":{"args":"Black","kind":"Color"},"kind":"Any"}},"kind":"HexproofFrom"},"reminder":true},"kind":"WithReminder"},"kind":"Keyword"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":2}],"power_toughness":[2,2],"subtypes":[],"supertypes":[]}}"#;

/// bfd614d5: hexproof from instants, no reminder text.
const FROM_INSTANTS: &str = r#"{"abilities":[{"args":{"args":{"Objects":{"filter":{"args":"Instant","kind":"CardType"},"kind":"Any"}},"kind":"HexproofFrom"},"kind":"Keyword"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":2}],"power_toughness":[2,2],"subtypes":[],"supertypes":[]}}"#;

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card.as_bytes()).expect("sample JSON parses"),
    }
}

/// The abilities the face lowers to, or `None` with no release.
fn abilities(card: &str) -> Option<Vec<Ability>> {
    let Some(dir) = ogram::default_dir() else {
        println!("hexproof_from_changeling: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let l = lower::judge(&schema, &face_rec(card)).expect("the face lowers through the census");
    Some(l.card.abilities)
}

/// CR 702.73a, 604.3: the characteristic-defining static lowers to the keyword.
#[test]
fn changeling_lowers_to_the_keyword() {
    let Some(abs) = abilities(CHANGELING) else {
        return;
    };
    assert_eq!(abs, vec![Ability::Keyword(Keyword::Changeling)]);
}

/// CR 702.11d: the quality is the filter, a colour or a card type.
#[test]
fn hexproof_from_a_colour_lowers_to_its_filter() {
    let Some(abs) = abilities(FROM_BLACK) else {
        return;
    };
    assert_eq!(
        abs,
        vec![Ability::Keyword(Keyword::HexproofFrom(Box::new(
            Filter::Colour(Colour::B)
        )))]
    );
}

/// CR 702.11d: "hexproof from instants" is a card-type quality.
#[test]
fn hexproof_from_instants_lowers_to_its_filter() {
    let Some(abs) = abilities(FROM_INSTANTS) else {
        return;
    };
    assert_eq!(
        abs,
        vec![Ability::Keyword(Keyword::HexproofFrom(Box::new(
            Filter::Type(CardType::Instant)
        )))]
    );
}

/// A changeling static with another change keeps refusing (never dropped).
#[test]
fn changeling_with_another_change_refuses() {
    let other = CHANGELING.replace(
        r#"{"kind":"AllCreatureTypes"}"#,
        r#"{"args":{"Add":["Bear"]},"kind":"Subtypes"}"#,
    );
    assert_ne!(other, CHANGELING);
    let Some(dir) = ogram::default_dir() else {
        return;
    };
    let rel = ogram::Release::open(&dir).expect("release");
    let schema = Schema::new(&rel.schema).expect("schema");
    assert_eq!(
        lower::judge(&schema, &face_rec(&other)).err(),
        Some(vec!["shape:changeling".to_owned()])
    );
    // A subtype that is no creature type refuses by name in the census
    // (CR 205.3i): the edit's list is of every subtype.
    let land = other.replace(r#"["Bear"]"#, r#"["Forest"]"#);
    assert_eq!(
        lower::judge(&schema, &face_rec(&land)).err(),
        Some(vec!["SubtypeEdit::Add[NonCreature]".to_owned()])
    );
}
