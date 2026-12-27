//! Printed `Ward {cost}` (CR 702.21a) lowers to
//! `Ability::Keyword(Keyword::Ward(cost))` when its cost is exactly one mana
//! part, or to `Keyword::WardLife(n)` when it is exactly one `Life` part of a
//! constant N from 1 to 15 (CR 119.4), through a reminder wrapper or not; a cost of
//! other parts is `Keyword::WardCost`, and no part or an `{X}` refuses
//! `shape:ward cost`. Two printed wards are two abilities (CR 702.21b:
//! each triggers), never merged as a redundant keyword. Invented stand-in faces
//! only.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::cost::ManaCost;
use gx_ir::keyword::Keyword;

fn parse(s: &str) -> Value {
    json::parse(s.as_bytes()).expect("sample JSON parses")
}

/// The release's `Ability::Keyword(Keyword::Ward(cost))` node.
fn ward(parts: &str) -> String {
    format!(r#"{{"kind":"Keyword","args":{{"kind":"Ward","args":{{"parts":{parts}}}}}}}"#)
}

/// The same node inside `Keyword::WithReminder`.
fn ward_reminder(parts: &str) -> String {
    format!(
        r#"{{"kind":"Keyword","args":{{"kind":"WithReminder","args":{{"keyword":{{"kind":"Ward","args":{{"parts":{parts}}}}},"reminder":true}}}}}}"#
    )
}

fn generic(n: u8) -> ManaCost {
    ManaCost {
        generic: n,
        ..ManaCost::default()
    }
}

/// CR 702.21a: ward {2}, bare and with its reminder text, lowers to the
/// keyword with its mana cost.
#[test]
fn ward_mana_lowers() {
    let parts = r#"[{"Mana":[{"Generic":2}]}]"#;
    let want = Ok(Ability::Keyword(Keyword::Ward(generic(2))));
    assert_eq!(lower::ability::ability(&parse(&ward(parts))), want);
    assert_eq!(lower::ability::ability(&parse(&ward_reminder(parts))), want);
    let coloured = r#"[{"Mana":[{"Generic":1},{"Color":"Blue"}]}]"#;
    let mut cost = generic(1);
    cost.pips[1] = 1;
    assert_eq!(
        lower::ability::ability(&parse(&ward(coloured))),
        Ok(Ability::Keyword(Keyword::Ward(cost)))
    );
}

/// CR 702.21a, 119.4: "ward - pay 2 life" lowers to the life form, bare and
/// with its reminder text.
#[test]
fn ward_life_lowers() {
    let parts = r#"[{"Life":{"kind":"Constant","args":2}}]"#;
    let want = Ok(Ability::Keyword(Keyword::WardLife(2)));
    assert_eq!(lower::ability::ability(&parse(&ward(parts))), want);
    assert_eq!(lower::ability::ability(&parse(&ward_reminder(parts))), want);
}

/// CR 702.21a: a cost of other parts keeps every part, in order.
#[test]
fn a_ward_of_other_parts_lowers_whole() {
    use gx_ir::cost::{Cost, CostPart};
    use gx_ir::filter::Filter;
    use gx_ir::value::Value as V;
    let discard = |random: bool| {
        format!(
            r#"{{"Discard":{{"count":{{"kind":"Constant","args":1}},"filter":{{"kind":"Any"}},"random":{random}}}}}"#
        )
    };
    let card = |random| CostPart::Discard {
        count: 1,
        filter: Filter::Any,
        random,
    };
    let life = r#"{"Life":{"kind":"Constant","args":2}}"#;
    for (parts, want) in [
        (
            format!(r#"[{{"Mana":[{{"Generic":2}}]}},{life}]"#),
            vec![
                CostPart::Mana(generic(2)),
                CostPart::PayLife(V::Fixed(2)),
            ],
        ),
        (format!("[{}]", discard(false)), vec![card(false)]),
        (format!("[{}]", discard(true)), vec![card(true)]),
    ] {
        assert_eq!(
            lower::ability::ability(&parse(&ward(&parts))),
            Ok(Ability::Keyword(Keyword::WardCost(Box::new(Cost {
                parts: want
            })))),
            "{parts}"
        );
    }
}

/// No part at all, and an `{X}` nobody announces, refuse by name.
#[test]
fn a_ward_with_no_cost_or_an_x_refuses() {
    for parts in [
        r#"[]"#,
        r#"[{"Mana":["X"]}]"#,
        r#"[{"Mana":["X"]},{"Life":{"kind":"Constant","args":2}}]"#,
    ] {
        assert_eq!(
            lower::ability::ability(&parse(&ward(parts))),
            Err("shape:ward cost".to_owned()),
            "{parts}"
        );
    }
}

/// Minimal schema with the release's `Keyword` shapes for ward.
fn mini_schema() -> Value {
    parse(
        r#"{"schema":{"types":{
            "Ability":{"Enum":{"adjacent":true,"variants":[
                ["Keyword",{"Tuple":[{"Named":"Keyword"}]}]]}},
            "Keyword":{"Enum":{"adjacent":true,"variants":[
                ["Ward",{"Tuple":[{"Named":"Cost"}]}],
                ["Flying","Unit"],
                ["WithReminder",{"Named":[["keyword",{"Named":"Keyword"}],["reminder",{"Named":"bool"}]]}]]}},
            "Cost":{"Struct":{"Named":[["parts",{"Vec":{"Named":"CostPart"}}]]}},
            "CostPart":{"Enum":{"adjacent":false,"variants":[
                ["Mana",{"Tuple":[{"Vec":{"Named":"ManaSymbol"}}]}],
                ["Life",{"Tuple":[{"Named":"Expr"}]}]]}},
            "ManaSymbol":{"Enum":{"adjacent":false,"variants":[
                ["Generic",{"Tuple":[{"Named":"u32"}]}],
                ["Color",{"Tuple":[{"Named":"ManaColor"}]}],
                ["X","Unit"]]}},
            "Expr":{"Enum":{"adjacent":true,"variants":[
                ["Constant",{"Tuple":[{"Named":"i64"}]}]]}}
        }}}"#,
    )
}

