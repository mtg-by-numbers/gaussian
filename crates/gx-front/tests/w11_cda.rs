//! The cda family's stub (`gx_front::lower::cda`): it is registered, lowers no
//! kinds and is at version `cda/0`. The cda family edits this file alone.

gx_alloc::install!();

use gx_front::lower::{cda, families};

#[test]
fn cda_registers_no_kinds_yet() {
    assert!(cda::KINDS.is_empty());
    assert_eq!(cda::VERSION, "cda/0");
    let f = families::ALL
        .iter()
        .find(|f| f.name == "cda")
        .expect("the family is registered");
    assert!(f.kinds.is_empty());
    assert_eq!(f.version, "cda/0");
}
