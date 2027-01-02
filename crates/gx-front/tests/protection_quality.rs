//! A protection quality that is not a colour (CR 702.16a): "protection from
//! Walls", "from artifacts", "from mana value 3 or less", "from
//! multicoloured", "from monocoloured", "from instant spells", "from
//! permanents" and the chosen type or colour each lower to the quality's
//! object filter, while a colour quality keeps the colours mask. "From each of
//! your opponents" lowers to what they control (CR 702.16k). A quality of any
//! other players, a chosen card type, or one that shares a colour with something
//! refuses. Invented sample JSON, not card text.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::mech;
use gx_ir::ability::Ability;
use gx_ir::filter::{CardType, ChosenQuality, Colour, Filter, Prop, Relation};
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
    // Three or more colours names no colour-count atom the filter has, so the
    // quality is refused rather than read as "multicoloured".
    assert_eq!(
        lowered(
            r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Objects":{"kind":"Any","filter":{"kind":"Property","args":{"property":"ColorCount","test":{"kind":"Compare","args":{"comparison":"Greater","value":{"kind":"Constant","args":2}}}}}}}}}"#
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
fn a_multicoloured_quality_lowers_to_the_colour_count_atom() {
    // CR 105.2b: two or more colours, which the filter already names.
    assert_eq!(
        lowered(
            r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Objects":{"kind":"Any","filter":{"kind":"Property","args":{"property":"ColorCount","test":{"kind":"Compare","args":{"comparison":"Greater","value":{"kind":"Constant","args":1}}}}}}}}}"#
        ),
        Some(Ok(Ability::Keyword(Keyword::ProtectionFrom(Box::new(
            Filter::Multicoloured
        )))))
    );
}

#[test]
fn a_monocoloured_quality_lowers_to_exactly_one_colour() {
    // CR 105.2a: exactly one colour is neither multicoloured nor colourless.
    assert_eq!(
        lowered(
            r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Objects":{"kind":"Any","filter":{"kind":"Property","args":{"property":"ColorCount","test":{"kind":"Compare","args":{"comparison":"Equal","value":{"kind":"Constant","args":1}}}}}}}}}"#
        ),
        Some(Ok(Ability::Keyword(Keyword::ProtectionFrom(Box::new(
            Filter::AllOf(vec![
                Filter::Not(Box::new(Filter::Multicoloured)),
                Filter::Not(Box::new(Filter::Colourless)),
            ])
        )))))
    );
}

#[test]
fn a_spell_quality_lowers_to_the_spell_atom() {
    // CR 109.2, 112.1: "protection from instant spells" is an object that is
    // on the stack and an instant.
    assert_eq!(
        lowered(
            r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Objects":{"kind":"Spell","filter":{"kind":"CardType","args":"Instant"}}}}}"#
        ),
        Some(Ok(Ability::Keyword(Keyword::ProtectionFrom(Box::new(
            Filter::AllOf(vec![Filter::Spell, Filter::Type(CardType::Instant)])
        )))))
    );
}

#[test]
fn a_permanent_quality_lowers_to_the_permanent_atom() {
    // CR 110.1: a quality of permanents only.
    assert_eq!(
        lowered(
            r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Objects":{"kind":"Permanent","filter":{"kind":"Any"}}}}}"#
        ),
        Some(Ok(Ability::Keyword(Keyword::ProtectionFrom(Box::new(
            Filter::Permanent
        )))))
    );
}

#[test]
fn a_chosen_type_quality_lowers_to_the_chosen_atom() {
    // CR 607.2: the creature type the protected permanent's controller chose.
    assert_eq!(
        lowered(
            r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Objects":{"kind":"Any","filter":{"kind":"Chosen","args":"CreatureType"}}}}}"#
        ),
        Some(Ok(Ability::Keyword(Keyword::ProtectionFrom(Box::new(
            Filter::ChosenType
        )))))
    );
}

#[test]
fn a_chosen_colour_quality_lowers_to_the_chosen_atom() {
    // CR 607.2, 105.1: the colour it chose.
    assert_eq!(
        lowered(
            r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Objects":{"kind":"Any","filter":{"kind":"Chosen","args":"Color"}}}}}"#
        ),
        Some(Ok(Ability::Keyword(Keyword::ProtectionFrom(Box::new(
            Filter::ChosenColour
        )))))
    );
}

#[test]
fn a_chosen_card_type_quality_lowers_to_the_chosen_atom() {
    // CR 607.2, 205.2a: the card type it chose.
    assert_eq!(
        lowered(
            r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Objects":{"kind":"Any","filter":{"kind":"Chosen","args":"CardType"}}}}}"#
        ),
        Some(Ok(Ability::Keyword(Keyword::ProtectionFrom(Box::new(
            Filter::ChosenQuality(ChosenQuality::CardType)
        )))))
    );
}

#[test]
fn a_shares_a_colour_quality_still_refuses() {
    // "Protection from each colour it shares with something" needs an atom
    // that reads another object's colours, which the filter does not have.
    assert_eq!(
        lowered(
            r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Objects":{"kind":"Any","filter":{"kind":"SharesColorWith","args":{"kind":"Affected"}}}}}}"#
        ),
        Some(Err("engine:protection quality".to_owned()))
    );
}

/// Protection from the player set `set`.
fn from_players(set: &str) -> Option<Result<Ability, String>> {
    lowered(&format!(
        r#"{{"kind":"Keyword","args":{{"kind":"Protection","args":{{"Players":{set}}}}}}}"#
    ))
}

#[test]
fn an_opponents_quality_lowers_to_what_they_control() {
    assert_eq!(
        from_players(r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#),
        Some(Ok(Ability::Keyword(Keyword::ProtectionFrom(Box::new(
            Filter::Controller(Relation::Opponent)
        )))))
    );
}

#[test]
fn any_other_player_quality_still_refuses() {
    for set in [
        r#"{"kind":"All"}"#,
        r#"{"kind":"One","args":{"kind":"AbilityController"}}"#,
    ] {
        assert_eq!(
            from_players(set),
            Some(Err("engine:protection quality".to_owned())),
            "{set}"
        );
    }
}
