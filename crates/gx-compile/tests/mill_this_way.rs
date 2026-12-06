//! Compiling "if a land card was milled this way" (CR 701.17a, 608.2c, 400.7j):
//! `ObjSet::MovedWhere(i, f)` counted over the cards effect `i`'s mill took.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::value::Value;

fn compile(effects: Vec<Effect>) -> Result<routine::Compiled, String> {
    routine::compile(
        &Body {
            targets: Vec::new(),
            effects,
        },
        &Subtypes::default(),
    )
}

fn mill(who: PlayerSet) -> Effect {
    Effect::Mill(who, Value::Fixed(2))
}

fn lands(i: u8) -> Value {
    Value::Count(Box::new(ObjSet::MovedWhere(
        i,
        Box::new(Filter::Type(CardType::Land)),
    )))
}

fn counters(count: Value) -> Effect {
    Effect::AddCounters {
        on: ObjSet::One(ObjRef::Source),
        counter: Counter::PlusOne,
        count,
    }
}

fn codes(c: &routine::Compiled) -> Vec<u16> {
    c.ops.iter().map(|o| o.code()).collect()
}

/// CR 701.17a, 400.7j: the top cards go to a register, then to the graveyard in one batch.
#[test]
fn a_counted_mill_collects_what_it_moves() {
    let got = compile(vec![
        mill(PlayerSet::One(PlayerRef::You)),
        counters(lands(0)),
    ])
    .expect("compiles");
    let want = assemble_text("TAKE_TOP s0, ctx.controller, #2\nMOVE_SET s0, #4099, #5\nRET")
        .expect("assembles");
    assert_eq!(format!("{:?}", &got.ops[..2]), format!("{:?}", &want[..2]));
    let k = codes(&got);
    let test = assemble_text("TEST r0, #0, r0").expect("assembles")[0].code();
    assert!(k.contains(&test), "a TEST per member: {k:?}");
}

/// A mill nothing reads keeps its one op.
#[test]
fn an_unread_mill_is_unchanged() {
    let got = compile(vec![
        mill(PlayerSet::One(PlayerRef::You)),
        counters(Value::Fixed(1)),
    ])
    .expect("compiles");
    let want = assemble_text("MILL ctx.controller, #2\nRET").expect("assembles");
    assert_eq!(format!("{:?}", got.ops[0]), format!("{:?}", want[0]));
    assert!(!codes(&got).contains(&0x56), "no MOVE_SET");
}

/// A mill of several players, a read with no mill, and the set read anywhere
/// but a count each refuse by name.
#[test]
fn the_unbuilt_shapes_refuse() {
    for e in [
        compile(vec![mill(PlayerSet::All), counters(lands(0))]),
        compile(vec![counters(lands(0))]),
        compile(vec![
            mill(PlayerSet::One(PlayerRef::You)),
            Effect::Destroy(ObjSet::MovedWhere(0, Box::new(Filter::Any))),
        ]),
    ] {
        assert_eq!(e.expect_err("refuses"), "compile:this way set");
    }
}
