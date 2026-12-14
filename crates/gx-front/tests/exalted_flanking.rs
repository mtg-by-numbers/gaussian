//! Lowering for Exalted (CR 702.83a) and Flanking (CR 702.25a).
//!
//! An `Ability::Mechanic` node for `Exalted` with null cost, amount and filter
//! lowers to `Ability::Keyword(Keyword::Exalted)`; anything else refuses as
//! `engine:mechanic Exalted`. A `Keyword::Flanking` (or `Keyword::Exalted`)
//! node lowers to its `Keyword` variant. Multiple instances on a face stay as
//! separate abilities (CR 702.83b, 702.25b) so `gx-compile` can refuse them.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json::{Value, parse};
use gx_front::lower::{self, ability, effects, mech};
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::keyword::Keyword;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn exalted_mechanic_lowers_to_keyword() {
    assert!(mech::MECHANICS.contains(&"Exalted"));
    let v = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Exalted","filter":null,"amount":null,"cost":null}}"#,
    );
    assert_eq!(
        mech::ability(&v),
        Some(Ok(Ability::Keyword(Keyword::Exalted)))
    );
}

#[test]
fn exalted_mechanic_with_extra_fields_refuses() {
    for sample in [
        r#"{"kind":"Mechanic","args":{"mechanic":"Exalted","filter":null,"amount":{"kind":"Constant","args":1},"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Exalted","filter":{"kind":"CardType","args":"Creature"},"amount":null,"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Exalted","filter":null,"amount":null,"cost":{"parts":[{"Mana":[{"Generic":1}]}]}}}"#,
    ] {
        let v = json(sample);
        assert_eq!(
            mech::ability(&v),
            Some(Err("engine:mechanic Exalted".to_owned())),
            "sample should refuse: {sample}"
        );
    }
}

#[test]
fn flanking_and_exalted_keyword_nodes_lower() {
    assert_eq!(Keyword::of("Flanking"), Some(Keyword::Flanking));
    assert_eq!(Keyword::of("Exalted"), Some(Keyword::Exalted));

    let flanking = json(r#"{"kind":"Keyword","args":{"kind":"Flanking"}}"#);
    assert_eq!(
        ability::ability(&flanking),
        Ok(Ability::Keyword(Keyword::Flanking))
    );

    let flanking_rem = json(
        r#"{"kind":"Keyword","args":{"kind":"WithReminder","args":{"keyword":{"kind":"Flanking"},"reminder":true}}}"#,
    );
    assert_eq!(
        ability::ability(&flanking_rem),
        Ok(Ability::Keyword(Keyword::Flanking))
    );

    let exalted = json(r#"{"kind":"Keyword","args":{"kind":"Exalted"}}"#);
    assert_eq!(
        ability::ability(&exalted),
        Ok(Ability::Keyword(Keyword::Exalted))
    );
}

fn mini_schema() -> Value {
    json(
        r#"{"schema":{"types":{
            "Ability":{"Enum":{"adjacent":true,"variants":[
                ["Keyword",{"Tuple":[{"Named":"Keyword"}]}],
                ["Mechanic",{"Named":[
                    ["mechanic",{"Named":"Mechanic"}],
                    ["filter",{"Option":{"Named":"ObjectFilter"}}],
                    ["amount",{"Option":{"Named":"Expr"}}],
                    ["cost",{"Option":{"Named":"Cost"}}]]}]]}},
            "Keyword":{"Enum":{"adjacent":true,"variants":[
                ["Flanking","Unit"],
                ["Exalted","Unit"]]}}
        }}}"#,
    )
}

fn creature_face(abilities: &[&str]) -> FaceRec {
    let card = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":[],
            "color_indicator":[],"mana_cost":[{{"Generic":2}}],"power_toughness":[2,2]}},
            "abilities":[{}]}}"#,
        abilities.join(",")
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000091400".into(),
        name: "Stub Standin".into(),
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

