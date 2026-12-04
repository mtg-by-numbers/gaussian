//! A protection quality that is not a colour (CR 702.16a): "protection from
//! Walls", "from artifacts", "from mana value 3 or less" and a mixed
//! "from red creatures" lower to the quality's object filter, while a colour
//! quality keeps the colours mask. Invented sample JSON, not card text.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::mech;
use gx_ir::ability::Ability;
use gx_ir::filter::{CardType, Colour, Filter, Prop};
use gx_ir::keyword::Keyword;
use gx_ir::value::{Cmp, Value as Num};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn lowered(s: &str) -> Option<Result<Ability, String>> {
    mech::ability(&json(s))
}

#[test]
fn a_subtype_quality_lowers_to_its_filter() {
    assert_eq!(
        lowered(
            r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Objects":{"kind":"Any","filter":{"kind":"Subtype","args":"Wall"}}}}}"#
        ),
        Some(Ok(Ability::Keyword(Keyword::ProtectionFrom(Box::new(
            Filter::Subtype("Wall".to_owned())
        )))))
    );
}

#[test]
fn a_card_type_quality_lowers_to_its_filter() {
    assert_eq!(
        lowered(
            r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Objects":{"kind":"Any","filter":{"kind":"CardType","args":"Artifact"}}}}}"#
        ),
        Some(Ok(Ability::Keyword(Keyword::ProtectionFrom(Box::new(
            Filter::Type(CardType::Artifact)
        )))))
    );
}

#[test]
fn a_mana_value_quality_lowers_to_its_filter() {
    assert_eq!(
        lowered(
            r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Objects":{"kind":"Any","filter":{"kind":"Property","args":{"property":"ManaValue","test":{"kind":"Compare","args":{"comparison":"LessOrEqual","value":{"kind":"Constant","args":3}}}}}}}}}"#
        ),
        Some(Ok(Ability::Keyword(Keyword::ProtectionFrom(Box::new(
            Filter::Compare(Prop::ManaValue, Cmp::Le, Num::Fixed(3))
        )))))
    );
}

#[test]
fn a_mixed_colour_or_type_quality_lowers_whole() {
    assert_eq!(
        lowered(
            r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Objects":{"kind":"Any","filter":{"kind":"AnyOf","args":[{"kind":"Color","args":"Red"},{"kind":"CardType","args":"Creature"}]}}}}}"#
        ),
        Some(Ok(Ability::Keyword(Keyword::ProtectionFrom(Box::new(
            Filter::AnyOf(vec![
                Filter::Colour(Colour::R),
                Filter::Type(CardType::Creature),
            ])
        )))))
    );
}

#[test]
fn an_each_list_of_qualities_lowers_to_their_union() {
    assert_eq!(
        lowered(
            r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Each":[{"Objects":{"kind":"Any","filter":{"kind":"Subtype","args":"Wall"}}},{"Objects":{"kind":"Any","filter":{"kind":"CardType","args":"Artifact"}}}]}}}"#
        ),
        Some(Ok(Ability::Keyword(Keyword::ProtectionFrom(Box::new(
            Filter::AnyOf(vec![
                Filter::Subtype("Wall".to_owned()),
                Filter::Type(CardType::Artifact),
            ])
        )))))
    );
}

#[test]
fn a_colour_quality_still_lowers_to_the_colours_mask() {
    assert_eq!(
        lowered(
            r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Objects":{"kind":"Any","filter":{"kind":"Color","args":"White"}}}}}"#
        ),
        Some(Ok(Ability::Keyword(Keyword::Protection(1))))
    );
}

#[test]
fn a_quality_the_lowering_cannot_read_still_refuses() {
    assert_eq!(
        lowered(
            r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Objects":{"kind":"Permanent","filter":{"kind":"Any"}}}}}"#
        ),
        Some(Err("engine:protection quality".to_owned()))
    );
}

#[test]
fn a_colour_and_type_quality_lowers_to_their_conjunction() {
    // "Protection from red creatures" is one quality: both, not either.
    assert_eq!(
        lowered(
            r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Objects":{"kind":"Any","filter":{"kind":"AllOf","args":[{"kind":"Color","args":"Red"},{"kind":"CardType","args":"Creature"}]}}}}}"#
        ),
        Some(Ok(Ability::Keyword(Keyword::ProtectionFrom(Box::new(
            Filter::AllOf(vec![
                Filter::Colour(Colour::R),
                Filter::Type(CardType::Creature),
            ])
        )))))
    );
}

#[test]
fn a_quality_of_spells_only_still_refuses() {
    // "Protection from instant spells" names an object kind the filter
    // lowering does not carry (`Objects` of kind `Spell`).
    assert_eq!(
        lowered(
            r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Objects":{"kind":"Spell","filter":{"kind":"CardType","args":"Instant"}}}}}"#
        ),
        Some(Err("engine:protection quality".to_owned()))
    );
}

#[test]
fn a_player_quality_still_refuses() {
    assert_eq!(
        lowered(
            r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Players":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}}}"#
        ),
        Some(Err("engine:protection quality".to_owned()))
    );
}
