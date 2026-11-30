//! The casting family's stub (`gx_front::lower::casting`): it is registered, lowers no
//! kinds and is at version `casting/0`. The casting family edits this file alone.

gx_alloc::install!();

use gx_front::lower::{casting, families};

#[test]
fn casting_registers_no_kinds_yet() {
    assert!(casting::KINDS.is_empty());
    assert_eq!(casting::VERSION, "casting/0");
    let f = families::ALL
        .iter()
        .find(|f| f.name == "casting")
        .expect("the family is registered");
    assert!(f.kinds.is_empty());
    assert_eq!(f.version, "casting/0");
}
