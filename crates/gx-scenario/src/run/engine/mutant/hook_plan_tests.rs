//! `HookPlan` checks, split out of `mutant.rs` (no behaviour change) so the
//! group list keeps room under the file cap.

use super::*;
use crate::run::engine::ScenarioProgram;
use gx_state::store::n4;

#[test]
fn program_only_mutants_skip_before_snapshot() {
    let sc = crate::dsl::parse(
        "scenario t\ncites 119.5\nsource cr-rule 119.5\nseats 2\n[setup]\nturn p1 main1\n",
    )
    .expect("parses");
    for m in [
        Mutation::None,
        Mutation::PassIgnored,
        Mutation::StaticPumpIgnored,
        Mutation::AttachIgnored,
        Mutation::CostLegsDropped,
        Mutation::CdaNotFirst,
    ] {
        let mut g: Game<n4::Store> = Game::new(&sc, m, ScenarioProgram::default());
        assert!(
            g.before(Some(Opcode::GainLife), &[0; 8]).is_none(),
            "{m} should return None from before"
        );
    }
    // A non-slot hook runs `before` without copying slots.
    let mut g: Game<n4::Store> =
        Game::new(&sc, Mutation::LifeUnchanged, ScenarioProgram::default());
    let b = g
        .before(Some(Opcode::GainLife), &[0; 8])
        .expect("LifeUnchanged uses after");
    assert!(b.slots.is_empty());
    assert!(!b.lives.is_empty());
}
