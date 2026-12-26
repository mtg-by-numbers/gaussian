//! Attack-requirement lowering (`gx_front::lower::rule`, CR 508.1d, 613.11):
//! `RuleChange::RequireCombat` with `action: {"Attack":"Any"}` and
//! `amount: {"AtLeast":{"kind":"Constant","args":1}}` lowers to
//! `Change::Rule(Rule::MustAttack)`; every other `RequireCombat` shape keeps
//! its `RuleChange::RequireCombat` refusal.

gx_alloc::install!();

use gx_front::ir::change::Change;
use gx_front::ir::rule::Rule;
use gx_front::json;
use gx_front::lower::{families, rule};

fn change(text: &str) -> Option<Result<Change, String>> {
    let v = json::parse(text.as_bytes()).expect("valid json");
    rule::change(&v)
}

fn refused(args: &str) -> String {
    change(&format!(r#"{{"kind":"Rule","args":{args}}}"#))
        .expect("asked")
        .expect_err("refused")
}

/// CR 508.1d: the release shape of "attacks each combat if able" lowers.
#[test]
fn attacks_each_combat_if_able_lowers_to_must_attack() {
    let text = r#"{"kind":"Rule","args":{"RequireCombat":{"action":{"Attack":"Any"},"amount":{"AtLeast":{"kind":"Constant","args":1}}}}}"#;
    let res = change(text).expect("asked");
    assert_eq!(res, Ok(Change::Rule(Box::new(Rule::MustAttack))));
    assert_eq!(
        gx_front::ir::statics::key(&Change::Rule(Box::new(Rule::MustAttack))),
        (4, 5, 0, None)
    );
}

/// Any other `RequireCombat` shape keeps its `RuleChange::RequireCombat` refusal.
#[test]
fn other_require_combat_shapes_keep_kind_refusal() {
    for args in [
        r#"{"RequireCombat":{"action":{"Block":{"kind":"Subtype","args":"Wall"}},"amount":{"AtLeast":{"kind":"Constant","args":1}}}}"#,
        r#"{"RequireCombat":{"action":{"BeBlocked":{"kind":"Any"}},"amount":{"AtLeast":{"kind":"Constant","args":2}}}}"#,
        r#"{"RequireCombat":{"action":{"Attack":{"Players":{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"Source"}}}}},"amount":{"AtLeast":{"kind":"Constant","args":1}}}}"#,
        r#"{"RequireCombat":{"action":{"Attack":"Any"},"amount":{"AtLeast":{"kind":"Constant","args":2}}}}"#,
        r#"{"RequireCombat":{"action":{"Attack":"Any"},"amount":"Each"}}"#,
        r#"{"RequireCombat":{"action":{"Attack":"Any"}}}"#,
        r#"{"RequireCombat":{"action":{"Attack":"Any"},"amount":{"AtLeast":{"kind":"Constant","args":1}},"extra":true}}"#,
    ] {
        assert_eq!(refused(args), "RuleChange::RequireCombat", "{args}");
    }
}

/// The family registers `RuleChange::RequireCombat` and
/// `RequirementAmount::AtLeast` at `rule/6`.
#[test]
fn the_family_registers_must_attack_kinds() {
    for k in ["RuleChange::RequireCombat", "RequirementAmount::AtLeast"] {
        assert!(rule::KINDS.contains(&k), "{k}");
        assert!(families::lowered(k), "{k}");
    }
}
