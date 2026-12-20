//! Compiling the last activation conditions `lanes::act_cond_more` lowers
//! (CR 602.5b) in `gx_compile::layout`: the cards in exile the activator owns
//! (`leg::CARDS_IN` with `spell_legs::IN_EXILE`), a test of the source's host
//! (`leg::SOURCE_MATCHES` with `spell_legs::HOST_MATCHES`), an opponent with
//! more permanents than the activator (`spell_legs::REQUIRES_OPPONENT` with
//! `OPP_MORE`) and a per-turn maximum that is a count (`spell_legs::MAX_PER_TURN`
//! with `MAX_PER_COUNT`). Hand-built IR, no card data.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{AbilityRow, compile};
use gx_ir::ability::{Ability, ActCond, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Colour, Filter, PlayerRef, PlayerSet};
use gx_ir::flow::{Cond, Measure};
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

#[test]
fn owning_cards_in_exile_is_a_card_count_with_a_bit() {
    let l = one(ActCond::ExileOwned(2));
    assert_eq!((l.kind, l.n), (leg::REQUIRES_CONTROL, leg::CARDS_IN | spell_legs::IN_EXILE | 2));
    assert_eq!(l.filter, ProgFilter::ANY);
    assert_eq!(legs(ActCond::ExileOwned(0)).err().as_deref(), Some("compile:activation mode"));
}

#[test]
fn a_host_test_is_a_source_test_with_a_bit() {
    let white = ActCond::HostMatches(Filter::Colour(Colour::W));
    let l = one(white.clone());
    assert_eq!((l.kind, l.n), (leg::REQUIRES_CONTROL, leg::SOURCE_MATCHES | spell_legs::HOST_MATCHES));
    assert_ne!(l.filter, ProgFilter::ANY, "the colour is tested");
    let both = legs(ActCond::AllOf(vec![ActCond::HostUntapped, white])).expect("compiles");
    assert_eq!(
        both.iter().map(|l| l.n).collect::<Vec<_>>(),
        vec![leg::SOURCE_MATCHES | leg::HOST_UNTAPPED, leg::SOURCE_MATCHES | spell_legs::HOST_MATCHES]
    );
}

#[test]
fn an_opponent_with_more_is_an_opponent_count_with_a_bit() {
    let land = Filter::Type(CardType::Land);
    let l = one(ActCond::Opponent(Cond::OpponentHasMore(Measure::Count(land.clone()))));
    assert_eq!((l.kind, l.n), (spell_legs::REQUIRES_OPPONENT, spell_legs::OPP_MORE));
    let count = one(ActCond::Controls { n: 1, filter: land });
    assert_eq!(l.filter, count.filter, "each side counted as the count leg counts");
    let life = legs(ActCond::Opponent(Cond::OpponentHasMore(Measure::Life)));
    assert_eq!(life.err().as_deref(), Some("engine:activation opponent condition"));
}

#[test]
fn a_counted_maximum_is_a_max_per_turn_leg_with_a_bit() {
    let l = one(ActCond::MaxPerTurnCount(Filter::Subtype("Swamp".into())));
    assert_eq!((l.kind, l.n), (spell_legs::MAX_PER_TURN, spell_legs::MAX_PER_COUNT));
    assert_ne!(l.filter, ProgFilter::ANY, "the subtype is tested");
    let fixed = one(ActCond::MaxPerTurn(3));
    assert_eq!((fixed.kind, fixed.n), (spell_legs::MAX_PER_TURN, 3));
}
