//! Refusals in `gx_front::lower::mech`: equip keeps only its sorcery limit
//! with an `Effect` instruction carrying `Attach` (attaching source to target
//! 0, CR 702.6a), and empty quality/host lists refuse instead of folding to
//! mask 0 ("any").
//!
//! The samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::filter::Filter;
use gx_front::ir::keyword::{Hosts, Keyword};
use gx_front::json::{Value, parse};
use gx_front::lower::{ability, mech};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn lower(v: &Value) -> Result<Ability, String> {
    mech::ability(v).unwrap_or_else(|| ability::ability(v))
}

const YOUR_CREATURE_TARGET: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},
    "distribute":null,
    "filter":{"kind":"AllOf","args":[
        {"kind":"CardType","args":"Creature"},
        {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}
    ]},
    "kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},
    "players":null,"slot":0}"#;

const ATTACH_EFFECT: &str = r#"{"kind":"Effect","args":{"operation":{"kind":"Attach","args":{"attachments":{"kind":"One","args":{"kind":"Source"}},"host":{"kind":"Target","args":{"index":0,"slot":0}}}},"result":4294967295}}"#;

const ATTACH_EFFECT_NO_OPERANDS: &str =
    r#"{"kind":"Effect","args":{"operation":{"kind":"Attach","args":{}},"result":4294967295}}"#;

const SORCERY_ONLY_LIMITS: &str = r#"{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":true}"#;

fn equip_ability(limits: &str, instruction: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Activated","args":{{"origin":"Equip",
            "cost":{{"parts":[{{"Mana":[{{"Generic":2}}]}}]}},
            "limits":{limits},
            "announcement":{{"modes":null,"targets":[{YOUR_CREATURE_TARGET}]}},
            "body":{{"instructions":[{instruction}]}}}}}}"#
    ))
}

#[test]
fn an_equip_with_only_its_sorcery_limit_lowers() {
    let ab = lower(&equip_ability(SORCERY_ONLY_LIMITS, ATTACH_EFFECT)).expect("equip lowers");
    assert!(
        matches!(ab, Ability::Keyword(Keyword::Equip(_))),
        "expected Equip keyword, got {ab:?}"
    );
}

/// CR 602.5b, 702.6a: an equip ability that may be activated only once each turn says so.
#[test]
fn an_equip_once_each_turn_keeps_its_limit() {
    let limits = r#"{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":true,"sorcery":true}"#;
    let ab = lower(&equip_ability(limits, ATTACH_EFFECT)).expect("lowers");
    let once = matches!(
        ab,
        Ability::Keyword(Keyword::EquipWhere {
            once_each_turn: true,
            ..
        })
    );
    assert!(once, "{ab:?}");
}

#[test]
fn an_equip_with_a_condition_refuses() {
    let limits = r#"{"activators":null,"condition":{"kind":"YourTurn"},"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":true}"#;
    assert_eq!(
        lower(&equip_ability(limits, ATTACH_EFFECT)),
        Err("Condition::YourTurn".to_owned())
    );
}

#[test]
fn an_equip_whose_instruction_is_not_an_effect_refuses() {
    let non_effect =
        r#"{"kind":"If","args":{"operation":{"kind":"Attach","args":{}},"result":4294967295}}"#;
    assert_eq!(
        lower(&equip_ability(SORCERY_ONLY_LIMITS, non_effect)),
        Err("engine:equip variant".to_owned())
    );
}

#[test]
fn an_equip_that_attaches_another_object_refuses() {
    let wrong_attachments = r#"{"kind":"Effect","args":{"operation":{"kind":"Attach","args":{"attachments":{"kind":"One","args":{"kind":"Target","args":{"slot":0,"index":0}}},"host":{"kind":"Target","args":{"index":0,"slot":0}}}},"result":4294967295}}"#;
    assert_eq!(
        lower(&equip_ability(SORCERY_ONLY_LIMITS, wrong_attachments)),
        Err("engine:equip variant".to_owned())
    );
}

#[test]
fn an_equip_that_attaches_to_something_other_than_its_target_refuses() {
    let wrong_host = r#"{"kind":"Effect","args":{"operation":{"kind":"Attach","args":{"attachments":{"kind":"One","args":{"kind":"Source"}},"host":{"kind":"Source"}}},"result":4294967295}}"#;
    assert_eq!(
        lower(&equip_ability(SORCERY_ONLY_LIMITS, wrong_host)),
        Err("engine:equip variant".to_owned())
    );
}

#[test]
fn an_equip_whose_attach_has_no_operands_refuses() {
    assert_eq!(
        lower(&equip_ability(
            SORCERY_ONLY_LIMITS,
            ATTACH_EFFECT_NO_OPERANDS
        )),
        Err("engine:equip variant".to_owned())
    );
}

