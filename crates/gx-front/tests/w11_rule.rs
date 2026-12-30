//! The rule family (`gx_front::lower::rule`, CR 613.11, 508.1c, 509.1b,
//! 508.1g-508.1h, 509.1d, 508.1d): it is registered at version `rule/6` with its
//! kinds, lowers a `Prohibit` of attacking, blocking or being blocked with no
//! filter, and refuses the rest by name. The rule family edits this file
//! alone; `combat_tax.rs` holds the combat costs it lowers.

gx_alloc::install!();

use gx_front::ir::change::Change;
use gx_front::ir::filter::Filter;
use gx_front::ir::rule::Rule;
use gx_front::json;
use gx_front::lower::{rule};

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

/// CR 509.1b: "can't be blocked by <filter>" lowers to the one rule a `chars`
/// bit cannot hold, its filter carried to the compiler as the blocker filter.
#[test]
fn a_blocked_by_filter_lowers_to_the_blocked_by_change() {
    let c = |body: &str| {
        let mut text = String::from(r#"{"kind":"Rule","args":{"Prohibit":{"BeBlocked":"#);
        text.push_str(body);
        text.push_str("}}}");
        change(&text)
    };
    match c(r#"{"kind":"Subtype","args":"Wall"}"#) {
        Some(Ok(Change::Rule(r))) => match *r {
            Rule::BlockedBy(f) => assert_eq!(f, Filter::Subtype("Wall".to_owned())),
            other => panic!("not a blocked-by rule: {other:?}"),
        },
        other => panic!("not a blocked-by change: {other:?}"),
    }
}

/// CR 509.1b: "can't block <filter>" lowers to the blocked-by change's
/// mirror, its filter the attacker's; "can block only creatures with flying"
/// is the `Not` of the filter.
#[test]
fn a_block_filter_lowers_to_the_cant_block_change() {
    let c = |body: &str| {
        let mut text = String::from(r#"{"kind":"Rule","args":{"Prohibit":{"Block":"#);
        text.push_str(body);
        text.push_str("}}}");
        change(&text)
    };
    match c(r#"{"kind":"Subtype","args":"Human"}"#) {
        Some(Ok(Change::Rule(r))) => match *r {
            Rule::CantBlockMatching(f) => assert_eq!(f, Filter::Subtype("Human".to_owned())),
            other => panic!("not a can't-block rule: {other:?}"),
        },
        other => panic!("not a can't-block change: {other:?}"),
    }
    match c(r#"{"kind":"Not","args":{"kind":"HasKeyword","args":{"kind":"Flying"}}}"#) {
        Some(Ok(Change::Rule(r))) => {
            assert!(matches!(*r, Rule::CantBlockMatching(Filter::Not(_))));
        }
        other => panic!("not a can't-block change: {other:?}"),
    }
}

/// A prohibition with a filter, a requirement and the other rule changes
/// refuse by name; another change kind is not this family's.
#[test]
fn the_rest_refuses_by_name() {
    let c = |args: &str| change(&format!(r#"{{"kind":"Rule","args":{args}}}"#));
    let refused = |r: Option<Result<Change, String>>| r.expect("asked").expect_err("refused");
    // A "can't be blocked" filter the lowering has no form for keeps the
    // shape refusal.
    assert_eq!(
        refused(c(r#"{"Prohibit":{"BeBlocked":{"kind":"Counters"}}}"#)),
        "shape:blocked except"
    );
    assert_eq!(
        refused(c(r#"{"Prohibit":{"Block":{"kind":"Counters"}}}"#)),
        "shape:rule block except"
    );
    assert_eq!(
        refused(c(r#"{"Prohibit":{"Attack":{"Players":{}}}}"#)),
        "shape:rule attack who"
    );
    assert_eq!(
        refused(c(r#"{"Prohibit":"Transform"}"#)),
        "ObjectAction::Transform"
    );
    assert_eq!(
        refused(c(r#"{"RequireCombat":{"action":{"Attack":"Any"}}}"#)),
        "RuleChange::RequireCombat"
    );
    assert!(change(r#"{"kind":"Pump","args":{}}"#).is_none());
}

/// CR 101.2, 701.6a: "can't be countered", said of other spells than the source, is a rule.
#[test]
fn a_counter_prohibition_lowers() {
    let c = r#"{"kind":"Rule","args":{"Prohibit":"Counter"}}"#;
    assert_eq!(rule_of(c), Rule::CantBeCountered);
}

/// CR 602.5: "its activated abilities can't be activated" lowers to the one rule
/// that bars every activation; a filtered one stays refused.
#[test]
fn an_activation_prohibition_lowers() {
    let c = |body: &str| format!(r#"{{"kind":"Rule","args":{{"Prohibit":{body}}}}}"#);
    assert_eq!(rule_of(&c(r#"{"Activate":"Any"}"#)), Rule::CantActivate);
}

/// An event that can't happen to an object (CR 614.17): counters of one kind or of any, and an untap;
/// a kind only a player has refuses.
#[test]
fn an_event_that_cant_happen_lowers_with_its_kind() {
    use gx_front::ir::effect::Counter;
    use gx_front::ir::rule::Happening;
    let prohibit = |a: &str| format!(r#"{{"kind":"Rule","args":{{"Prohibit":{a}}}}}"#);
    let of = |a: &str| match rule_of(&prohibit(a)) {
        Rule::CantHappen(h) => h,
        r => panic!("{r:?}"),
    };
    assert_eq!(of(r#""Untap""#), Happening::Untap);
    assert_eq!(of(r#""TurnFaceUp""#), Happening::TurnFaceUp);
    assert_eq!(of(r#""PhaseIn""#), Happening::PhaseIn);
    assert_eq!(of(r#""BecomeSuspected""#), Happening::BecomeSuspected);
    assert_eq!(of(r#""Sacrifice""#), Happening::Sacrificed);
    assert_eq!(
        of(r#"{"ReceiveCounters":null}"#),
        Happening::ReceiveCounters(None)
    );
    assert_eq!(
        of(r#"{"ReceiveCounters":{"PowerToughness":[-1,-1]}}"#),
        Happening::ReceiveCounters(Some(Counter::MinusOne))
    );
    let poison = change(&prohibit(
        r#"{"ReceiveCounters":{"Named":"PoisonCounter"}}"#,
    ));
    assert!(matches!(poison, Some(Err(_))), "{poison:?}");
}
