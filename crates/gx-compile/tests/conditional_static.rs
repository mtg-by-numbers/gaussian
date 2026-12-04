//! Each `StaticCond` variant compiles to its runtime condition code and its
//! argument (CR 110.5, 611.3a, 903.3, 119.1, 508.1c, 509.1b). The codes match
//! `gx_view::ce::part::static_cond`; this crate has no `gx-view` edge, so the
//! table is asserted here by value. Invented statics only (no card data).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::types;
use gx_compile::statics::{StaticRow, cond, row};
use gx_ir::change::{Amount, Change};
use gx_ir::filter::CardType;
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};

fn pump() -> Change {
    Change::Pump {
        power: Amount::Fixed(1),
        toughness: Amount::Fixed(1),
    }
}

fn rule(r: Rule) -> Change {
    Change::Rule(Box::new(r))
}

fn compile_one(s: StaticAbility) -> StaticRow {
    row(&s, &Subtypes::default(), &mut Vec::new()).expect("the static compiles")
}

/// CR 110.5: "as long as this is untapped" is code 4 with no argument.
#[test]
fn source_untapped_is_code_four() {
    let r = compile_one(StaticAbility {
        scope: Scope::This,
        changes: vec![pump()],
        cond: Some(StaticCond::SourceUntapped),
    });
    assert_eq!(r.cond, cond::SOURCE_UNTAPPED);
    assert_eq!(r.cond, 4);
    assert_eq!(r.arg, (0, 0));
}

/// CR 611.3a: "you control N or more creatures" carries the type mask and N.
#[test]
fn controls_at_least_is_code_five_with_type_mask_and_n() {
    let r = compile_one(StaticAbility {
        scope: Scope::This,
        changes: vec![pump()],
        cond: Some(StaticCond::ControlsAtLeast(CardType::Creature, 3)),
    });
    assert_eq!(r.cond, cond::CONTROLS_AT_LEAST);
    assert_eq!(r.cond, 5);
    assert_eq!(r.arg, (types::CREATURE, 3));
}

/// CR 903.3: "as long as you control a commander you own" is code 6.
#[test]
fn controls_commander_is_code_six() {
    let r = compile_one(StaticAbility {
        scope: Scope::This,
        changes: vec![pump()],
        cond: Some(StaticCond::ControlsCommander),
    });
    assert_eq!(r.cond, cond::CONTROLS_COMMANDER);
    assert_eq!(r.cond, 6);
    assert_eq!(r.arg, (0, 0));
}

/// CR 119.1: "as long as you have at least N life" carries N.
#[test]
fn life_at_least_is_code_seven_with_n() {
    let r = compile_one(StaticAbility {
        scope: Scope::This,
        changes: vec![pump()],
        cond: Some(StaticCond::LifeAtLeast(25)),
    });
    assert_eq!(r.cond, cond::LIFE_AT_LEAST);
    assert_eq!(r.cond, 7);
    assert_eq!(r.arg, (0, 25));
}

/// CR 508.1c, 509.1b: the "unless" is code 8 with N, and its own attack and
/// block restrictions still compile as rule parts.
#[test]
fn unless_other_power_is_code_eight_with_n() {
    let r = compile_one(StaticAbility {
        scope: Scope::This,
        changes: vec![rule(Rule::CantAttack), rule(Rule::CantBlock)],
        cond: Some(StaticCond::NoOtherPower(4)),
    });
    assert_eq!(r.cond, cond::UNLESS_OTHER_POWER);
    assert_eq!(r.cond, 8);
    assert_eq!(r.arg, (0, 4));
    assert_eq!(r.parts.len(), 2);
}

/// CR 611.3a, 119.1, 103.4: "at least N more life than your starting life
/// total" is code 9 with N, and the two tables agree on that number by
/// construction (`gx-bench::real::statics` asserts the codes it knows).
#[test]
fn life_over_start_is_code_nine_with_n() {
    let r = compile_one(StaticAbility {
        scope: Scope::This,
        changes: vec![pump()],
        cond: Some(StaticCond::LifeOverStart(7)),
    });
    assert_eq!(r.cond, cond::LIFE_OVER_START);
    assert_eq!(r.cond, 9);
    assert_eq!(r.arg, (0, 7));
    assert_eq!(r.parts.len(), 1);
}

/// CR 102.1, 500.1, 611.3a: "during your turn" is code 11, no argument.
#[test]
fn during_your_turn_is_code_eleven() {
    let r = compile_one(StaticAbility {
        scope: Scope::This,
        changes: vec![pump()],
        cond: Some(StaticCond::DuringYourTurn),
    });
    assert_eq!(r.cond, cond::DURING_YOUR_TURN);
    assert_eq!(r.cond, 11);
    assert_eq!(r.arg, (0, 0));
    assert_eq!(r.parts.len(), 1);
}
