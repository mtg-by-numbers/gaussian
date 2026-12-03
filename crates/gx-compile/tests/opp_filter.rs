//! "An opponent controls" and "an opponent owns" at four seats (CR 102.2, 102.3, 109.5):
//! the compiled filter passes an object controlled (owned) by any seat but the
//! ability's controller, and none the controller controls. Invented filters only.

gx_alloc::install!();

use gx_compile::filter::{Site, Subtypes, compile};
use gx_ir::filter::{Filter, Relation};
use gx_prog::filter::{self, Candidate, FilterCx, sig};

/// A candidate controlled by `ctl` and owned by `own` (seats, one-hot).
fn object(ctl: u32, own: u32) -> Candidate {
    Candidate {
        sig: 1u128 << (sig::CTL + ctl) | 1u128 << (sig::OWNER + own),
        ..Candidate::default()
    }
}

/// The seats among 0 to 3 whose objects (controlled by that seat) pass `f` for a
/// controller at `you`.
fn passing(f: &Filter, you: u8, by: impl Fn(u32) -> Candidate) -> Vec<u32> {
    let f = compile(f, Site::Other, &Subtypes::default()).expect("compiles");
    let cx = FilterCx {
        controller: you,
        source: 0,
        attached: 0,
        source_card: 0,
        ..FilterCx::default()
    };
    (0..4).filter(|&s| filter::test(&f, &by(s), &cx)).collect()
}

/// Every seat but the controller, whoever the controller is.
#[test]
fn an_opponent_controls_is_every_other_seat() {
    let f = Filter::Controller(Relation::Opponent);
    assert_eq!(passing(&f, 0, |s| object(s, s)), [1, 2, 3]);
    assert_eq!(passing(&f, 1, |s| object(s, s)), [0, 2, 3]);
    assert_eq!(passing(&f, 3, |s| object(s, s)), [0, 1, 2]);
}

/// "You control" is the controller alone (the relation's other side).
#[test]
fn you_control_is_the_controller_alone() {
    let f = Filter::Controller(Relation::You);
    assert_eq!(passing(&f, 2, |s| object(s, s)), [2]);
}

/// "An opponent owns" reads the owner, not the controller.
#[test]
fn an_opponent_owns_reads_the_owner() {
    let f = Filter::Owner(Relation::Opponent);
    // Every object is controlled by seat 0; its owner is the seat under test.
    assert_eq!(passing(&f, 0, |s| object(0, s)), [1, 2, 3]);
    assert_eq!(passing(&f, 2, |s| object(0, s)), [0, 1, 3]);
}

/// "Not an opponent's" is the controller alone.
#[test]
fn not_an_opponents_is_the_controller_alone() {
    let f = Filter::Not(Box::new(Filter::Controller(Relation::Opponent)));
    assert_eq!(passing(&f, 1, |s| object(s, s)), [1]);
}
