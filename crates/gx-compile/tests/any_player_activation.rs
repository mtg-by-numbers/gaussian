//! Compiling "any player may activate this ability" (`Limits::any_player`,
//! CR 602.2): the row carries the bit, an ordinary ability does not, and a
//! mana ability that any player may activate refuses by name rather than
//! being offered to its controller alone.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::value::Value;

fn card(any_player: bool, effect: Effect, tap: bool) -> Card {
    let mut parts = vec![];
    if tap {
        parts.push(CostPart::Tap);
    }
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost { parts },
            limits: Limits {
                any_player,
                ..Limits::default()
            },
            body: Body {
                targets: Vec::new(),
                effects: vec![effect],
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

fn gain() -> Effect {
    Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1))
}

/// The bit reaches the ability's row; without it the row is the controller's.
#[test]
fn the_row_carries_the_bit() {
    let on = compile(&card(true, gain(), true), &Subtypes::default()).expect("compiles");
    assert!(on.abilities[0].any_player);
    let off = compile(&card(false, gain(), true), &Subtypes::default()).expect("compiles");
    assert!(!off.abilities[0].any_player);
}

/// A mana ability (CR 605.1a) that any player may activate refuses by name;
/// the same ability with no bit compiles.
#[test]
fn a_mana_ability_of_any_player_refuses() {
    let mana = || Effect::AddMana(vec![(gx_ir::effect::Mana::R, 1)]);
    assert!(compile(&card(false, mana(), true), &Subtypes::default()).is_ok());
    assert_eq!(
        compile(&card(true, mana(), true), &Subtypes::default()).err(),
        Some("engine:any-player mana ability".to_owned())
    );
}
