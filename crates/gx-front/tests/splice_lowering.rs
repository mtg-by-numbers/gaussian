//! The `SpliceOnto` mechanic (CR 702.47a) lowers to `Keyword::Splice` for one
//! subtype or one or more card types and a plain mana cost, and refuses
//! `engine:splice quality` or `engine:splice cost` otherwise.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::filter::{CardType, Filter};
use gx_front::ir::keyword::Keyword;
use gx_front::json::parse;
use gx_front::lower::mech;

const RED: &str = r#"{"parts":[{"Mana":[{"Color":"Red"}]}]}"#;

fn lower(filter: &str, cost: &str) -> Result<Ability, String> {
    let src = format!(
        r#"{{"kind":"Mechanic","args":{{"mechanic":"SpliceOnto","amount":null,"cost":{cost},"filter":{filter}}}}}"#
    );
    let v = parse(src.as_bytes()).expect("sample JSON parses");
    mech::ability(&v).expect("a mechanic ability")
}

#[test]
fn a_subtype_or_card_types_with_a_mana_cost_lower() {
    let arcane = lower(r#"{"kind":"Subtype","args":"Arcane"}"#, RED);
    let Ok(Ability::Keyword(Keyword::Splice { onto, .. })) = arcane else {
        panic!("{arcane:?}");
    };
    assert_eq!(*onto, Filter::Subtype("Arcane".to_owned()));
    let both = r#"{"kind":"AnyOf","args":[{"kind":"CardType","args":"Instant"},{"kind":"CardType","args":"Sorcery"}]}"#;
    let Ok(Ability::Keyword(Keyword::Splice { onto, .. })) = lower(both, RED) else {
        panic!("instant or sorcery");
    };
    assert_eq!(
        *onto,
        Filter::AnyOf(vec![Filter::Type(CardType::Instant), Filter::Type(CardType::Sorcery)])
    );
}

#[test]
fn any_other_quality_refuses() {
    for f in [
        "null",
        r#"{"kind":"Anything","args":null}"#,
        r#"{"kind":"AnyOf","args":[{"kind":"CardType","args":"Instant"},{"kind":"Subtype","args":"Arcane"}]}"#,
    ] {
        assert_eq!(lower(f, RED), Err("engine:splice quality".to_owned()), "{f}");
    }
}

#[test]
fn a_cost_that_is_not_plain_mana_refuses() {
    let c = r#"{"parts":[{"Sacrifice":null}]}"#;
    let arcane = r#"{"kind":"Subtype","args":"Arcane"}"#;
    assert_eq!(lower(arcane, c), Err("engine:splice cost".to_owned()));
    assert_eq!(lower(arcane, "null"), Err("engine:splice cost".to_owned()));
}

#[test]
fn splice_is_a_listed_mechanic() {
    assert!(mech::MECHANICS.contains(&"SpliceOnto"));
}
