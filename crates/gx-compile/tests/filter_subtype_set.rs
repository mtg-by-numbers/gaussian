//! A creature-type list compiles to one subtype-set atom (CR 205.3), and a
//! commander "you own and control" to one combined-patch clause (CR 108.3,
//! 109.4): the shapes that refused `compile:filter clauses`, `atoms` and
//! `patches` before.

gx_alloc::install!();

use gx_compile::filter::{self, Site, Subtypes};
use gx_ir::filter::{CardType, Filter, ObjRef, Relation};
use gx_prog::filter::{self as pf, Candidate, FilterCx, atom, cmp, patch, sig};

const NAMES: [&str; 18] = [
    "Elf", "Goblin", "Human", "Wizard", "Zombie", "Angel", "Bird", "Cat", "Dog", "Elk", "Fox",
    "Gnome", "Hydra", "Imp", "Jackal", "Kor", "Lizard", "Merfolk",
];

fn any_of(names: &[&str]) -> Filter {
    Filter::AnyOf(names.iter().map(|n| Filter::Subtype((*n).into())).collect())
}

fn cand(st: &Subtypes, names: &[&str]) -> Candidate {
    let mut c = Candidate {
        sig: (1u128 << (sig::TYPES + filter::type_bit(CardType::Creature))) | (1u128 << sig::CTL),
        ..Candidate::default()
    };
    for (cell, n) in c.subtypes.iter_mut().zip(names) {
        *cell = st.lookup(n);
    }
    c
}

#[test]
fn five_subtypes_with_controller_is_one_clause() {
    let st = Subtypes::default();
    let f = Filter::AllOf(vec![any_of(&NAMES[..5]), Filter::Controller(Relation::You)]);
    let c = filter::compile(&f, Site::Other, &st).expect("compiles");
    assert_eq!(c.n, 1);
    assert_eq!(c.atoms_n, 1);
    assert_eq!(c.atoms[0].kind, atom::SUBTYPE_IN);
    assert!(c.reads_subtypes());
    let cx = FilterCx::EMPTY;
    assert!(pf::test(&c, &cand(&st, &["Zombie"]), &cx));
    assert!(!pf::test(&c, &cand(&st, &["Angel"]), &cx));
}

#[test]
fn eighteen_subtypes_not_source() {
    let st = Subtypes::default();
    let f = Filter::AllOf(vec![
        any_of(&NAMES),
        Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
    ]);
    let c = filter::compile(&f, Site::Other, &st).expect("compiles");
    assert_eq!(c.n, 1);
    assert!(c.atoms_n <= 2);
    let cx = FilterCx::EMPTY;
    assert!(pf::test(&c, &cand(&st, &["Merfolk"]), &cx));
    assert!(!pf::test(&c, &cand(&st, &["Rogue"]), &cx));
}

#[test]
fn none_of_five_subtypes_with_creature() {
    let st = Subtypes::default();
    let f = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Not(Box::new(any_of(&NAMES[..5]))),
    ]);
    let c = filter::compile(&f, Site::Other, &st).expect("compiles");
    assert_eq!(c.n, 1);
    assert_eq!(c.atoms[0].kind, atom::SUBTYPE_IN);
    assert_eq!(c.atoms[0].cmp, cmp::NE);
    let cx = FilterCx::EMPTY;
    assert!(!pf::test(&c, &cand(&st, &["Goblin"]), &cx));
    assert!(pf::test(&c, &cand(&st, &["Angel"]), &cx));
}

#[test]
fn more_than_24_subtypes_refuses() {
    let st = Subtypes::default();
    let names: Vec<String> = (0..25).map(|i| format!("T{i}")).collect();
    let f = Filter::AnyOf(names.into_iter().map(Filter::Subtype).collect());
    assert_eq!(
        filter::compile(&f, Site::Other, &st).err().as_deref(),
        Some("compile:filter subtypes")
    );
}

#[test]
fn commander_you_own_and_control_is_one_clause() {
    let st = Subtypes::default();
    let f = Filter::AllOf(vec![
        Filter::Commander,
        Filter::Owner(Relation::You),
        Filter::Controller(Relation::You),
    ]);
    let c = filter::compile(&f, Site::Other, &st).expect("compiles");
    assert_eq!(c.n, 1);
    assert_eq!(c.clauses[0].patch, patch::CTRL_EQ_OWNER_EQ);
    let g = Filter::AllOf(vec![
        Filter::Owner(Relation::Opponent),
        Filter::Controller(Relation::You),
    ]);
    let c = filter::compile(&g, Site::Other, &st).expect("compiles");
    assert_eq!(c.clauses[0].patch, patch::CTRL_EQ_OWNER_NE);
}
