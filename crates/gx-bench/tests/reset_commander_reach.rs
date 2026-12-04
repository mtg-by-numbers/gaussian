//! `RealWorld::reset_commander` clears a recorded world's `Reach`, so a reset
//! game runs unrecorded (`NoJournal`) and never adds to the previous game's
//! counts. Needs no card release.

gx_alloc::install!();

use gx_bench::real::{Real, RealBook};
use gx_bench::real_cmdr::Reach;
use gx_bench::transition::n4::{Policy, RealWorld};

#[test]
fn reset_commander_drops_the_recorded_reach() {
    let real = Real {
        book: RealBook::of(&[]).expect("empty book"),
        decks: Default::default(),
        names: Vec::new(),
        lowerable: 0,
        colours: [0; 4],
        spells: [0; 4],
        facts: Vec::new(),
    };
    let mut w = RealWorld::unstarted(real, Policy::Commander);
    w.reach = Some(Box::new(Reach::new(0)));
    let none: [&[u16]; 4] = [&[]; 4];
    // The start may refuse empty decks; the reset itself must still have run.
    let _ = w.reset_commander(&none, &none, 1, gx_core::control::game::Options::DEFAULT);
    assert!(w.reach.is_none(), "reset_commander left the Reach recorded");
}
