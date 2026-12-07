//! "Pay half your life, rounded up" as a cost (`spell_legs::LIFE_HALF`, CR
//! 119.4, 107.1a, 118.3), in an activated ability and in a resolving payment;
//! other computed life amounts stay refused `engine:cost life`, and a counter
//! put on the source in a resolving payment is the activation's leg (CR 118.3,
//! 122.6). Hand-built IR only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_compile::routine;
use gx_ir::ability::{Ability, Limits};
use gx_ir::arith::{Expr, Round};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::pay::Pay;
use gx_ir::value::Value;
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs;

/// Life divided by `d`, rounded as stated.
fn life_over(d: i32, r: Round) -> CostPart {
    CostPart::PayLife(Value::Expr(Box::new(Expr::Div(
        Value::Expr(Box::new(Expr::Life(PlayerRef::You))),
        Value::Fixed(d),
        r,
    ))))
}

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

fn activated(part: CostPart) -> Result<Vec<Leg>, String> {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost { parts: vec![part] },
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
    compile(&card, &Subtypes::default()).map(|row| row.abilities[0].legs.clone())
}

fn paid(part: CostPart) -> Result<Vec<u32>, String> {
    let body = Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Pay(Box::new(Pay {
                cost: Cost { parts: vec![part] },
            })),
            Effect::If {
                cond: Cond::Paid(0),
                then: draw_one().effects,
                otherwise: Vec::new(),
            },
        ],
        ..Default::default()
    };
    routine::compile(&body, &Subtypes::default()).map(|c| c.words)
}

/// CR 119.4, 107.1a: half your life rounded up is the one `LIFE_HALF` leg.
#[test]
fn half_life_is_one_leg_in_an_activation() {
    assert_eq!(
        activated(life_over(2, Round::Up)),
        Ok(vec![Leg {
            kind: spell_legs::LIFE_HALF,
            n: 0,
            filter: ProgFilter::ANY,
        }])
    );
}

/// CR 119.4: a resolving payment carries the same leg in its entry.
#[test]
fn half_life_is_one_leg_in_a_payment() {
    let w = paid(life_over(2, Round::Up)).expect("compiles");
    assert_eq!(w.first(), Some(&1), "{w:?}");
    assert_eq!(w.get(3), Some(&u32::from(spell_legs::LIFE_HALF)), "{w:?}");
}

/// Rounding down, or a third, is a different amount: refused by name.
#[test]
fn other_fractions_of_life_stay_refused() {
    for (d, r) in [(2, Round::Down), (3, Round::Up)] {
        assert_eq!(
            activated(life_over(d, r)),
            Err("engine:cost life activation".to_owned())
        );
        assert_eq!(
            paid(life_over(d, r)),
            Err("engine:cost life payment".to_owned())
        );
    }
}

/// CR 118.3, 122.6: "put a charge counter on this" is a payment's
/// `ADD_COUNTERS_SELF` leg, as an activation's.
#[test]
fn a_counter_on_the_source_is_a_payment_leg() {
    let part = CostPart::PutCountersOnSource {
        kind: Counter::Charge,
        count: 2,
    };
    let want = activated(part.clone()).expect("activation")[0];
    assert_eq!(want.kind, leg::ADD_COUNTERS_SELF);
    let w = paid(part).expect("compiles");
    assert_eq!(
        w.get(3),
        Some(&(u32::from(want.kind) | u32::from(want.n) << 16))
    );
}
