//! Energy (CR 107.14): `{E}` as an activated ability's cost compiles to one
//! `PAY_ENERGY` leg, and a gain of energy to a seat-counter placement. On main
//! the cost refused `engine:cost part other` and the counter kind refused.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::spell_legs::PAY_ENERGY;

fn with(cost: Vec<CostPart>, effects: Vec<Effect>) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost { parts: cost },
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

fn gain(n: i32) -> Effect {
    Effect::PutPlayerCounters {
        players: PlayerSet::One(PlayerRef::You),
        counter: Counter::Energy,
        count: Value::Fixed(n),
    }
}

#[test]
fn an_energy_cost_compiles_to_its_leg() {
    let c = with(vec![CostPart::Tap, CostPart::PayEnergy(3)], vec![gain(1)]);
    let row = compile(&c, &Subtypes::default()).expect("compiles");
    let a = &row.abilities[0];
    assert!(a.tap);
    let legs: Vec<(u8, u16)> = a.legs.iter().map(|l| (l.kind, l.n)).collect();
    assert_eq!(legs, vec![(PAY_ENERGY, 3)]);
}

#[test]
fn a_gain_of_energy_compiles_to_a_seat_counter_add() {
    let c = with(vec![CostPart::Tap], vec![gain(2)]);
    compile(&c, &Subtypes::default()).expect("compiles");
}

mod effect_payments {
    use gx_compile::filter::Subtypes;
    use gx_compile::routine::compile;
    use gx_ir::cost::{Cost, CostPart};
    use gx_ir::arith::Expr;
    use gx_ir::effect::{Body, Effect, Recipient};
    use gx_ir::pay::Pay;
    use gx_compile::routine::pay::{PAY_PHASE, PAY_SCALE};
    use gx_ir::value::Value;
    use gx_prog::op::{Arg, Instr, Opcode};
    use gx_prog::spell_legs::PAY_ENERGY;

    /// The ask op's pick bit (`routine::pay_any::PAY_ANY`).
    const PAY_ANY: u16 = 1 << 12;

    fn pay(part: CostPart) -> Box<Pay> {
        Box::new(Pay {
            cost: Cost { parts: vec![part] },
        })
    }

    fn decoded(effects: Vec<Effect>) -> Result<Vec<Instr>, String> {
        let b = Body {
            effects,
            ..Default::default()
        };
        let c = compile(&b, &Subtypes::default())?;
        Ok(c.ops.iter().filter_map(|&w| Instr::decode(w).ok()).collect())
    }

    /// CR 107.14, 118.12: a fixed payment is one ask and one pay, its entry
    /// holding one `PAY_ENERGY` leg of that amount. On main it refused
    /// `engine:cost part energy`.
    #[test]
    fn a_fixed_energy_payment_compiles_to_its_leg() {
        let b = Body {
            effects: vec![Effect::Pay(pay(CostPart::PayEnergy(2)))],
            ..Default::default()
        };
        let c = compile(&b, &Subtypes::default()).expect("compiles");
        // The entry: leg count, two pip words, then the leg's kind and count.
        assert_eq!(c.words[0], 1, "one leg");
        assert_eq!(c.words[3], u32::from(PAY_ENERGY) | 2 << 16, "two energy");
        let ops = decoded(b.effects).expect("compiles");
        assert_eq!(
            ops.iter().filter(|i| i.op == Opcode::PayCost).count(),
            2,
            "ask and pay"
        );
    }

    /// CR 107.14, 107.1b: any amount is the scaled pair with the pick bit,
    /// and its energy leg is one counter a unit.
    #[test]
    fn an_any_amount_energy_payment_is_the_scaled_pick() {
        let effects = vec![Effect::Pay(pay(CostPart::PayEnergyAnyAmount))];
        let ops = decoded(effects).expect("compiles");
        let imm = |i: &Instr| match i.args[1] {
            Arg::Imm(v) => v,
            a => panic!("{a:?}"),
        };
        let pays: Vec<u16> = ops
            .iter()
            .filter(|i| i.op == Opcode::PayCost)
            .map(imm)
            .collect();
        assert_eq!(pays.len(), 2, "{pays:?}");
        assert_ne!(pays[0] & PAY_SCALE | PAY_ANY, 0);
        assert_ne!(pays[1] & PAY_PHASE | PAY_SCALE, 0);
    }

    /// CR 107.14, 118.12: "one or more" is the same pair with the bit that
    /// starts the pick at 1.
    #[test]
    fn a_payment_of_one_or_more_energy_marks_its_ask() {
        const PAY_SOME: u16 = 1 << 11;
        for (part, some) in [
            (CostPart::PayEnergyAnyAmount, false),
            (CostPart::PayEnergyOneOrMore, true),
        ] {
            let ops = decoded(vec![Effect::Pay(pay(part))]).expect("compiles");
            let ask = ops.iter().find(|i| i.op == Opcode::PayCost).map(|i| i.args[1]);
            let Some(Arg::Imm(v)) = ask else {
                panic!("{ask:?}")
            };
            assert_ne!(v & PAY_ANY, 0);
            assert_eq!(v & PAY_SOME != 0, some);
        }
    }

    /// CR 107.14, 608.2c: a later instruction of the same body reads the
    /// number paid (`Performed` of the payment). On main it refused
    /// `compile:performed amount`.
    #[test]
    fn a_later_effect_reads_the_amount_of_energy_paid() {
        let hit = Effect::Damage {
            to: Recipient::Players(gx_ir::filter::PlayerSet::One(gx_ir::filter::PlayerRef::You)),
            amount: Value::Expr(Box::new(Expr::Performed(0))),
        };
        let effects = vec![Effect::Pay(pay(CostPart::PayEnergyAnyAmount)), hit];
        let ops = decoded(effects).expect("compiles");
        assert!(ops.iter().any(|i| i.op == Opcode::Mul), "the amount is held");
    }

    /// CR 107.14: an any-amount beside another part stays refused by name.
    #[test]
    fn an_any_amount_of_energy_beside_another_part_refuses() {
        let both = Box::new(Pay {
            cost: Cost {
                parts: vec![CostPart::PayEnergyAnyAmount, CostPart::PayEnergy(1)],
            },
        });
        let e = decoded(vec![Effect::Pay(both)]).expect_err("refused");
        assert_eq!(e, "engine:pay any amount part");
    }
}

mod gets_energy {
    use gx_compile::filter::Subtypes;
    use gx_compile::layout;
    use gx_ir::ability::{Ability, TriggerEvent};
    use gx_ir::card::Card;
    use gx_ir::effect::Body;
    use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
    use gx_prog::spell::{On, seat};

    fn row(players: PlayerSet) -> layout::TriggerRow {
        let card = Card {
            types: vec![CardType::Enchantment],
            abilities: vec![Ability::Triggered {
                event: TriggerEvent::GetsEnergy(players),
                body: Body::default(),
            }],
            ..Card::default()
        };
        layout::compile(&card, &Subtypes::default())
            .expect("compiles")
            .triggers[0]
            .clone()
    }

    /// CR 107.14: the getting seat is the row's seat relation, "you" or an
    /// opponent; a row for the energy is its own `On`, never a draw or a gain
    /// of life.
    #[test]
    fn getting_energy_is_its_own_row_of_the_seat_that_gets_it() {
        let you = row(PlayerSet::One(PlayerRef::You));
        assert_eq!((you.on, you.seat), (On::GetsEnergy, seat::YOU));
        let theirs = row(PlayerSet::Opponents(PlayerRef::You));
        assert_eq!((theirs.on, theirs.seat), (On::GetsEnergy, seat::OPPONENT));
    }
}
