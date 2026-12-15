//! Compiling `ActCond::CouldProduce` (CR 106.7, 602.5b) on a choice of mana
//! types: one mana ability per type, each with one
//! `gx_prog::spell_legs::COULD_PRODUCE` leg whose `n` is that type; a body
//! that is not one unrestricted mana of one fixed type keeps its refusal.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, ActCond, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::{CardType, Filter, Relation};
use gx_prog::spell_legs::COULD_PRODUCE;

fn card(effect: Effect) -> Card {
    Card {
        types: vec![CardType::Land],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits {
                cond: Some(ActCond::CouldProduce(Filter::AllOf(vec![
                    Filter::Type(CardType::Land),
                    Filter::Controller(Relation::Opponent),
                ]))),
                ..Limits::default()
            },
            body: Body {
                effects: vec![effect],
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

fn choice(colours: &[Mana]) -> Effect {
    Effect::AddManaChoice {
        colours: colours.to_vec(),
        amount: 1,
        identity: false,
    }
}

/// "Add one mana of any type an opponent's land could produce": five mana
/// abilities in W U B R G order, each with its own type in the leg, then the
/// twin for no type to produce (CR 106.7), which adds none.
#[test]
fn a_choice_of_types_splits_into_one_gated_ability_per_type() {
    let five = [Mana::W, Mana::U, Mana::B, Mana::R, Mana::G];
    let row = compile(&card(choice(&five)), &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 6);
    for (i, ab) in row.abilities.iter().take(5).enumerate() {
        assert!(ab.mana, "a mana ability");
        assert_eq!(ab.identity, 0, "no commander gate");
        let legs: Vec<_> = ab.legs.iter().filter(|l| l.kind == COULD_PRODUCE).collect();
        assert_eq!(legs.len(), 1, "one leg");
        assert_eq!(usize::from(legs[0].n), i, "the type the body adds");
        assert_ne!(legs[0].filter, gx_prog::filter::Filter::ANY);
    }
    none_twin(&row.abilities[5], 0b01_1111);
}

/// The twin for no type to produce (CR 106.7): a mana ability whose leg is
/// `COULD_NONE` over the types the split has, adding no mana.
fn none_twin(ab: &gx_compile::layout::AbilityRow, types: u16) {
    assert!(ab.mana, "a mana ability");
    let legs: Vec<_> = ab.legs.iter().filter(|l| l.kind == COULD_PRODUCE).collect();
    assert_eq!(legs.len(), 1, "one leg");
    assert_eq!(legs[0].n, gx_prog::spell_legs::COULD_NONE | types);
}

/// Colourless is the sixth type.
#[test]
fn colourless_is_the_sixth_type() {
    let all = [Mana::W, Mana::U, Mana::B, Mana::R, Mana::G, Mana::C];
    let row = compile(&card(choice(&all)), &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 7);
    let sixth = row.abilities.get(5).expect("six abilities");
    assert!(sixth.legs.iter().any(|l| l.kind == COULD_PRODUCE && l.n == 5));
    none_twin(&row.abilities[6], 0b11_1111);
}

/// A body that adds two units, or no one fixed type, keeps a refusal by name.
#[test]
fn another_body_is_refused() {
    for e in [
        Effect::AddMana(vec![(Mana::R, 2)]),
        Effect::AddMana(vec![(Mana::R, 1), (Mana::G, 1)]),
        Effect::AddMana(vec![(Mana::Chosen, 1)]),
    ] {
        let err = compile(&card(e), &Subtypes::default()).expect_err("refused");
        assert!(err.contains("could-produce"), "{err}");
    }
}
