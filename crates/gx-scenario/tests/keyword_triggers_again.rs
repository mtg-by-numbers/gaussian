//! CR 603.2d for the triggers the engine makes itself: an ability that makes a
//! permanent's abilities trigger an additional time counts exalted, flanking,
//! ward, decayed and a door's unlock trigger as it counts a printed trigger.
//! One board per keyword, with and without the extra-trigger permanent. Enlist
//! has its own board in `gx-core`'s `combat_enlist` test.

gx_alloc::install!();

use gx_scenario::dsl;
use gx_scenario::ledger;
use gx_scenario::run::engine::Mutation;
use gx_scenario::run::{self, CoreEngine, Outcome};

/// One keyword's board.
struct Row {
    /// What triggers.
    name: &'static str,
    /// The type of the permanent it is an ability of.
    of: &'static str,
    /// The card definitions beside the extra-trigger permanent.
    defs: &'static str,
    /// The setup lines beside it.
    setup: &'static str,
    /// The actions up to the trigger.
    actions: &'static str,
}

/// The seat that controls every ability tested is p1.
const ROWS: [Row; 5] = [
    Row {
        name: "exalted",
        of: "creature",
        defs: "def \"Lone Squire\" creature 1/1 keywords exalted",
        setup: "card p1 battlefield \"Lone Squire\" as @a\nturn p1 begin-combat",
        actions: "p1 pass\np2 pass\np1 attack @a p2",
    },
    Row {
        name: "flanking",
        of: "creature",
        defs: "def \"Mounted Lancer\" creature 2/2 keywords flanking\ndef \"Foot Sentry\" creature 3/3",
        setup: "card p1 battlefield \"Mounted Lancer\" as @a\ncard p2 battlefield \"Foot Sentry\" as @b\nturn p1 begin-combat",
        actions: "p1 pass\np2 pass\np1 attack @a p2\np1 pass\np2 pass\np2 block @b @a",
    },
    Row {
        name: "ward",
        of: "creature",
        defs: "def \"Aegis Warden\" creature 2/2 ward {2}\ndef \"Shatter Bolt\" instant cost {0} target creature does \"DESTROY r0; RET\"",
        setup: "card p1 battlefield \"Aegis Warden\" as @a\ncard p2 hand \"Shatter Bolt\" as @b\nturn p2 main1\npriority p2",
        actions: "p2 cast @b target @a",
    },
    Row {
        name: "decayed",
        of: "creature",
        defs: "def \"Rotted Hand\" creature 2/2 keywords decayed",
        setup: "card p1 battlefield \"Rotted Hand\" as @a\nturn p1 begin-combat",
        actions: "p1 pass\np2 pass\np1 attack @a p2",
    },
    Row {
        name: "door",
        of: "enchantment",
        defs: "def \"Gate Hall\" enchantment cost {R}{U}{U} half \"Gate Left\" half \"Gate Right\" layout room\ndef \"Gate Left\" enchantment cost {R} triggered unlocks \"GAIN_LIFE ctx.controller, #1; RET\"\ndef \"Gate Right\" enchantment cost {U}{U}",
        setup: "card p1 hand \"Gate Hall\" as @a\nmana p1 {R}\nturn p1 main1\npriority p1",
        actions: "p1 cast @a face 1 as half\np1 pass\np2 pass",
    },
];

/// Runs `row`'s board, with the extra-trigger permanent when `again`, and asks
/// for `want` triggers.
fn board(row: &Row, again: bool, want: u32, m: Option<Mutation>) -> Outcome {
    let banner = if again {
        "card p1 battlefield \"Echo Banner\"\n"
    } else {
        ""
    };
    let text = format!(
        "scenario t\ncites 603.2d\nsource cr-rule 603.2d\nseats 2\nformat duel\n\
         def \"Echo Banner\" artifact triggers-again \"{} you-control\"\n{}\n\n[setup]\n{banner}\
         card p1 library \"Filler Card\" x 5\ncard p2 library \"Filler Card\" x 5\n{}\n\n\
         [actions]\n{}\n\n[expect]\nevents TriggerPend {want}\n{}",
        row.of,
        row.defs,
        row.setup,
        row.actions,
        // Two triggers of one seat are put on the stack in its order (CR 603.3b).
        if want == 2 {
            "decision p1 trigger-order\n"
        } else {
            ""
        },
    );
    let sc = dsl::parse(&text).unwrap_or_else(|e| panic!("{}: {e:?}", row.name));
    let root = ledger::root().expect("repo root");
    let pin = ledger::inputs(&root).expect("ledger inputs").pin;
    let mut eng = m.map_or_else(CoreEngine::new, CoreEngine::mutant);
    run::run(&sc, &pin, &mut eng)
}

/// CR 603.2d: once alone, twice with the permanent.
#[test]
fn each_keyword_trigger_happens_an_additional_time() {
    for row in &ROWS {
        for (again, want) in [(false, 1), (true, 2)] {
            let o = board(row, again, want, None);
            assert_eq!(o, Outcome::Pass, "{} again {again}", row.name);
        }
    }
}

/// The wrong engine that leaves these triggers at one fails every row.
#[test]
fn an_engine_that_counts_printed_triggers_only_fails_every_row() {
    let m = Mutation::scoped()
        .map(|(m, _, _)| m)
        .find(|m| format!("{m:?}") == "ExtraTriggersSkipKeywords")
        .expect("the mutant is registered");
    for row in &ROWS {
        let o = board(row, true, 2, Some(m));
        assert!(matches!(o, Outcome::Fail(_)), "{}: {o:?}", row.name);
        assert_eq!(board(row, true, 1, Some(m)), Outcome::Pass, "{}", row.name);
    }
}
