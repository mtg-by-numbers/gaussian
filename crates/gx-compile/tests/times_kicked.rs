//! `Value::Kicks` (CR 702.33d) compiles to a read of the source's `KICKS`
//! property into a register, used where the number is.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::assemble_text;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::filter::prop;

/// A sorcery that gains `n` life.
fn sorcery(n: Value) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        cost: Some(ManaCost {
            generic: 1,
            ..ManaCost::default()
        }),
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: vec![Effect::GainLife(PlayerSet::One(PlayerRef::You), n)],
            ..Default::default()
        })],
        ..Card::default()
    }
}

/// CR 702.33d: the kick total is read before the effect uses it.
#[test]
fn kicks_reads_the_kick_total() {
    assert_eq!(prop::KICKS, 7);
    let row = layout::compile(&sorcery(Value::Kicks), &Subtypes::default()).expect("compiles");
    let want = assemble_text(
        "GET r0, ctx.self, #7\n\
         GAIN_LIFE ctx.controller, r0\n\
         RET",
    )
    .expect("expected ops");
    assert_eq!(format!("{:?}", row.ops), format!("{want:?}"));
}

/// As an operand: three times the kick total.
#[test]
fn kicks_is_an_operand() {
    let n = Value::Expr(Box::new(Expr::Mul(Value::Fixed(3), Value::Kicks)));
    let row = layout::compile(&sorcery(n), &Subtypes::default()).expect("compiles");
    let want = assemble_text(
        "GET r0, ctx.self, #7\n\
         MUL r1, #3, r0\n\
         GAIN_LIFE ctx.controller, r1\n\
         RET",
    )
    .expect("expected ops");
    assert_eq!(format!("{:?}", row.ops), format!("{want:?}"));
}
