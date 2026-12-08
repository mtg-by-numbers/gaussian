//! A resolving payment of `{X}` (CR 107.3a, 118.12): "counter it unless its
//! controller pays {X}". The X is the resolving object's announced X, read by
//! the engine at payment, so the entry holds an `X_MANA` leg that counts the
//! `{X}` symbols and the fixed pips beside it.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect};
use gx_ir::pay::Pay;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::{GENERIC, leg};

fn paying(m: ManaCost) -> Body {
    Body {
        effects: vec![Effect::Pay(Box::new(Pay {
            cost: Cost {
                parts: vec![CostPart::Mana(m)],
            },
        }))],
        ..Default::default()
    }
}

/// The entry words of the routine's first payment.
fn entry(c: &gx_compile::routine::Compiled) -> Vec<u32> {
    let ask = c
        .ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .find(|i| i.op == Opcode::PayCost)
        .expect("a pay op");
    let Arg::Imm(at) = ask.args[2] else {
        panic!("{ask:?}")
    };
    c.words[usize::from(at) - c.adds.len()..].to_vec()
}

/// "Pay {X}" compiles: one `X_MANA` leg counting the symbol, no fixed pips.
#[test]
fn a_payment_of_x_is_an_x_mana_leg() {
    let m = ManaCost {
        x: 1,
        ..ManaCost::default()
    };
    let c = compile(&paying(m), &Subtypes::default()).expect("compiles");
    let w = entry(&c);
    assert_eq!(w[0], 1, "one leg");
    assert_eq!(w[1], 0, "no fixed pips");
    assert_eq!(w[2], 0);
    assert_eq!(w[3] & 0xff, u32::from(leg::X_MANA), "the X leg");
    assert_eq!(w[3] >> 16, 1, "one {{X}} symbol");
}

/// "Pay {X}{1}": the fixed part stays in the pips beside the leg.
#[test]
fn the_fixed_part_stays_in_the_pips() {
    let m = ManaCost {
        x: 1,
        generic: 1,
        ..ManaCost::default()
    };
    let c = compile(&paying(m), &Subtypes::default()).expect("compiles");
    let w = entry(&c);
    assert_eq!(w[1 + GENERIC / 4] >> (8 * (GENERIC % 4)) & 0xff, 1);
    assert_eq!(w[3] & 0xff, u32::from(leg::X_MANA));
}

/// An any-number payment or a per-counter payment has no X to read: refused.
#[test]
fn a_scaled_payment_of_x_refuses() {
    let m = ManaCost {
        x: 1,
        ..ManaCost::default()
    };
    let b = Body {
        effects: vec![Effect::Pay(Box::new(Pay {
            cost: Cost {
                parts: vec![CostPart::ManaAnyNumberOfTimes(m)],
            },
        }))],
        ..Default::default()
    };
    assert_eq!(
        compile(&b, &Subtypes::default()).err().as_deref(),
        Some("engine:pay X")
    );
}
