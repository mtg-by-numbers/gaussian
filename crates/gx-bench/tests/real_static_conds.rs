// card-data: none (invented rows only; no card release)
//! The real-card program serves compiled static conditions (D-M2, CR 110.5,
//! 611.3a, 903.3, 119.1, 508.1c): `Program::has_statics`,
//! `Program::has_static_conds`, `static_cond`, `static_cond_arg`,
//! `has_dynamic_static_conds` and `has_unless_rules` are facts of the
//! compiled table, so a program whose cards carry none pays nothing.
//! Invented rows only: no card release.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_front::ir::ability::Ability;
use gx_front::ir::card::Card;
use gx_front::ir::change::{Amount, Change};
use gx_front::ir::filter::CardType;
use gx_front::ir::rule::Rule;
use gx_front::ir::statics::{Scope, StaticAbility, StaticCond};
use gx_front::lower::Lowered;
use gx_view::ce::part::{Program, static_cond};

fn pump() -> Change {
    Change::Pump {
        power: Amount::Fixed(1),
        toughness: Amount::Fixed(1),
    }
}

/// A card whose one static is `changes` under `cond`.
fn card(changes: Vec<Change>, cond: Option<StaticCond>) -> Lowered {
    Lowered {
        card: Card {
            types: vec![CardType::Creature],
            pt: Some((1, 1)),
            abilities: vec![Ability::Static(StaticAbility {
                scope: Scope::This,
                changes,
                cond,
            })],
            ..Card::default()
        },
        ..Lowered::default()
    }
}

fn book(cards: &[Lowered]) -> RealBook {
    let refs: Vec<&Lowered> = cards.iter().collect();
    RealBook::of(&refs).expect("the invented cards compile")
}

/// A card with no ability at all: the flag's negative case.
fn plain() -> Lowered {
    Lowered {
        card: Card {
            types: vec![CardType::Creature],
            pt: Some((1, 1)),
            ..Card::default()
        },
        ..Lowered::default()
    }
}

/// #360: `Program::has_statics` is the program's flag, not a per-card
/// answer: a book whose cards have no static says false (so `ce` never asks
/// `statics` per slot, CR 604.5, 604.6), and one card with a static says
/// true for the whole program.
#[test]
fn has_statics_is_the_programs_flag() {
    let cards = [plain(), plain()];
    let b = book(&cards);
    assert!(!b.has_statics(), "no card has a static ability");
    assert!(b.statics(1, 0).is_empty());
    assert!(b.statics(2, 0).is_empty());

    let cards = [plain(), card(vec![pump()], None)];
    let b = book(&cards);
    assert!(b.has_statics(), "the second card has a static ability");
    assert!(b.statics(1, 0).is_empty());
    assert_eq!(b.statics(2, 0).len(), 1);
}

/// CR 110.5: a card whose static applies only while its source is untapped
/// answers code 4, and its program says it has a dynamic condition.
#[test]
fn source_untapped_is_served() {
    let cards = [card(vec![pump()], Some(StaticCond::SourceUntapped))];
    let b = book(&cards);
    assert!(b.has_static_conds());
    assert!(b.has_dynamic_static_conds());
    assert!(!b.has_unless_rules());
    assert_eq!(b.static_cond(1, 0, 0), static_cond::SOURCE_UNTAPPED);
    assert_eq!(b.static_cond(1, 0, 0), 4);
    assert_eq!(b.static_cond_arg(1, 0, 0), (0, 0));
}

/// A program of unconditional cards answers none of the condition facts, so
/// the layer walk and combat read nothing more.
#[test]
fn unconditional_cards_pay_nothing() {
    let cards = [card(vec![pump()], None), card(vec![pump()], None)];
    let b = book(&cards);
    assert!(!b.has_static_conds());
    assert!(!b.has_dynamic_static_conds());
    assert!(!b.has_unless_rules());
    assert_eq!(b.static_cond(1, 0, 0), static_cond::NONE);
    assert_eq!(b.static_cond_arg(2, 0, 0), (0, 0));
}

/// CR 611.3a: the count condition carries its type mask and N to the layer
/// walk.
#[test]
fn controls_at_least_arg_is_served() {
    let cards = [card(
        vec![pump()],
        Some(StaticCond::ControlsAtLeast(CardType::Artifact, 4)),
    )];
    let b = book(&cards);
    assert!(b.has_static_conds());
    assert!(b.has_dynamic_static_conds());
    assert_eq!(b.static_cond(1, 0, 0), static_cond::CONTROLS_AT_LEAST);
    let (mask, n) = b.static_cond_arg(1, 0, 0);
    assert_ne!(mask, 0, "the card-type mask is the compiled one");
    assert_eq!(n, 4);
}

/// CR 508.1c, 509.1b: the "unless" restriction is not a layer condition, so
/// only combat reads it.
#[test]
fn unless_other_power_is_not_dynamic() {
    let cards = [card(
        vec![
            Change::Rule(Box::new(Rule::CantAttack)),
            Change::Rule(Box::new(Rule::CantBlock)),
        ],
        Some(StaticCond::NoOtherPower(4)),
    )];
    let b = book(&cards);
    assert!(b.has_static_conds());
    assert!(!b.has_dynamic_static_conds());
    assert!(b.has_unless_rules());
    assert_eq!(b.static_cond(1, 0, 0), static_cond::UNLESS_OTHER_POWER);
    assert_eq!(b.static_cond_arg(1, 0, 0), (0, 4));
}
