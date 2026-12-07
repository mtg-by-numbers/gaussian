//! Seam M1Z-3 (D-LABEL): the appended IR variants of the last M1 tail lanes
//! (M1Z-4 to M1Z-13) are reachable; the lane that builds a variant deletes its
//! refusal case here in the same pull request (#2153). M1Z-5's static
//! condition and changes are built (`linked_static.rs`).
//!
//! Routine-level variants compile a hand-built body.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerSet, Zone};

/// The refusal compiling `effect` alone produces, `None` when it compiles.
fn refusal(effect: Effect) -> Option<String> {
    let body = Body {
        targets: Vec::new(),
        effects: vec![effect],
        ..Default::default()
    };
    compile(&body, &Subtypes::default()).err()
}

/// `Effect::SacrificeN` (M1L-21b, CR 701.21a): "each player sacrifices two
/// creatures" compiles (M1L-21b built it).
#[test]
fn sacrifice_n_compiles() {
    let got = refusal(Effect::SacrificeN {
        players: PlayerSet::All,
        set: ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Type(CardType::Creature),
        },
        count: 2,
    });
    assert_eq!(got, None, "a sacrifice of N compiles");
}
