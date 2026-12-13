//! The times the controller cast a commander from the command zone (CR 903.8,
//! 601.2i): a routine reads it with one `GET` of the seat's `CMDR_CASTS`
//! property (28), and a static pump counts it with [`COUNT_CMDR_CASTS`] beside
//! [`COUNT_CMDR_MV`] (CR 613.4c). Hand-built IR.

gx_alloc::install!();

use gx_compile::count::{COUNT_CMDR_CASTS, COUNT_CMDR_MV};
use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_compile::statics::{Op, PartRow, Scope, row};
use gx_ir::arith::Expr;
use gx_ir::change::Change;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::statics::{Scope as IrScope, StaticAbility};
use gx_ir::value::Value;

fn casts(p: PlayerRef) -> Value {
    Value::Expr(Box::new(Expr::CommanderCasts(p)))
}

/// The disassembly of a body of `effects`.
fn compile(effects: Vec<Effect>) -> String {
    let b = Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    };
    let c = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let mut out = String::new();
    gx_prog::op::disassemble(&c.ops, &mut out).expect("disassembles");
    out
}

/// The one layer part of the static pump `power`/`toughness` on its source.
fn part(power: Value, toughness: Value) -> Result<PartRow, String> {
    let s = StaticAbility {
        scope: IrScope::This,
        changes: vec![Change::PumpExpr { power, toughness }],
        cond: None,
    };
    let row = row(&s, &Subtypes::default(), &mut Vec::new())?;
    let [p] = row.parts.as_slice() else {
        panic!("expected one part, got {}", row.parts.len());
    };
    Ok(*p)
}

/// "You gain life equal to the times you cast your commander": one `GET` of
/// the seat, whatever the tax it adds is.
#[test]
fn a_routine_reads_the_casts_with_one_get_of_the_seat() {
    let gain = Effect::GainLife(PlayerSet::One(PlayerRef::You), casts(PlayerRef::You));
    let got = compile(vec![gain]);
    let lines: Vec<&str> = got.lines().collect();
    assert_eq!(
        lines[..2],
        ["GET r0, ctx.controller, #28", "GAIN_LIFE ctx.controller, r0"],
        "{lines:#?}"
    );
}

#[test]
fn a_static_pump_counts_the_casts() {
    let n = casts(PlayerRef::You);
    assert_eq!(
        part(n.clone(), n),
        Ok(PartRow {
            ext: 0,
            op: Op::ModPtCount(COUNT_CMDR_MV | COUNT_CMDR_CASTS),
            scope: Scope {
                self_only: true,
                ..Scope::default()
            },
        })
    );
}
