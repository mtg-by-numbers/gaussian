//! The mana family's stub (`gx_front::lower::mana`): it is registered, lowers no
//! kinds and is at version `mana/0`. The mana family edits this file alone.

gx_alloc::install!();

use gx_front::lower::{families, mana};

#[test]
fn mana_registers_no_kinds_yet() {
    assert!(mana::KINDS.is_empty());
    assert_eq!(mana::VERSION, "mana/0");
    let f = families::ALL
        .iter()
        .find(|f| f.name == "mana")
        .expect("the family is registered");
    assert!(f.kinds.is_empty());
    assert_eq!(f.version, "mana/0");
}
