//! The `hbot` blocker stage (HB6) over real four-seat Commander games: every
//! declare-blockers decision over 40 seeds is checked against the rules
//! restated in `hbot/block_rules.rs` — BR1 to BR5, with the engine's floor
//! BR0 — from the seat view and the legal list, apart from the policy. Each
//! of BR1 to BR5 must decide at least one served pick, or this test names the
//! one it did not see and fails. The scan runs 40 seeds rather than 20
//! because a menace attacker this seat chooses to block is rare in these
//! decks: over the first 20 seeds BR5 is served once, over 40 it is served in
//! five games. A second scan prints the census over 5 seeds (report only).
//! The games are the four fixed decks beside the test, and every answer runs
//! under the checking allocator (`harness::play`).

gx_alloc::install!();

#[path = "hbot/harness.rs"]
mod harness;

// The combat math HB5's rules restate; the blocker rules read part of it, so
// the rest is allowed to go unused in this test binary.
#[path = "hbot/attack_math.rs"]
#[allow(dead_code)]
mod attack_math;

#[path = "hbot/block_rules.rs"]
mod block_rules;

use block_rules::{Rules, Seen, describe};
use gx_core::control::DecisionKind;
use gx_policy::Hbot;
use harness::{N, Table, link_fixture, play};

const FIXED_DECKS: &str = include_str!("fixtures/game_decks.tsv");

/// The rules' answer at every declare-blockers decision over `seeds`.
fn scan(c: &impl Table, seeds: core::ops::RangeInclusive<u64>) -> (Seen, u32) {
    let mut seen = Seen::default();
    let mut n = 0u32;
    for seed in seeds {
        let mut pols: [Hbot; N] = core::array::from_fn(|_| Hbot::new());
        let mut rules = Rules::new();
        play(c, seed, true, &mut pols, &mut |v, p, i| {
            if p.kind != DecisionKind::DeclareBlockers {
                return;
            }
            let Some(e) = rules.expect(v, p) else {
                return;
            };
            assert_eq!(
                usize::from(i),
                e.index,
                "seed {seed} seat {} turn {} step {}: wanted {:?} at index {}, got {i}\n{}\n{}",
                v.seat(),
                v.turn(),
                v.step(),
                e.rule,
                e.index,
                rules.dump(),
                describe(v, p)
            );
            seen.see(&e);
            n += 1;
        });
    }
    (seen, n)
}

#[test]
fn every_block_rule_holds_on_real_decisions() {
    let c = link_fixture(FIXED_DECKS);
    let (seen, n) = scan(&c, 1..=40);
    println!(
        "block rule census over seeds 1-40: BR0 {}, BR1 {}, BR2 {}, BR3 {}, BR4 {}, BR5 {}, \
         DONE {} ({n} decisions)",
        seen.br0, seen.br1, seen.br2, seen.br3, seen.br4, seen.br5, seen.done
    );
    assert!(n > 0, "no block decision in 40 seeds");
    assert!(seen.br1 > 0, "never saw BR1 (a killing or even trade)");
    assert!(
        seen.br2 > 0,
        "never saw BR2 (a chump against lethal damage)"
    );
    assert!(seen.br3 > 0, "never saw BR3 (a chump against the clock)");
    assert!(
        seen.br4 > 0,
        "never saw BR4 (the biggest threat taking the first blocker)"
    );
    assert!(
        seen.br5 > 0,
        "never saw BR5 (the second blocker a menace attacker is owed)"
    );
}

/// The agreement note (report only): the rule census over five seeds with
/// every seat on `hbot`.
#[test]
fn agreement_note() {
    let c = link_fixture(FIXED_DECKS);
    let (seen, n) = scan(&c, 1..=5);
    println!(
        "agreement note: {n} block decisions over seeds 1-5; BR0 {}, BR1 {}, BR2 {}, \
         BR3 {}, BR4 {}, BR5 {}, DONE {}",
        seen.br0, seen.br1, seen.br2, seen.br3, seen.br4, seen.br5, seen.done
    );
    assert!(n > 0, "no block decision in 5 seeds");
}
