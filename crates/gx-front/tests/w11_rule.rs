//! The rule family (`gx_front::lower::rule`, CR 613.11, 508.1c, 509.1b,
//! 508.1g-508.1h, 509.1d, 508.1d): it is registered at version `rule/4` with its
//! kinds, lowers a `Prohibit` of attacking, blocking or being blocked with no
//! filter, and refuses the rest by name. The rule family edits this file
//! alone; `combat_tax.rs` holds the combat costs it lowers.

gx_alloc::install!();

use gx_front::ir::change::Change;
use gx_front::ir::rule::Rule;
use gx_front::json;
use gx_front::lower::{families, rule};

fn change(text: &str) -> Option<Result<Change, String>> {
    let v = json::parse(text.as_bytes()).expect("valid json");
    rule::change(&v)
}

fn rule_of(text: &str) -> Rule {
    match change(text) {
        Some(Ok(Change::Rule(r))) => *r,
        other => panic!("not a rule change: {other:?}"),
    }
}

#[test]
fn rule_registers_its_kinds_at_its_version() {
    assert_eq!(rule::VERSION, "rule/4");
    for k in [
        "Change::Rule",
        "RuleChange::Prohibit",
        "RuleChange::CombatCost",
        "RuleChange::RequireCombat",
        "RequirementAmount::AtLeast",
        "ObjectAction::Attack",
        "AttackDefenders::Any",
        "AttackDefenders::Players",
        "AttackDefenders::PlayersAndPlaneswalkers",
        "PlayerRef::DeclaringPlayer",
        "ObjectAction::Block",
        "ObjectAction::BeBlocked",
    ] {
        assert!(rule::KINDS.contains(&k), "{k}");
    }
    let f = families::ALL
        .iter()
        .find(|f| f.name == "rule")
        .expect("the family is registered");
    assert_eq!(f.kinds, rule::KINDS);
    assert_eq!(f.version, "rule/4");
}

/// CR 508.1c, 509.1b: an unconditional prohibition lowers.
#[test]
fn an_unconditional_prohibition_lowers() {
    let c = |body: &str| format!(r#"{{"kind":"Rule","args":{{"Prohibit":{body}}}}}"#);
    assert_eq!(rule_of(&c(r#"{"Attack":"Any"}"#)), Rule::CantAttack);
    assert_eq!(rule_of(&c(r#"{"Block":{"kind":"Any"}}"#)), Rule::CantBlock);
    assert_eq!(
        rule_of(&c(r#"{"BeBlocked":{"kind":"Any"}}"#)),
        Rule::CantBeBlocked
    );
}

/// A prohibition with a filter, a requirement and the other rule changes
/// refuse by name; another change kind is not this family's.
#[test]
fn the_rest_refuses_by_name() {
    let c = |args: &str| change(&format!(r#"{{"kind":"Rule","args":{args}}}"#));
    let refused = |r: Option<Result<Change, String>>| r.expect("asked").expect_err("refused");
    assert_eq!(
        refused(c(
            r#"{"Prohibit":{"BeBlocked":{"args":"Wall","kind":"Subtype"}}}"#
        )),
        "shape:blocked except"
    );
    assert_eq!(
        refused(c(
            r#"{"Prohibit":{"Block":{"args":{"kind":"Flying"},"kind":"HasKeyword"}}}"#
        )),
        "shape:rule block except"
    );
    assert_eq!(
        refused(c(r#"{"Prohibit":{"Attack":{"Players":{}}}}"#)),
        "shape:rule attack where"
    );
    assert_eq!(
        refused(c(r#"{"Prohibit":"Counter"}"#)),
        "ObjectAction::Counter"
    );
    assert_eq!(
        refused(c(r#"{"RequireCombat":{"action":{"Attack":"Any"}}}"#)),
        "RuleChange::RequireCombat"
    );
    assert!(change(r#"{"kind":"Pump","args":{}}"#).is_none());
}
