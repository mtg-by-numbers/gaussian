//! `activate @h ability N` runs ability N of the permanent, or the run fails:
//! the runner never stands another ability in for the one asked (CR 602.2,
//! 605.1a). The scenarios here use real cards by Oracle id, so they need
//! the card data (`tools/cards/fetch.sh`). They are not corpus files: the
//! wrong engines of the corpus live in the card table's own path, which a real
//! card does not take, so none would fail them.

gx_alloc::install!();

use gx_scenario::dsl;
use gx_scenario::ledger;
use gx_scenario::run::{self, CoreEngine, Outcome};

/// A creature with a mana ability of five colours (abilities 0 to 4) and a `{2}` ability (5).
const CREATURE: &str = "\
scenario t
cites 602.2
source cr-rule 602.2
seats 4
format commander
def \"Stand-in Frog\" oracle 5b865275-4114-44d0-9832-ae5d3b4efba4

[setup]
card p1 battlefield \"Stand-in Frog\" as @frog
mana p1 {C}{C}
card p1 library \"Filler Card\" x 5
card p2 library \"Filler Card\" x 5
card p3 library \"Filler Card\" x 5
card p4 library \"Filler Card\" x 5
turn p1 main1
priority p1

[actions]
p1 activate @frog ability 5

[expect]
pool p1 0
untapped @frog
not-keyword @frog reach

[actions]
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
pool p1 0
untapped @frog
has-keyword @frog reach
";

/// An artifact with the same mana ability and a sacrifice ability that gains three life (5).
const EGG: &str = "\
scenario t
cites 602.2
source cr-rule 602.2
seats 4
format commander
def \"Stand-in Egg\" oracle 25977c02-e2d4-4afd-b12d-37ce4d58f453

[setup]
card p1 battlefield \"Stand-in Egg\" as @egg
mana p1 {C}{C}
card p1 library \"Filler Card\" x 5
card p2 library \"Filler Card\" x 5
card p3 library \"Filler Card\" x 5
card p4 library \"Filler Card\" x 5
turn p1 main1
priority p1

[actions]
p1 activate @egg ability 5

[expect]
zone @egg graveyard
life p1 40

[actions]
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
zone @egg graveyard
life p1 43
";

/// An artifact with one sacrifice ability that gains three life (0), no mana ability.
const BOWL: &str = "\
scenario t
cites 602.2
source cr-rule 602.2
seats 4
format commander
def \"Stand-in Noodles\" oracle 2283e409-c6c7-4de9-899b-2b3caea5f35e

[setup]
card p1 battlefield \"Stand-in Noodles\" as @bowl
mana p1 {C}{C}
card p1 library \"Filler Card\" x 5
card p2 library \"Filler Card\" x 5
card p3 library \"Filler Card\" x 5
card p4 library \"Filler Card\" x 5
turn p1 main1
priority p1

[actions]
p1 activate @bowl ability 0

[expect]
zone @bowl graveyard
life p1 40

[actions]
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
zone @bowl graveyard
life p1 43
";

fn run_text(text: &str) -> Outcome {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let sc = dsl::parse(text).unwrap_or_else(|p| panic!("parse: {p:?}"));
    run::run(&sc, &inputs.pin, &mut CoreEngine::new())
}

#[test]
fn a_creatures_second_ability_runs_not_its_mana_ability() {
    let o = run_text(CREATURE);
    assert_eq!(o, Outcome::Pass, "{o:?}");
}

#[test]
fn an_artifacts_sacrifice_ability_runs_not_its_mana_ability() {
    let o = run_text(EGG);
    assert_eq!(o, Outcome::Pass, "{o:?}");
}

#[test]
fn an_artifacts_only_ability_runs() {
    let o = run_text(BOWL);
    assert_eq!(o, Outcome::Pass, "{o:?}");
}

/// An index the engine does not offer is refused, naming the ones it offers:
/// no other ability runs in its place (CR 602.2).
#[test]
fn an_index_not_offered_is_refused_naming_what_is_offered() {
    let o = run_text(&EGG.replace("ability 5", "ability 6"));
    let Outcome::Fail(ps) = o else { panic!("{o:?}") };
    let msg = format!("{ps:?}");
    assert!(msg.contains("offered mana (slot.ability): 0.0 0.1 0.2 0.3 0.4"), "{msg}");
    assert!(msg.contains("offered activate (slot.ability): 0.5"), "{msg}");
}
