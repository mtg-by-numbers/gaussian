//! Lowering of `RequirementAmount::Each` (`BeBlocked` all-creatures lure,
//! CR 509.1c) and `KeywordAction::TapOrUntap` (CR 701.26a, 701.26b, 608.2d).

gx_alloc::install!();

use gx_front::ir::change::Change;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{ObjRef, ObjSet};
use gx_front::ir::rule::Rule;
use gx_front::json;
use gx_front::lower::{LOWERED, ability, families, flow, rule};

fn rule_change(text: &str) -> Result<Change, String> {
    let v = json::parse(text.as_bytes()).expect("valid json");
    rule::change(&v).expect("rule family handles Change::Rule")
}

fn require_combat(body: &str) -> Result<Change, String> {
    rule_change(&format!(
        r#"{{"kind":"Rule","args":{{"RequireCombat":{body}}}}}"#
    ))
}

#[test]
fn be_blocked_by_each_creature_lowers_to_must_be_blocked_by_all() {
    let creature = require_combat(
        r#"{"action":{"BeBlocked":{"kind":"CardType","args":"Creature"}},"amount":"Each"}"#,
    );
    assert_eq!(
        creature,
        Ok(Change::Rule(Box::new(Rule::MustBeBlockedByAll)))
    );
    assert_eq!(Rule::MustBeBlockedByAll.code(), (10, 0));

    let any = require_combat(r#"{"action":{"BeBlocked":{"kind":"Any"}},"amount":"Each"}"#);
    assert_eq!(any, Ok(Change::Rule(Box::new(Rule::MustBeBlockedByAll))));
}

#[test]
fn filtered_or_non_lure_each_requirements_keep_refusal() {
    for body in [
        r#"{"action":{"BeBlocked":{"kind":"Subtype","args":"Golem"}},"amount":"Each"}"#,
        r#"{"action":{"BeBlocked":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"HasKeyword","args":{"kind":"Flying"}}]}},"amount":"Each"}"#,
        r#"{"action":{"Block":{"kind":"Any"}},"amount":"Each"}"#,
        r#"{"action":{"Attack":"Any"},"amount":"Each"}"#,
        r#"{"action":{"BeBlocked":{"kind":"CardType","args":"Creature"}},"amount":{"AtLeast":{"kind":"Constant","args":1}}}"#,
        r#"{"action":{"BeBlocked":{"kind":"CardType","args":"Creature"}},"amount":"Each","extra":true}"#,
    ] {
        assert_eq!(
            require_combat(body),
            Err("RuleChange::RequireCombat".to_owned()),
            "{body}"
        );
    }
}

#[test]
fn rule_family_registers_requirement_amount_each() {
    assert!(rule::KINDS.contains(&"RequirementAmount::Each"));
    assert!(families::lowered("RequirementAmount::Each"));
}

#[test]
fn tap_or_untap_keyword_lowers_to_choose_one_tap_or_untap() {
    assert!(LOWERED.contains(&"KeywordAction::TapOrUntap"));

    let op = json::parse(
        br#"{
            "kind":"Keyword",
            "args":{
                "action":{"TapOrUntap":{"object":{"kind":"Target","args":{"index":0,"slot":0}}}},
                "actor":{"kind":"One","args":{"kind":"AbilityController"}}
            }
        }"#,
    )
    .expect("valid json");

    let want = Effect::ChooseOne(Box::new([
        vec![Effect::Tap(ObjSet::One(ObjRef::Target(0)))],
        vec![Effect::Untap(ObjSet::One(ObjRef::Target(0)))],
    ]));
    assert_eq!(ability::effects(&op), Ok(vec![want.clone()]));
    assert_eq!(ability::effect(&op), Ok(want.clone()));

    let opt = json::parse(
        br#"{
            "kind":"Optional",
            "args":{
                "decider":{"kind":"AbilityController"},
                "body":{"instructions":[{
                    "kind":"Effect",
                    "args":{
                        "operation":{
                            "kind":"Keyword",
                            "args":{
                                "action":{"TapOrUntap":{"object":{"kind":"Target","args":{"index":0,"slot":0}}}},
                                "actor":{"kind":"One","args":{"kind":"AbilityController"}}
                            }
                        },
                        "result":0
                    }
                }]}
            }
        }"#,
    )
    .expect("valid json");
    assert_eq!(flow::instruction(&opt), Some(Ok(Effect::May(vec![want]))));
}

#[test]
fn tap_or_untap_rejects_non_controller_actor_or_extra_keys() {
    let wrong_actor = json::parse(
        br#"{
            "kind":"Keyword",
            "args":{
                "action":{"TapOrUntap":{"object":{"kind":"Target","args":{"index":0,"slot":0}}}},
                "actor":{"kind":"One","args":{"kind":"EventSubject"}}
            }
        }"#,
    )
    .expect("valid json");
    assert_eq!(
        ability::effects(&wrong_actor),
        Err("shape:tap or untap actor".to_owned())
    );

    let extra_key = json::parse(
        br#"{
            "kind":"Keyword",
            "args":{
                "action":{"TapOrUntap":{"object":{"kind":"Target","args":{"index":0,"slot":0}},"extra":true}},
                "actor":{"kind":"One","args":{"kind":"AbilityController"}}
            }
        }"#,
    )
    .expect("valid json");
    assert_eq!(
        ability::effects(&extra_key),
        Err("shape:tap or untap".to_owned())
    );
}
