//! `gx_run::faults` on real games: a clean seed reports no fault, and a
//! mutant that drops the last option of a one-entry list is found, with the
//! seed and decision that replay it. The card data must be present.

gx_alloc::install!();

use gx_run::faults::{self, Kind};
use gx_run::pair::game;

const CAP: u64 = 300;

#[test]
fn a_list_with_its_last_option_dropped_is_an_empty_list_fault() {
    let t = game::fixed().expect("the pinned card release is present");
    let clean = faults::play(&t, 1, CAP, &|_, _| {}).expect("plays");
    assert!(clean.decisions > 50, "{} decisions", clean.decisions);
    assert_eq!(clean.fault, None, "{:?}", clean.fault);

    // The mutant: the last option of every list is dropped, so a list with one
    // entry is posed empty.
    let mutant = |_: &_, codes: &mut Vec<u32>| {
        if codes.len() == 1 {
            codes.pop();
        }
    };
    let run = faults::play(&t, 1, CAP, &mutant).expect("plays");
    let f = run.fault.clone().expect("an empty list is a fault");
    assert_eq!(f.kind, Kind::Empty);
    assert_eq!((f.seed, f.decision), (1, run.decisions));
    assert!(f.line().starts_with("fault empty-list seed=1 decision="), "{}", f.line());
    let text = faults::report(&[run]);
    assert!(text.contains("1 empty-list, 0 exec-error"), "{text}");
}

#[test]
fn another_stall_is_told_with_its_seed_decision_and_reason() {
    let stall = faults::Stall { seed: 7, decision: 12, reason: "Halt".into() };
    assert_eq!(stall.line(), "stall seed=7 decision=12 Halt");
    let run = faults::Run { decisions: 12, fault: None, stalled: Some(stall) };
    let text = faults::report(&[run]);
    assert!(text.starts_with("stall seed=7 decision=12 Halt\n"), "{text}");
    assert!(text.contains("1 other stalls"), "{text}");
}
