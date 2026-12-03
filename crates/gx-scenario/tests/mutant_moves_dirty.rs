//! #1315 (review item 40): every mutant that moves a slot outside `emit`
//! routes the move through `Game::move_slot_dirty`, so the facets a zone move
//! changes (`ZONE | INCARNATION | ORDER | CE`) are dirty on the moved slot and
//! each change-driven view equals a rebuild from a zeroed `derived` (D4, D11).
//!
//! A stale view lets a mutant "survive" or "die" for the wrong reason. Each
//! row below is one slot-moving site in `crates/gx-scenario/src/run/engine/`:
//! the mutant that reaches it, and a scenario the mutant kills (so the hook ran
//! and the scenario's own expectation is what fails). The dirty marks themselves
//! are taken by the pulls before the end of a run, so the rebuild is what the
//! test reads.

gx_alloc::install!();

use gx_scenario::ledger::{self, Pin};
use gx_scenario::run::engine::Mutation;
use gx_scenario::run::{self, CoreEngine, Outcome};

/// A slot-moving mutant site and the scenario that runs it.
struct Case {
    /// The site: `file: the hook`.
    site: &'static str,
    /// The mutant that reaches the site.
    mutant: &'static str,
    /// A repo-relative scenario the mutant kills.
    scenario: &'static str,
}

/// One row per slot-moving site in `crates/gx-scenario/src/run/engine/mutant/`.
///
/// The two callers that already routed through `move_slot_dirty` (`owed.rs`,
/// `words.rs`) are covered by `owed_moves_dirty.rs`.
const CASES: [Case; 14] = [
    Case {
        site: "attach.rs: the IllegalAuraEnters hook",
        mutant: "IllegalAuraEnters",
        scenario: "scenarios/608/an-aura-with-an-illegal-target-goes-to-the-graveyard.scn",
    },
    Case {
        site: "commander.rs: commander_start_mutation",
        mutant: "CommanderInLibrary",
        scenario: "scenarios/408/a-commander-starts-in-the-command-zone.scn",
    },
    Case {
        site: "cr2_costs.rs: the FlashbackStaysInGraveyard hook",
        mutant: "FlashbackStaysInGraveyard",
        scenario: "scenarios/702/a-flashback-spell-is-exiled-when-it-is-countered.scn",
    },
    Case {
        site: "cr2_game.rs: dealt",
        mutant: "CommanderStaysInDeck",
        scenario: "scenarios/103/each-commander-goes-to-the-command-zone-at-the-deal.scn",
    },
    Case {
        site: "cr2_game.rs: move_one",
        mutant: "FirstMulliganCounted",
        scenario: "scenarios/800/the-first-mulligan-of-a-multiplayer-game-is-free.scn",
    },
    Case {
        site: "cr2_keywords.rs: moved_back",
        mutant: "MilledCardLost",
        scenario: "scenarios/701/a-milled-card-is-found-in-the-graveyard.scn",
    },
    Case {
        site: "cr_1a.rs: the NonactiveDraws hook",
        mutant: "NonactiveDraws",
        scenario: "scenarios/102/the-active-seat-draws-in-its-own-draw-step.scn",
    },
    Case {
        site: "cr_1b.rs: recall_spells",
        mutant: "SpellStaysInHand",
        scenario: "scenarios/112/a-spell-is-a-card-on-the-stack.scn",
    },
    Case {
        site: "cr_701.rs: cr_701_after",
        mutant: "MillOneCard",
        scenario: "scenarios/701/mill-puts-the-top-cards-into-the-graveyard.scn",
    },
    Case {
        site: "leave.rs: put_back",
        mutant: "StolenStays",
        scenario: "scenarios/800/a-bare-leavers-aura-gives-the-creature-back.scn",
    },
    Case {
        site: "moves.rs: move_to_controller",
        mutant: "MoveToController",
        scenario: "scenarios/400/moved-object-is-new.scn",
    },
    Case {
        site: "moves.rs: undo_moves",
        mutant: "NoTurnDraw",
        scenario: "scenarios/117/the-draw-is-done-before-priority-in-the-draw-step.scn",
    },
    Case {
        site: "moves.rs: exile_resolved",
        mutant: "SpellExiled",
        scenario: "scenarios/404/a-resolved-spell-goes-on-top-of-its-graveyard.scn",
    },
    Case {
        site: "start.rs: mutate_deal",
        mutant: "DealShort",
        scenario: "scenarios/103/tape-seating-deals-and-both-keep.scn",
    },
];

/// Every row: the mutant kills its scenario, the moved slot is dirty, and the
/// incremental views equal a rebuild from zero.
#[test]
fn a_mutant_slot_move_dirties_the_views_a_rebuild_would_write() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let mut wrong: Vec<String> = Vec::new();
    for case in &CASES {
        let m = Mutation::by_name(case.mutant).expect("a registered mutant");
        let mut engine = CoreEngine::mutant(m);
        let res = run::run_file(&root, &root.join(case.scenario), &inputs.pin, &mut engine);
        assert!(
            matches!(res.outcome, Outcome::Fail(_)),
            "{}: {} must kill {}: {:?}",
            case.site,
            case.mutant,
            case.scenario,
            res.outcome
        );
        if let Some(Err(why)) = engine.views_off_rebuild() {
            wrong.push(format!("{}: {}: {why}", case.site, case.mutant));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// The oracle itself: a run with no mutant equals a rebuild, so the test above
/// fails on a stale view and not on the oracle.
#[test]
fn a_clean_runs_views_equal_a_rebuild() {
    let pin = Pin::parse("102.1\n");
    let text = "\
scenario stale-view-oracle
cites 102.1
source cr-rule 102.1
seats 2
format duel
def \"Filler Card\" creature 1/1

[setup]
card p1 hand \"Filler Card\"
card p1 library \"Filler Card\" x 3
card p2 library \"Filler Card\" x 3
turn p1 main1
priority p1

[actions]
p1 op DRAW p1 1

[expect]
count p1 hand 2
";
    let sc = gx_scenario::dsl::parse(text).expect("parses");
    let mut engine = CoreEngine::new();
    assert_eq!(
        run::run(&sc, &pin, &mut engine),
        Outcome::Pass,
        "the fixture runs to completion"
    );
    assert_eq!(
        engine.views_off_rebuild(),
        Some(Ok(())),
        "a clean run's views equal a rebuild"
    );
}
