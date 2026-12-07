//! The identity life cost as an engine leg (`leg::LIFE_IDENTITY`, CR 903.4,
//! 903.4f, 118.3): an activated ability whose cost pays life equal to the
//! colours in its controller's commanders' colour identity carries the one
//! leg the engine pays from the seat's identity, and the same number in a
//! routine is refused `compile:identity colours`, since the corpus names an
//! identity only as a life cost. Hand-built IR only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::spell::{Leg, leg};

/// The one leg the identity life cost compiles to.
const IDENTITY_LEG: Leg = Leg {
    kind: leg::LIFE_IDENTITY,
    n: 0,
    filter: ProgFilter::ANY,
};

/// The number of colours in a commander's colour identity, as an `Expr`.
fn identity_colours() -> Value {
    Value::Expr(Box::new(Expr::IdentityColours(PlayerRef::You)))
}

/// "Draw a card", the body of the invented activated ability.
fn draw_one() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::Draw(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        ..Default::default()
    }
}

/// The cost of "{3}, {T}, pay life equal to the number of colours in your
/// commanders' colour identity".
fn identity_life_cost() -> Cost {
    Cost {
        parts: vec![
            CostPart::Mana(ManaCost {
                generic: 3,
                ..ManaCost::default()
            }),
            CostPart::Tap,
            CostPart::PayLife(identity_colours()),
        ],
    }
}

/// CR 903.4, 903.4f, 118.3: the ability's row carries exactly the identity
/// leg, its `{3}` as pips and its `{T}` as the tap flag, no leg's number.
#[test]
fn the_identity_life_cost_is_one_leg() {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: identity_life_cost(),
            limits: Limits {
                any_player: false,
                sorcery: false,
                once_each_turn: false,
                cond: None,
                ..Limits::default()
            },
            body: draw_one(),
        }],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 1);
    let ab = &row.abilities[0];
    assert!(ab.tap);
    assert_eq!(ab.legs, vec![IDENTITY_LEG]);
}

/// CR 903.4f: the number is a cost's, never a routine's amount, so a spell
/// that gains life equal to it is refused.
#[test]
fn identity_colours_anywhere_else_is_refused() {
    let card = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: vec![Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                identity_colours(),
            )],
            ..Default::default()
        })],
        ..Card::default()
    };
    assert_eq!(
        compile(&card, &Subtypes::default()).err().as_deref(),
        Some("compile:identity colours")
    );
}
