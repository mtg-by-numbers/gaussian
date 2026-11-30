//! The pay family's stub (`gx_front::lower::pay`): it is registered, lowers no
//! kinds and is at version `pay/0`. The pay family edits this file alone.

gx_alloc::install!();

use gx_front::lower::{families, pay};

#[test]
fn pay_registers_no_kinds_yet() {
    assert!(pay::KINDS.is_empty());
    assert_eq!(pay::VERSION, "pay/0");
    let f = families::ALL
        .iter()
        .find(|f| f.name == "pay")
        .expect("the family is registered");
    assert!(f.kinds.is_empty());
    assert_eq!(f.version, "pay/0");
}
