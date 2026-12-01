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

#[test]
fn loyalty_and_defense_defs_populate_program_entries() {
    use gx_view::sba_cand::counter as obj;
    let sc = crate::dsl::parse(
        "scenario t\ncites 306.5b 310.4b\nsource cr-rule 306.5b\nseats 2\n\
         def \"Ash Seer\" planeswalker cost {2} loyalty 4\n\
         def \"Frontier Hold\" battle cost {2} defense 5\n\
         def \"Hollow Seer\" planeswalker cost {1} loyalty 0\n\
         def \"Field Hound\" creature 2/2 cost {1}\n\
         [setup]\nturn p1 main1\n",
    )
    .expect("parses");
    let defs: Vec<&Def> = sc.defs.iter().map(|d| &d.item).collect();
    let mut p = ScenarioProgram::new(&defs, Mutation::None).expect("builds");
    for (card, row) in [(1, 0), (2, 1), (3, 2), (4, 3)] {
        p.bind(card, row).expect("binds");
    }
    assert!(p.has_entries());
    assert_eq!(p.entry(1, 0).counters[0], (obj::LOYALTY, 4));
    assert_eq!(p.entry(2, 0).counters[0], (obj::DEFENSE, 5));
    assert_eq!(p.entry(3, 0), Entry::NONE);
    assert_eq!(p.entry(4, 0), Entry::NONE);
}

#[test]
fn omitted_cost_sets_no_cost_unlike_zero() {
    let sc = crate::dsl::parse(
        "scenario t\ncites 118.6\nsource cr-rule 118.6\nseats 2\n\
         def \"Costless Jab\" instant\n\
         def \"Free Jab\" instant cost {0}\n\
         def \"Paid Jab\" instant cost {1}\n\
         [setup]\nturn p1 main1\n",
    )
    .expect("parses");
    let defs: Vec<&Def> = sc.defs.iter().map(|d| &d.item).collect();
    let mut p = ScenarioProgram::new(&defs, Mutation::None).expect("builds");
    for (card, row) in [(1, 0), (2, 1), (3, 2)] {
        p.bind(card, row).expect("binds");
    }
    assert!(p.face(1, 0).no_cost);
    assert!(!p.face(2, 0).no_cost);
    assert!(!p.face(3, 0).no_cost);
}
