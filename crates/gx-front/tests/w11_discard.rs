//! The discard family's stub (`gx_front::lower::discard`): it is registered, lowers no
//! kinds and is at version `discard/0`. The discard family edits this file alone.

gx_alloc::install!();

use gx_front::lower::{discard, families};

#[test]
fn discard_registers_no_kinds_yet() {
    assert!(discard::KINDS.is_empty());
    assert_eq!(discard::VERSION, "discard/0");
    let f = families::ALL
        .iter()
        .find(|f| f.name == "discard")
        .expect("the family is registered");
    assert!(f.kinds.is_empty());
    assert_eq!(f.version, "discard/0");
}
