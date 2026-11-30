//! The cycling family's stub (`gx_front::lower::cycling`): it is registered, lowers no
//! kinds and is at version `cycling/0`. The cycling family edits this file alone.

gx_alloc::install!();

use gx_front::lower::{cycling, families};

#[test]
fn cycling_registers_no_kinds_yet() {
    assert!(cycling::KINDS.is_empty());
    assert_eq!(cycling::VERSION, "cycling/0");
    let f = families::ALL
        .iter()
        .find(|f| f.name == "cycling")
        .expect("the family is registered");
    assert!(f.kinds.is_empty());
    assert_eq!(f.version, "cycling/0");
}
