//! A later place of one word "target" of several places (`Filter::WordPlace`, CR 115.3;
//! #6522) compiles as "another target" does, and its "not that target" atom is marked
//! `atom::WORD_PLACE`, so a copy tells the word's places from a second word "another target"
//! (CR 707.10c). Invented cards only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_prog::filter::atom;
use gx_prog::spell::Target as ProgTarget;

fn creature(extra: Vec<Filter>) -> Target {
    let mut parts = vec![Filter::Type(CardType::Creature)];
    parts.extend(extra);
    Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::AllOf(parts),
        players: Players::All,
    }
}

fn word(k: u8) -> Filter {
    Filter::Not(Box::new(Filter::WordPlace(k)))
}

fn another(k: u8) -> Filter {
    Filter::Not(Box::new(Filter::SameObject(ObjRef::Target(k))))
}

/// A sorcery over `targets`: each target is destroyed, and the creatures other than the
/// targets read the word's places in a routine set too.
fn compiled(targets: Vec<Target>) -> layout::Row {
    let n = targets.len() as u8;
    let card = Card {
        lights: 0,
        stickers: None,
        types: vec![CardType::Sorcery],
        supertypes: Vec::new(),
        subtypes: Vec::new(),
        cost: Some(ManaCost {
            pips: [0, 0, 1, 0, 0, 0],
            generic: 1,
            ..ManaCost::default()
        }),
        pt: None,
        abilities: vec![Ability::Spell(Body {
            targets,
            effects: (0..n)
                .map(|k| Effect::Destroy(ObjSet::One(ObjRef::Target(k))))
                .collect(),
            ..Default::default()
        })],
        paragraphs: Vec::new(),
    };
    layout::compile(&card, &Subtypes::default()).expect("compiles")
}

/// The row with every `WORD_PLACE` flag cleared, as text.
fn plain(mut row: layout::Row) -> String {
    for t in &mut row.targets {
        for a in &mut t.filter.atoms {
            a.value &= !atom::WORD_PLACE;
        }
    }
    format!("{row:?}")
}

/// A bit for each earlier place `t`'s marked "not that target" atoms name.
fn marks(t: &ProgTarget) -> u8 {
    (t.filter.atoms.iter().take(usize::from(t.filter.atoms_n)))
        .filter(|a| a.kind == atom::TARGET_REF && a.value & atom::WORD_PLACE != 0)
        .fold(0, |m, a| m | 1 << (a.value & 7))
}

/// CR 115.3: "two target creatures" compiles as "target creature and another target
/// creature" does, but for the mark on the second place's atom.
#[test]
fn a_word_of_two_places_compiles_as_another_target_marked() {
    let one = compiled(vec![creature(vec![]), creature(vec![word(0)])]);
    let two = compiled(vec![creature(vec![]), creature(vec![another(0)])]);
    assert_eq!(one.targets.iter().map(marks).collect::<Vec<_>>(), [0, 1]);
    assert!(two.targets.iter().all(|t| marks(t) == 0));
    assert_eq!(plain(one), plain(two));
}

/// CR 115.3: the third place of "three target creatures" excludes both earlier places, and
/// is marked as the second is.
#[test]
fn a_word_of_three_places_marks_each_later_place() {
    let one = compiled(vec![
        creature(vec![]),
        creature(vec![word(0)]),
        creature(vec![word(0), word(1)]),
    ]);
    let two = compiled(vec![
        creature(vec![]),
        creature(vec![another(0)]),
        creature(vec![another(0), another(1)]),
    ]);
    assert_eq!(one.targets.iter().map(marks).collect::<Vec<_>>(), [0, 1, 3]);
    assert_eq!(plain(one), plain(two));
}

/// CR 115.3: "target creature and two other target creatures": the third place excludes the
/// first as "another target" and the second as its own word's place, so only that atom is
/// marked.
#[test]
fn a_place_marks_only_the_atoms_of_its_own_word() {
    let row = compiled(vec![
        creature(vec![]),
        creature(vec![another(0)]),
        creature(vec![another(0), word(1)]),
    ]);
    assert_eq!(row.targets.iter().map(marks).collect::<Vec<_>>(), [0, 0, 2]);
}
