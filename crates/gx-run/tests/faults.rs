//! `gx_run::faults` on real games: a clean seed reports no fault, and a
//! mutant that drops the last option of a one-entry list is found, with the
//! seed and decision that replay it. The card data must be present.

gx_alloc::install!();

use gx_run::consequence;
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

#[test]
fn a_question_whose_every_answer_gives_one_position_is_listed() {
    let t = game::fixed().expect("the pinned card release is present");
    let clean = consequence::sample(&t, 1, CAP, 1, 6, &|_, i| i).expect("plays");
    assert!(clean.probed > 5, "{} probed", clean.probed);
    assert!(clean.quiet.len() < clean.probed as usize, "{:?}", clean.quiet);

    // The wrong engine: every answer is applied as the first, so no question has a consequence.
    let mutant = consequence::sample(&t, 1, CAP, 1, 6, &|_, _| 0).expect("plays");
    assert_eq!(mutant.quiet.len() as u64, mutant.probed, "{:?}", mutant.quiet);
    assert!(mutant.quiet.len() > clean.quiet.len());
    let text = consequence::report(&[mutant]);
    assert!(text.contains("quiet n="), "{text}");
    assert!(text.contains("first seed=1 decision="), "{text}");
}

#[test]
fn the_order_of_triggers_is_an_allowed_kind_with_its_reason() {
    use gx_run::consequence::{ALLOWED, Key, Quiet, Sampled};
    assert!(ALLOWED.iter().all(|a| !a.reason.is_empty()));
    let key = Key { ask: "TriggerOrder Plain".into(), frame: "TriggerOrder".into(), card: String::new() };
    let q = |allowed| Quiet { key: key.clone(), allowed, seed: 3, decision: 9, options: 2 };
    let run = Sampled { decisions: 10, probed: 2, quiet: vec![q(Some("trigger-order")), q(None)] };
    let text = consequence::report(&[run]);
    let (open, kept) = text.split_once("allowed=").expect("allowed line");
    assert!(open.starts_with("quiet n=1"), "{text}");
    assert!(kept.contains("CR 603.3b") && text.contains("2 quiet (1 not allowed)"), "{text}");
}
