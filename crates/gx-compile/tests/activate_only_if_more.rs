//! Compiling the activation conditions `lanes::act_cond_more` lowers (CR
//! 602.5b) in `gx_compile::layout`: different names or colours
//! (`spell_legs::REQUIRES_POWERS` with `DIFF_NAMES` or `DIFF_COLOURS`), both
//! zones' count (`REQUIRES_YARD` with `YARD_AND_BOARD`), "fewer than" a
//! permanent or card count (`FEWER`, `CARDS_FEWER`), a life total
//! (`LIFE_ABOVE_START` with `LIFE_ABSOLUTE`) and two conditions (two legs).
//! Hand-built IR, no card data.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{AbilityRow, compile};
use gx_ir::ability::{Ability, ActCond, Limits};
use gx_ir::arith::DistinctProp;
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value;
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs;

fn activated(cond: ActCond) -> Ability {
    Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Mana(ManaCost { generic: 1, ..ManaCost::default() })],
        },
        limits: Limits { cond: Some(cond), ..Limits::default() },
        body: Body {
            effects: vec![Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1))],
            ..Default::default()
        },
    }
}

fn legs(cond: ActCond) -> Result<Vec<Leg>, String> {
    let card = Card { types: vec![CardType::Artifact], abilities: vec![activated(cond)], ..Card::default() };
    let mut row = compile(&card, &Subtypes::default())?;
    assert_eq!(row.abilities.len(), 1);
    let ab: AbilityRow = row.abilities.remove(0);
    Ok(ab.legs)
}

fn one(cond: ActCond) -> Leg {
    let mut l = legs(cond).expect("compiles");
    assert_eq!(l.len(), 1, "one leg, the restriction");
    l.remove(0)
}

fn land() -> Filter {
    Filter::Type(CardType::Land)
}

#[test]
fn different_names_and_colours_compile_to_a_powers_leg_with_a_bit() {
    let names = one(ActCond::DifferentAmong { prop: DistinctProp::Names, n: 7, filter: land() });
    assert_eq!((names.kind, names.n), (spell_legs::REQUIRES_POWERS, spell_legs::DIFF_NAMES | 7));
    let colours = one(ActCond::DifferentAmong { prop: DistinctProp::Colours, n: 5, filter: Filter::Any });
    assert_eq!((colours.kind, colours.n), (spell_legs::REQUIRES_POWERS, spell_legs::DIFF_COLOURS | 5));
    let powers = legs(ActCond::DifferentAmong { prop: DistinctProp::Powers, n: 3, filter: land() });
    assert_eq!(powers.err().as_deref(), Some("engine:activation different values"));
}

#[test]
fn both_zones_compile_to_a_graveyard_leg_with_a_bit() {
    let l = one(ActCond::YardAndBoard { n: 3, filter: Filter::Subtype("Goat".into()) });
    assert_eq!((l.kind, l.n), (spell_legs::REQUIRES_YARD, spell_legs::YARD_AND_BOARD | 3));
    assert_ne!(l.filter, ProgFilter::ANY, "the subtype is tested");
}

#[test]
fn fewer_than_a_count_sets_its_bit() {
    let none = one(ActCond::Not(Box::new(ActCond::Controls { n: 1, filter: Filter::Type(CardType::Creature) })));
    assert_eq!((none.kind, none.n), (leg::REQUIRES_CONTROL, spell_legs::FEWER | 1));
    let hand = one(ActCond::Not(Box::new(ActCond::CardsIn { zone: Zone::Hand, n: 2, exact: false })));
    assert_eq!(hand.n, leg::CARDS_IN | leg::IN_HAND | spell_legs::CARDS_FEWER | 2);
    let gate = legs(ActCond::Not(Box::new(ActCond::CitysBlessing)));
    assert_eq!(gate.err().as_deref(), Some("engine:activation negated condition"));
}

#[test]
fn a_life_total_sets_the_absolute_bit() {
    let l = one(ActCond::LifeAtLeast(111));
    assert_eq!(l.n, leg::LIFE_ABOVE_START | spell_legs::LIFE_ABSOLUTE | 111);
    assert_eq!(legs(ActCond::LifeAtLeast(300)).err().as_deref(), Some("compile:activation mode"));
}

#[test]
fn two_conditions_compile_to_two_legs() {
    let l = legs(ActCond::AllOf(vec![ActCond::YourTurn, ActCond::CardsIn { zone: Zone::Graveyard, n: 2, exact: false }]))
        .expect("compiles");
    assert_eq!(l.iter().map(|l| l.n).collect::<Vec<_>>(), vec![leg::YOUR_TURN, leg::CARDS_IN | 2]);
    let nested = legs(ActCond::AllOf(vec![ActCond::YourTurn, ActCond::AllOf(vec![ActCond::YourTurn])]));
    assert_eq!(nested.err().as_deref(), Some("compile:activation mode"));
}

/// A count leg now reads a permanent's counters and attachments (CR 700.9):
/// "a modified creature" compiles.
#[test]
fn a_modified_count_compiles() {
    let l = one(ActCond::Controls { n: 1, filter: Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::Modified]) });
    assert_eq!((l.kind, l.n), (leg::REQUIRES_CONTROL, 1));
}
