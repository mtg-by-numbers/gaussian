//! The dmgtrig family's stub (`gx_front::lower::dmgtrig`): it is registered, lowers no
//! kinds and is at version `dmgtrig/0`. The dmgtrig family edits this file alone.

gx_alloc::install!();

use gx_front::lower::{dmgtrig, families};

#[test]
fn dmgtrig_registers_no_kinds_yet() {
    assert!(dmgtrig::KINDS.is_empty());
    assert_eq!(dmgtrig::VERSION, "dmgtrig/0");
    let f = families::ALL
        .iter()
        .find(|f| f.name == "dmgtrig")
        .expect("the family is registered");
    assert!(f.kinds.is_empty());
    assert_eq!(f.version, "dmgtrig/0");
}
