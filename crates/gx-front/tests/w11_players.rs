//! The players family's stub (`gx_front::lower::players`): it is registered, lowers no
//! kinds and is at version `players/0`. The players family edits this file alone.

gx_alloc::install!();

use gx_front::lower::{families, players};

#[test]
fn players_registers_no_kinds_yet() {
    assert!(players::KINDS.is_empty());
    assert_eq!(players::VERSION, "players/0");
    let f = families::ALL
        .iter()
        .find(|f| f.name == "players")
        .expect("the family is registered");
    assert!(f.kinds.is_empty());
    assert_eq!(f.version, "players/0");
}
