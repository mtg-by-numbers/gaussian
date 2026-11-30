//! The rule family's stub (`gx_front::lower::rule`): it is registered, lowers no
//! kinds and is at version `rule/0`. The rule family edits this file alone.

gx_alloc::install!();

use gx_front::lower::{families, rule};

#[test]
fn rule_registers_no_kinds_yet() {
    assert!(rule::KINDS.is_empty());
    assert_eq!(rule::VERSION, "rule/0");
    let f = families::ALL
        .iter()
        .find(|f| f.name == "rule")
        .expect("the family is registered");
    assert!(f.kinds.is_empty());
    assert_eq!(f.version, "rule/0");
}
