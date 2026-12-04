//! The real-card program serves compiled replacement and prevention
//! definitions (D-M2, CR 614.1, 614.1a, 615.1): `Program::has_repl_defs` and
//! `Program::repl_defs` are facts of the compiled table, so a program whose
//! cards carry none pays nothing. Invented rows prove the serving without a
//! card release; with the release, the cards whose Oracle text has the two
//! M1 shapes lower and compile. Prints counts only, never a name.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_front::ir::ability::{Ability, Repl};
use gx_front::ir::card::Card;
use gx_front::ir::filter::CardType;
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::EventKind;
use gx_view::ce::part::Program;
use gx_view::repl_index::{ReplDef, class, filter, flags, qual, routine};

fn card(r: Repl) -> Lowered {
    Lowered {
        card: Card {
            types: vec![CardType::Creature],
            pt: Some((2, 2)),
            abilities: vec![Ability::Replacement(r)],
            ..Card::default()
        },
        ..Lowered::default()
    }
}

fn book(cards: &[Lowered]) -> RealBook {
    let refs: Vec<&Lowered> = cards.iter().collect();
    RealBook::of(&refs).expect("the invented cards compile")
}

/// CR 615.1, 510.2: a compiled prevention is served as the prevention row,
/// combat damage only, affected the source.
#[test]
fn prevent_combat_damage_to_self_is_served() {
    let b = book(&[card(Repl::PreventCombatDamageToSelf)]);
    assert!(b.has_repl_defs());
    assert_eq!(
        b.repl_defs(1, 0),
        &[ReplDef {
            kind: EventKind::DamageDealt,
            zq: 0,
            qualifier: qual::COMBAT,
            class: class::OTHER,
            flags: flags::PREVENTION,
            routine: routine::code(routine::PREVENT, routine::ALL),
            affected: filter::SELF,
            source: filter::ANY,
        }]
    );
}

/// CR 614.1a: a compiled gain-life amount is served as the modified-amount
/// row, affected the source's controller.
#[test]
fn gain_life_plus_is_served() {
    let b = book(&[card(Repl::GainLifePlus(2))]);
    assert!(b.has_repl_defs());
    assert_eq!(
        b.repl_defs(1, 0),
        &[ReplDef {
            kind: EventKind::GainLife,
            zq: 0,
            qualifier: qual::ANY,
            class: class::OTHER,
            flags: 0,
            routine: routine::code(routine::ADD, 2),
            affected: filter::YOU,
            source: filter::ANY,
        }]
    );
}

/// A program of cards with no definition answers none, so the index pays one
/// flag test per slot.
#[test]
fn a_program_without_definitions_pays_nothing() {
    let b = book(&[Lowered {
        card: Card {
            types: vec![CardType::Creature],
            pt: Some((1, 1)),
            ..Card::default()
        },
        ..Lowered::default()
    }]);
    assert!(!b.has_repl_defs());
    assert!(b.repl_defs(1, 0).is_empty());
    assert!(b.repl_defs(2, 0).is_empty());
}

/// The release's two shapes lower to the two variants and compile to rows.
/// Skips, saying so, when the card release is absent.
#[test]
fn the_release_shapes_lower_and_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("release shapes: SKIP: card release absent");
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached(&rel).expect("the faces decode");
    let st = gx_compile::filter::Subtypes::default();
    let (mut prevent, mut gain, mut cards) = (0, 0, 0);
    for l in &all {
        let mut any = false;
        for a in &l.card.abilities {
            match a {
                Ability::Replacement(Repl::PreventCombatDamageToSelf) => {
                    prevent += 1;
                    any = true;
                }
                Ability::Replacement(Repl::GainLifePlus(_)) => {
                    gain += 1;
                    any = true;
                }
                _ => {}
            }
        }
        if any {
            cards += 1;
            let row = gx_compile::layout::compile(&l.card, &st)
                .expect("a card with a replacement definition compiles");
            assert!(!row.repl.is_empty(), "the row carries the definition");
        }
    }
    assert!(prevent >= 1, "the release has the combat prevention shape");
    assert!(gain >= 1, "the release has the gain-life plus shape");
    println!("release shapes: cards={cards} prevention={prevent} gain={gain}");
}