/// CR 702.83b, 702.25b: two printed instances of exalted or flanking each
/// trigger separately, so both stay on the lowered card for the compiler to
/// check.
#[test]
fn judge_lowers_and_keeps_duplicate_instances() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");

    let ex = r#"{"kind":"Mechanic","args":{"mechanic":"Exalted","filter":null,"amount":null,"cost":null}}"#;
    let fl = r#"{"kind":"Keyword","args":{"kind":"Flanking"}}"#;

    let one = lower::judge(&schema, &creature_face(&[ex, fl])).expect("face lowers");
    assert_eq!(
        one.card.abilities,
        vec![
            Ability::Keyword(Keyword::Exalted),
            Ability::Keyword(Keyword::Flanking),
        ]
    );

    let two_ex = lower::judge(&schema, &creature_face(&[ex, ex])).expect("two exalted lower");
    assert_eq!(
        two_ex.card.abilities,
        vec![Ability::Keyword(Keyword::Exalted); 2]
    );

    let two_fl = lower::judge(&schema, &creature_face(&[fl, fl])).expect("two flanking lower");
    assert_eq!(
        two_fl.card.abilities,
        vec![Ability::Keyword(Keyword::Flanking); 2]
    );
}

/// CR 702.83a, 702.25a: dynamically granted exalted or flanking (static or
/// temporary continuous effect) lowers: both triggers read the Layer 6
/// characteristics of the creature that attacks or blocks, so a granted bit
/// fires like a printed one.
#[test]
fn granted_exalted_and_flanking_lower_in_static_and_effect() {
    for kw_name in ["Exalted", "Flanking"] {
        let static_ability = format!(
            r#"{{"kind":"Static","args":{{"kind":"Ordinary",
                "affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},
                "changes":[{{"kind":"GrantKeyword","args":{{"kind":"{kw_name}"}}}}]}}}}"#
        );
        let card = lower::lower(&creature_face(&[&static_ability]))
            .unwrap_or_else(|e| panic!("static grant of {kw_name} should lower: {e}"));
        assert!(
            card.abilities.iter().any(|a| matches!(
                a,
                Ability::Static(s) if s.changes.iter().any(|c| matches!(
                    c,
                    gx_ir::change::Change::GrantKeyword(k) if *k == Keyword::of(kw_name).expect("keyword")
                ))
            )),
            "static grant of {kw_name} lowers to a grant"
        );

        let effect_args = json(&format!(
            r#"{{"duration":"EndOfTurn","evaluation":"Snapshot","source":{{"kind":"Source"}},
                "affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},
                "changes":[{{"kind":"GrantKeyword","args":{{"kind":"{kw_name}"}}}}]}}"#
        ));
        effects::effect(&effect_args)
            .unwrap_or_else(|e| panic!("effect grant of {kw_name} should lower: {e}"));
    }
}

/// CR 702.105b, 702.116b, 702.86b, 113.2c: two printed instances of dethrone,
/// myriad or annihilator each trigger separately, so both stay; a second
/// flying does nothing and is dropped.
#[test]
fn a_second_triggered_keyword_instance_is_kept() {
    for (name, kw) in [
        ("Dethrone", Keyword::Dethrone),
        ("Myriad", Keyword::Myriad),
    ] {
        let a = format!(
            r#"{{"kind":"Mechanic","args":{{"mechanic":"{name}","filter":null,"amount":null,"cost":null}}}}"#
        );
        let card = lower::lower(&creature_face(&[&a, &a])).expect("lowers");
        assert_eq!(card.abilities, vec![Ability::Keyword(kw); 2], "{name}");
    }
    let fly = r#"{"kind":"Keyword","args":{"kind":"Flying"}}"#;
    let card = lower::lower(&creature_face(&[fly, fly])).expect("lowers");
    assert_eq!(card.abilities, vec![Ability::Keyword(Keyword::Flying)]);
}
