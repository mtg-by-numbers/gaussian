//! Activation listing (`gx-core::control::activate`): the four-seat Commander
//! game `policy_cost::verify` plays ends in the same state whether a policy
//! answers every decision live or the recorded answers are replayed, when the
//! activation affordability test rules an ability out on its cached full
//! potential before paying `costs::lost` and a second potential walk.
//!
//! The listing is what a decision answers over, so one legal option gained or
//! lost changes the answers the recorded game replays and the end-state blob
//! hash with them: equal hashes mean the same option list at every decision,
//! under an engine policy (`Heuristic`) and under a random one (`Random`),
//! whose games differ. Prints each hash so a run can be compared across
//! branches; never prints a card name.

gx_alloc::install!();

use gx_bench::policy_cost;
use gx_policy::{Heuristic, Random};

/// Plays the pair once, checks it, and returns `(policy, replay)` hashes.
fn play(name: &str, check: policy_cost::PairCheck) -> (u128, u128) {
    println!(
        "activation_listing ({name}): {} decisions, policy {:032x}, replay {:032x}",
        check.policy_decisions, check.policy_hash, check.replay_hash
    );
    assert!(check.policy_decisions > 0, "{name}: zero decisions");
    assert_eq!(
        check.policy_decisions, check.replay_decisions,
        "{name}: decision count mismatch"
    );
    assert_eq!(
        check.policy_hash, check.replay_hash,
        "{name}: end-state hash mismatch"
    );
    assert_eq!(check.policy_allocs, 0, "{name}: policy run allocated");
    assert_eq!(check.replay_allocs, 0, "{name}: replay run allocated");
    (check.policy_hash, check.replay_hash)
}

fn verify<P: gx_policy::Policy + Copy>(name: &str, pol: P) -> Option<(u128, u128)> {
    let Some(check) = policy_cost::verify(pol).unwrap_or_else(|e| panic!("verify {name}: {e:?}"))
    else {
        println!(
            "activation_listing ({name}): SKIP: {}",
            gx_front::ogram::ABSENT
        );
        return None;
    };
    Some(play(name, check))
}

#[test]
fn the_activation_listing_is_the_same_game_under_either_policy() {
    let heuristic = verify("heuristic", Heuristic::new());
    let random = verify("random", Random);
    let (Some(heuristic), Some(random)) = (heuristic, random) else {
        return;
    };
    // Two different games: one hash pair, not two runs of the same list.
    assert_ne!(
        heuristic.0, random.0,
        "the heuristic and random games must differ"
    );
}
