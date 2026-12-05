//! The rule family's combat costs (`gx_front::lower::rule`, CR 508.1g-508.1h,
//! 509.1d): a `CombatCost` the declaring player pays for one mana part lowers
//! to an `AttackTax` (the seat, or the seat and its planeswalkers) or a
//! `BlockTax`; everything else refuses by shape.

gx_alloc::install!();

use gx_front::ir::change::Change;
use gx_front::ir::cost::ManaCost;
use gx_front::ir::rule::Rule;
use gx_front::json;
use gx_front::lower::{families, rule};

fn change(text: &str) -> Option<Result<Change, String>> {
    let v = json::parse(text.as_bytes()).expect("valid json");
    rule::change(&v)
}

fn rule_of(args: &str) -> Rule {
    match change(&format!(r#"{{"kind":"Rule","args":{args}}}"#)) {
        Some(Ok(Change::Rule(r))) => *r,
        other => panic!("not a rule change: {other:?}"),
    }
}

fn refused(args: &str) -> String {
    change(&format!(r#"{{"kind":"Rule","args":{args}}}"#))
        .expect("asked")
        .expect_err("refused")
}

/// The release's shape of the 004 enchantment: a tax of {2} on attacking the
/// source's controller (CR 508.1g).
const YOU: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;

fn cost(part: &str) -> String {
    format!(
        r#"{{"action":{part},"cost":{{"parts":[{{"Mana":[{{"Generic":2}}]}}]}},"payer":{{"kind":"DeclaringPlayer"}}}}"#
    )
}

#[test]
fn a_tax_on_the_seat_lowers_to_an_attack_tax() {
    let args = format!(
        r#"{{"CombatCost":{}}}"#,
        cost(&format!(r#"{{"Attack":{{"Players":{YOU}}}}}"#))
    );
    let Rule::AttackTax { cost, walkers } = rule_of(&args) else {
        panic!("not an attack tax");
    };
    assert_eq!(
        cost,
        ManaCost {
            generic: 2,
            ..ManaCost::default()
        }
    );
    assert!(!walkers, "Players is the seat alone");
}

/// CR 508.1h: the same cost over the seat and the planeswalkers it controls.
#[test]
fn a_tax_on_the_seat_and_its_planeswalkers_sets_walkers() {
    let args = format!(
        r#"{{"CombatCost":{}}}"#,
        cost(&format!(
            r#"{{"Attack":{{"PlayersAndPlaneswalkers":{YOU}}}}}"#
        ))
    );
    let Rule::AttackTax { walkers, cost } = rule_of(&args) else {
        panic!("not an attack tax");
    };
    assert!(walkers);
    assert_eq!(cost.generic, 2);
}

/// CR 509.1d: creatures can't block unless their controller pays.
#[test]
fn a_block_tax_lowers_to_a_block_tax() {
    let args = format!(
        r#"{{"CombatCost":{}}}"#,
        cost(r#"{"Block":{"kind":"Any"}}"#)
    );
    let Rule::BlockTax(cost) = rule_of(&args) else {
        panic!("not a block tax");
    };
    assert_eq!(cost.generic, 2);
}

/// Another payer, another cost, another action and another player set refuse
/// by shape; a key this family does not read refuses rather than drop.
#[test]
fn the_rest_refuses_by_shape() {
    let attack = format!(r#"{{"Attack":{{"Players":{YOU}}}}}"#);
    let body = |action: &str, cost: &str, payer: &str| {
        format!(r#"{{"CombatCost":{{"action":{action},"cost":{cost},"payer":{payer}}}}}"#)
    };
    let mana = r#"{"parts":[{"Mana":[{"Generic":2}]}]}"#;
    assert_eq!(
        refused(&body(&attack, mana, r#"{"kind":"Controller"}"#)),
        "shape:combat payer"
    );
    assert_eq!(
        refused(&body(
            &attack,
            r#"{"parts":[{"Life":{"args":2,"kind":"Constant"}}]}"#,
            r#"{"kind":"DeclaringPlayer"}"#
        )),
        "shape:combat cost"
    );
    assert_eq!(
        refused(&body(
            &attack,
            r#"{"parts":[]}"#,
            r#"{"kind":"DeclaringPlayer"}"#
        )),
        "shape:combat cost"
    );
    assert_eq!(
        refused(&body(
            r#"{"Attack":"Any"}"#,
            mana,
            r#"{"kind":"DeclaringPlayer"}"#
        )),
        "shape:combat action"
    );
    assert_eq!(
        refused(&body(
            r#"{"BeBlocked":{"kind":"Any"}}"#,
            mana,
            r#"{"kind":"DeclaringPlayer"}"#
        )),
        "shape:combat action"
    );
    assert_eq!(
        refused(&body(
            r#"{"Attack":{"Players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}}}"#,
            mana,
            r#"{"kind":"DeclaringPlayer"}"#
        )),
        "shape:combat players"
    );
    assert_eq!(
        refused(&format!(
            r#"{{"CombatCost":{{"action":{attack},"cost":{mana},"payer":{{"kind":"DeclaringPlayer"}},"unless":{{"kind":"Source"}}}}}}"#
        )),
        "shape:combat key"
    );
}

/// The family registers `RuleChange::CombatCost` and the three kinds a tax's
/// action reads at its new version: the card gate refuses a card by any schema
/// kind `KINDS` lacks, so a tax's own kinds are named here even though a
/// `Prohibit` of them still refuses by shape.
#[test]
fn the_family_registers_the_combat_cost_kinds() {
    assert_eq!(rule::VERSION, "rule/7");
    for k in [
        "RuleChange::CombatCost",
        "AttackDefenders::Players",
        "AttackDefenders::PlayersAndPlaneswalkers",
        "PlayerRef::DeclaringPlayer",
    ] {
        assert!(rule::KINDS.contains(&k), "{k}");
    }
    let f = families::ALL
        .iter()
        .find(|f| f.name == "rule")
        .expect("the family is registered");
    assert_eq!(f.version, rule::VERSION);
}
