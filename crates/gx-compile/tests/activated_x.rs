//! `{X}` in an activated ability's mana cost (CR 107.3a, 107.3k, 602.2b):
//! one `leg::X_MANA` counting the `{X}` symbols, which the `Activate` frame
//! announces before the total is locked. On main every such ability refused
//! `engine:activated X`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::spell::{GENERIC, leg};

fn with_x(x: u8, effects: Vec<Effect>) -> Card {
    let m = ManaCost {
        generic: 1,
        x,
        ..ManaCost::default()
    };
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Mana(m), CostPart::Tap],
            },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects,
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

fn gain_x() -> Vec<Effect> {
    vec![Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::X)]
}

/// `{X}{X}{1}, {T}: gain X life` compiles: the fixed part as pips, the two
/// `{X}` as one announced leg of 2.
#[test]
fn an_activated_x_compiles_to_an_announced_leg() {
    let row = compile(&with_x(2, gain_x()), &Subtypes::default()).expect("compiles");
    let ab = &row.abilities[0];
    assert_eq!(ab.cost[GENERIC], 1);
    let x: Vec<u16> = ab
        .legs
        .iter()
        .filter(|l| l.kind == leg::X_MANA)
        .map(|l| l.n)
        .collect();
    assert_eq!(x, vec![2]);
}

/// A mana ability announces nothing (CR 605.3b): its `{X}` still refuses.
#[test]
fn a_mana_ability_with_x_still_refuses() {
    let c = with_x(1, vec![Effect::AddMana(vec![(Mana::R, 1)])]);
    assert_eq!(
        compile(&c, &Subtypes::default()).unwrap_err(),
        "engine:activated X"
    );
}