#[test]
fn protection_from_an_empty_list_refuses() {
    let empty_each = json(r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Each":[]}}}"#);
    assert_eq!(
        mech::ability(&empty_each),
        Some(Err("engine:protection quality".to_owned()))
    );

    let empty_any_of = json(
        r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Objects":{"kind":"Any","filter":{"kind":"AnyOf","args":[]}}}}}"#,
    );
    assert_eq!(
        mech::ability(&empty_any_of),
        Some(Err("engine:protection quality".to_owned()))
    );
}

#[test]
fn protection_from_colours_still_lowers() {
    let each = json(
        r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Each":[{"Objects":{"kind":"Any","filter":{"kind":"Color","args":"White"}}}]}}}"#,
    );
    assert_eq!(
        mech::ability(&each),
        Some(Ok(Ability::Keyword(Keyword::Protection(1))))
    );

    let any_of = json(
        r#"{"kind":"Keyword","args":{"kind":"Protection","args":{"Objects":{"kind":"Any","filter":{"kind":"AnyOf","args":[{"kind":"Color","args":"White"},{"kind":"Color","args":"Blue"}]}}}}}"#,
    );
    assert_eq!(
        mech::ability(&any_of),
        Some(Ok(Ability::Keyword(Keyword::Protection(0b11))))
    );
}

#[test]
fn enchant_an_empty_any_of_refuses() {
    let empty_any_of =
        json(r#"{"kind":"Enchant","args":{"hosts":{"Permanents":{"kind":"AnyOf","args":[]}}}}"#);
    assert_eq!(
        mech::ability(&empty_any_of),
        Some(Err("engine:enchant filter".to_owned()))
    );
}

#[test]
fn enchant_any_permanent_and_non_empty_any_of_still_lower() {
    let any_perm = json(r#"{"kind":"Enchant","args":{"hosts":{"Permanents":{"kind":"Any"}}}}"#);
    assert_eq!(
        mech::ability(&any_perm),
        Some(Ok(Ability::Keyword(Keyword::Enchant(Hosts {
            types: 0,
            controller: None,
        }))))
    );

    let non_empty = json(
        r#"{"kind":"Enchant","args":{"hosts":{"Permanents":{"kind":"AnyOf","args":[{"kind":"CardType","args":"Artifact"},{"kind":"CardType","args":"Creature"}]}}}}"#,
    );
    assert!(matches!(
        mech::ability(&non_empty),
        Some(Ok(Ability::Keyword(Keyword::Enchant(Hosts {
            types,
            controller: None,
        })))) if types != 0
    ));
}

/// CR 702.5a, 303.4a: a restriction the host types and controller cannot
/// carry ("enchant tapped creature") lowers to the one filter the Aura's
/// target and attachment test share (D-FILT-1).
#[test]
fn enchant_tapped_creature_lowers_to_the_enchant_filter() {
    let tapped = json(
        r#"{"kind":"Enchant","args":{"hosts":{"Permanents":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"Tapped"}]}}}}"#,
    );
    assert!(matches!(
        mech::ability(&tapped),
        Some(Ok(Ability::Keyword(Keyword::EnchantWhere(f))))
            if matches!(*f, Filter::AllOf(ref v) if v.contains(&Filter::Tapped))
    ));
}

fn equip_with(cost: &str, filter: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Activated","args":{{"origin":"Equip",
            "cost":{{"parts":[{cost}]}},
            "limits":{SORCERY_ONLY_LIMITS},
            "announcement":{{"modes":null,"targets":[{{"chooser":null,"constraints":[],
                "count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},"distribute":null,
                "filter":{filter},
                "kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},
                "players":null,"slot":0}}]}},
            "body":{{"instructions":[{ATTACH_EFFECT}]}}}}}}"#
    ))
}

const MANA_3: &str = r#"{"Mana":[{"Generic":3}]}"#;
const YOURS: &str = r#"{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}"#;
const CREATURE: &str = r#"{"kind":"CardType","args":"Creature"}"#;

/// CR 702.6a, 702.6c: a limit on the target keeps the whole filter, which
/// holds "creature you control" beside it.
#[test]
fn an_equip_with_a_limit_on_its_target_lowers_to_equip_where() {
    let f = format!(
        r#"{{"kind":"AllOf","args":[{CREATURE},{{"kind":"Subtype","args":"Hero"}},{YOURS}]}}"#
    );
    match lower(&equip_with(MANA_3, &f)) {
        Ok(Ability::Keyword(Keyword::EquipWhere { cost, target, .. })) => {
            assert_eq!(cost.parts.len(), 1);
            let Filter::AllOf(parts) = *target else {
                panic!("an AllOf");
            };
            assert!(parts.contains(&Filter::Subtype("Hero".into())));
        }
        other => panic!("expected EquipWhere, got {other:?}"),
    }
}

/// CR 702.6a, 119.4: a cost that is not plain mana is `EquipWhere` too.
#[test]
fn an_equip_that_costs_life_lowers_to_equip_where() {
    let f = format!(r#"{{"kind":"AllOf","args":[{CREATURE},{YOURS}]}}"#);
    let life = r#"{"Life":{"args":3,"kind":"Constant"}}"#;
    assert!(matches!(
        lower(&equip_with(life, &f)),
        Ok(Ability::Keyword(Keyword::EquipWhere { .. }))
    ));
}

/// CR 702.6a: a limit that drops "you control" is not the target of an equip.
#[test]
fn an_equip_limit_without_you_control_refuses() {
    let f = format!(r#"{{"kind":"AllOf","args":[{CREATURE},{{"kind":"Subtype","args":"Hero"}}]}}"#);
    assert_eq!(
        lower(&equip_with(MANA_3, &f)),
        Err("engine:equip variant".to_owned())
    );
}
