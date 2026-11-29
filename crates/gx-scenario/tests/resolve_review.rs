//! `CoreEngine` after REVIEW-main-f7b03ba F3 (05 "Resolve"; CR 107.3a,
//! 603.10a, D17): a compiled triggered ability's object keeps its
//! subject's LKI row where a spell keeps its X, so its routine must read
//! `ctx.x` as 0, never that row.

gx_alloc::install!();

use gx_scenario::dsl;
use gx_scenario::ledger::Pin;
use gx_scenario::run::{self, CoreEngine, Outcome};

/// F3: a dies trigger that gains `ctx.x` life gains nothing (a triggered
/// ability has no X announced, CR 107.3a). Failed before: it gained its
/// subject's LKI row number plus one.
#[test]
fn a_triggered_ability_reads_no_x() {
    let text = "scenario t\ncites 107.3a\nsource cr-rule 107.3a\nseats 2\ntag trigger\n\
        def \"Grave Bell\" creature 1/1 triggered dies another \"GAIN_LIFE ctx.controller, ctx.x; RET\"\n\
        def \"Marsh Vole\" creature 2/2\n\
        [setup]\ncard p1 battlefield \"Grave Bell\"\ncard p1 battlefield \"Marsh Vole\" as @vole\n\
        card p1 library \"Filler Card\" x 5\ncard p2 library \"Filler Card\" x 5\n\
        turn p1 main1\npriority p1\n\
        [actions]\np1 op DESTROY @vole\n[expect]\nevents TriggerPend 1\n\
        [actions]\np1 pass\np2 pass\n[expect]\ncount p1 stack 0\nlife p1 20\n";
    let sc = dsl::parse(text).unwrap_or_else(|p| panic!("parse: {p:?}"));
    let out = run::run(&sc, &Pin::parse("107.3a\n"), &mut CoreEngine::new());
    assert_eq!(out, Outcome::Pass);
}