fn creature_face(abilities: &[String]) -> FaceRec {
    let card = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":[],
            "color_indicator":[],"mana_cost":[{{"Generic":3}}],"power_toughness":[2,2]}},
            "abilities":[{}]}}"#,
        abilities.join(",")
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000021000".into(),
        name: "Stub Ward Creature".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: parse(&card),
    }
}

/// CR 702.21a: a whole face with a reminder-wrapped ward {2} lowers (the
/// `Keyword::Ward` kind is lowered); a ward whose cost has two parts refuses by
/// its shape.
#[test]
fn ward_face_judges() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");
    let f = creature_face(&[
        r#"{"kind":"Keyword","args":{"kind":"Flying"}}"#.to_owned(),
        ward_reminder(r#"[{"Mana":[{"Generic":2}]}]"#),
    ]);
    let l = lower::judge(&schema, &f).expect("ward face lowers");
    assert_eq!(
        l.card.abilities,
        vec![
            Ability::Keyword(Keyword::Flying),
            Ability::Keyword(Keyword::Ward(generic(2)))
        ]
    );
    let life = creature_face(&[ward(
        r#"[{"Life":{"kind":"Constant","args":2}},{"Life":{"kind":"Constant","args":2}}]"#,
    )]);
    assert_eq!(
        lower::judge(&schema, &life).unwrap_err(),
        vec!["shape:ward cost".to_owned()]
    );
    let pay_life = creature_face(&[ward(r#"[{"Life":{"kind":"Constant","args":2}}]"#)]);
    assert_eq!(
        lower::judge(&schema, &pay_life)
            .expect("a life ward lowers")
            .card
            .abilities,
        vec![Ability::Keyword(Keyword::WardLife(2))]
    );
}

/// CR 702.21b: two printed wards each trigger, so both stay on the card
/// (a redundant keyword instance is dropped, a ward is not).
#[test]
fn ward_twice_keeps_both() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");
    let w = ward(r#"[{"Mana":[{"Generic":2}]}]"#);
    let f = creature_face(&[w.clone(), w]);
    let l = lower::judge(&schema, &f).expect("two-ward face lowers");
    assert_eq!(
        l.card.abilities,
        vec![Ability::Keyword(Keyword::Ward(generic(2))); 2]
    );
}

/// CR 702.21a, 113.2c: two printed identical `WardLife` abilities both stay
/// on the face instead of being collapsed as redundant keywords.
#[test]
fn duplicate_ward_life_abilities_are_both_preserved() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");
    let w = ward(r#"[{"Life":{"kind":"Constant","args":2}}]"#);
    let f = creature_face(&[w.clone(), w]);
    let l = lower::judge(&schema, &f).expect("two life-ward face lowers");
    assert_eq!(
        l.card.abilities,
        vec![Ability::Keyword(Keyword::WardLife(2)); 2]
    );
}

/// CR 702.21b, 119.4b: `WardLife(0)` collides with the 0 sentinel for no life
/// ward and must be refused at lowering.
#[test]
fn ward_life_zero_is_refused() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");
    let w = ward(r#"[{"Life":{"kind":"Constant","args":0}}]"#);
    let f = creature_face(&[w]);
    assert_eq!(
        lower::judge(&schema, &f).unwrap_err(),
        vec!["shape:ward cost".to_owned()]
    );
}
