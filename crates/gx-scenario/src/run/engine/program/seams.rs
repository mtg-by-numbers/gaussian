//! The lane-filled row fields (cr2-seams2): with no lane filling them the
//! program answers what `Program`'s defaults answer, and a filled row is
//! what `has_rules`, `cost_mods`, `casting`, `entry` and `Spell::additional`
//! read.

use super::*;
use gx_prog::spell::GENERIC;

fn table() -> (ScenarioProgram, u16) {
    let sc = crate::dsl::parse(
        "scenario t\ncites 118.8\nsource cr-rule 118.8\nseats 2\n\
         def \"Quiet Prayer\" instant cost {W}\n[setup]\nturn p1 main1\n",
    )
    .expect("parses");
    let defs: Vec<&Def> = sc.defs.iter().map(|d| &d.item).collect();
    let mut p = ScenarioProgram::new(&defs, Mutation::None).expect("builds");
    p.bind(7, 0).expect("binds");
    (p, 7)
}

#[test]
fn an_unfilled_table_answers_the_defaults() {
    let (p, card) = table();
    assert!(!p.has_rules() && !p.has_cost_mods() && !p.has_casting() && !p.has_entries());
    assert!(p.cost_mods(card, 0).is_empty() && p.casting(card, 0).is_empty());
    assert_eq!(p.entry(card, 0), Entry::NONE);
    assert_eq!(p.spell(card, 0).expect("a spell").additional, [0; 8]);
}

#[test]
fn a_filled_row_is_what_the_program_reads() {
    let (mut p, card) = table();
    let r = &mut p.rows[0];
    r.additional[GENERIC] = 1;
    r.cost_mods.push(CostMod::default());
    r.casting.push(Casting::default());
    r.entry.counters[0] = (3, 4);
    r.rules = true;
    p.facts();
    assert!(p.has_rules() && p.has_cost_mods() && p.has_casting() && p.has_entries());
    assert_eq!(p.cost_mods(card, 0).len(), 1);
    assert_eq!(p.casting(card, 0).len(), 1);
    assert_eq!(p.entry(card, 0).counters[0], (3, 4));
    assert_eq!(p.spell(card, 0).expect("a spell").additional[GENERIC], 1);
    // A card the table does not bind reads nothing.
    assert!(p.cost_mods(8, 0).is_empty());
    assert_eq!(p.entry(8, 0), Entry::NONE);
}
