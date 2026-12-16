//! "Pay half your life, rounded up" as a cost (`spell_legs::LIFE_HALF`, CR
//! 119.4, 107.1a, 118.3), in an activated ability and in a resolving payment;
//! other computed life amounts stay refused `engine:cost life activation` in an
//! activation and, in a resolving payment, are the amount read as it is paid
//! (`spell_legs::LIFE_VALUE`, CR 118.12, 608.2c); a counter put on the source
//! in a resolving payment is the activation's leg (CR 118.3, 122.6).
//! Hand-built IR only.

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
    }
}

/// CR 118.12, 608.2c, 119.4: "pay life equal to its power" in a resolving
/// payment reads the amount into a register and pays it as one `LIFE_VALUE`
/// leg, both ops scaled by that register; the fixed and half legs are not it.
#[test]
fn a_value_of_life_is_read_as_the_payment_is_made() {
    use gx_ir::filter::ObjRef;
    let power = Value::Expr(Box::new(Expr::Of(
        gx_ir::filter::Prop::Power,
        ObjRef::Source,
    )));
    let w = paid(CostPart::PayLife(power)).expect("compiles");
    assert_eq!(w.first(), Some(&1), "{w:?}");
    assert_eq!(
        w.get(3),
        Some(&(u32::from(spell_legs::LIFE_VALUE) | 1 << 16)),
        "{w:?}"
    );
    // Life divided by three is a computed amount too.
    let w = paid(life_over(3, Round::Up)).expect("compiles");
    assert_eq!(w.get(3), Some(&(u32::from(spell_legs::LIFE_VALUE) | 1 << 16)));
}

/// The announced X is a pick, not a read; an activation never reads a value.
#[test]
fn a_value_of_life_stays_refused_where_it_is_not_read() {
    assert_eq!(
        paid(CostPart::PayLife(Value::X)),
        Err("engine:cost life payment".to_owned())
    );
    assert_eq!(
        activated(life_over(3, Round::Up)),
        Err("engine:cost life activation".to_owned())
    );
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

/// CR 118.12, 608.2c, 119.4: "unless its controller pays life equal to its
/// toughness": the amount goes into one register and the payer's seat into the
/// next, both ops carry the payer and scale bits with the first's number.
#[test]
fn a_value_of_life_paid_by_another_player_names_amount_and_payer() {
    use gx_compile::routine::pay::{PAY_PAYER, PAY_PHASE, PAY_SCALE, PAYER_SHIFT};
    use gx_ir::filter::{ObjRef, Prop};
    use gx_prog::op::{Arg, Instr, Opcode};
    let toughness = Value::Expr(Box::new(Expr::Of(Prop::Toughness, ObjRef::Target(0))));
    let by = |amount| {
        Effect::PayBy(Box::new(gx_ir::pay::PayBy {
        payer: PlayerRef::ControllerOf(ObjRef::Target(0)),
        pay: Pay {
            cost: Cost {
                parts: vec![CostPart::PayLife(amount)],
            },
        },
        must: false,
    })) };
    let body = Body {
        targets: Vec::new(),
        effects: vec![by(toughness)],
        ..Default::default()
    };
    let c = routine::compile(&body, &Subtypes::default()).expect("compiles");
    let pays: Vec<_> = c
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("a valid op"))
        .filter(|i| i.op == Opcode::PayCost)
        .map(|i| match i.args[1] {
            Arg::Imm(ix) => ix,
            _ => panic!("{i:?}"),
        })
        .collect();
    assert_eq!(pays.len(), 2, "{pays:?}");
    for (ix, phase) in pays.iter().zip([0, PAY_PHASE]) {
        assert_eq!(ix & 0xff, PAY_PAYER | phase, "{pays:?}");
        assert_eq!(ix & PAY_SCALE, PAY_SCALE, "{pays:?}");
        assert_eq!((ix >> PAYER_SHIFT) & 7, pays[0] >> PAYER_SHIFT & 7);
    }
    // Another amount shape is refused as for the controller.
    let body = Body {
        effects: vec![by(Value::X)],
        ..Default::default()
    };
    assert_eq!(
        routine::compile(&body, &Subtypes::default()).map(|c| c.words),
        Err("engine:cost life payment".to_owned())
    );
}
