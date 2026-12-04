//! The `hbot` attacker stage (HB5) over real four-seat Commander games: every
//! declare-attackers decision over 20 seeds is checked against the rules
//! restated in `hbot/attack_rules.rs` — AR1, AR2, AR3, AR4, AR5, AR6, AR7 and
//! AR9 — from the seat view and the legal list, apart from the policy. Each
//! rule must decide at least one served pick, or this test names the one it
//! did not see and fails. A second scan prints the rule census over 5 seeds
//! (report only). The games are the four fixed decks beside the test, and
//! every answer runs under the checking allocator (`harness::play`).

gx_alloc::install!();

#[path = "hbot/harness.rs"]
mod harness;

#[path = "hbot/attack_math.rs"]
mod attack_math;

#[path = "hbot/attack_rules.rs"]
mod attack_rules;

use attack_rules::{Seen, describe, expect};
use gx_core::control::DecisionKind;
use gx_policy::Hbot;
use harness::{N, Table, link_fixture, play};

const FIXED_DECKS: &str = include_str!("fixtures/game_decks.tsv");

/// The rules' answer at every declare-attackers decision over `seeds`.
fn scan(c: &impl Table, seeds: core::ops::RangeInclusive<u64>) -> (Seen, u32) {
    let mut seen = Seen::default();
    let mut n = 0u32;
    for seed in seeds {
        let mut pols: [Hbot; N] = core::array::from_fn(|_| Hbot::new());
        play(c, seed, true, &mut pols, &mut |v, p, i| {
            if p.kind != DecisionKind::DeclareAttackers {
                return;
            }
            let Some(e) = expect(v, p) else {
                return;
            };
            assert_eq!(
                usize::from(i),
                e.index,
                "seed {seed} seat {}: wanted {:?} at index {}, got {i}\n{}",
                v.seat(),
                e.rule,
                e.index,
                describe(v, p)
            );
            seen.see(&e);
            n += 1;
        });
    }
    (seen, n)
}

#[test]
fn every_attack_rule_holds_on_real_decisions() {
    let c = link_fixture(FIXED_DECKS);
    let (seen, n) = scan(&c, 1..=20);
    println!(
        "attack rule census over seeds 1-20: AR1 {}, AR2 {}, AR3 {}, AR4 {}, AR5 {}, \
         AR6 {}, AR7 {}, AR9 {}, DONE {} ({n} decisions)",
        seen.ar1, seen.ar2, seen.ar3, seen.ar4, seen.ar5, seen.ar6, seen.ar7, seen.ar9, seen.done
    );
    assert!(n > 0, "no attack decision in 20 seeds");
    assert!(seen.ar1 > 0, "never saw AR1 (a required attacker)");
    assert!(seen.ar2 > 0, "never saw AR2 (nothing can block it)");
    assert!(seen.ar3 > 0, "never saw AR3 (a block trades even or worse)");
    assert!(seen.ar4 > 0, "never saw AR4 (the best blocker held back)");
    assert!(seen.ar5 > 0, "never saw AR5 (the commander clock)");
    assert!(
        seen.ar6 > 0,
        "never saw AR6 (an attacker with two defenders)"
    );
    assert!(seen.ar7 > 0, "never saw AR7 (lethal pressure)");
    assert!(seen.ar9 > 0, "never saw AR9 (the swarm)");
}

/// The agreement note (report only): the rule census over five seeds with
/// every seat on `hbot`.
#[test]
fn agreement_note() {
    let c = link_fixture(FIXED_DECKS);
    let (seen, n) = scan(&c, 1..=5);
    println!(
        "agreement note: {n} attack decisions over seeds 1-5; AR1 {}, AR2 {}, AR3 {}, \
         AR4 {}, AR5 {}, AR6 {}, AR7 {}, AR9 {}, DONE {}",
        seen.ar1, seen.ar2, seen.ar3, seen.ar4, seen.ar5, seen.ar6, seen.ar7, seen.ar9, seen.done
    );
    assert!(n > 0, "no attack decision in 5 seeds");
}
