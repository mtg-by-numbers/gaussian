//! A search for up to a counted number of cards reads the number before the
//! search and caps it at 254, as 255 means any number (CR 107.3, 701.23a);
//! the shuffle after it is its own instruction (CR 701.24a).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{assemble_text, compile};
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::library::Library;
use gx_ir::value::Value;

fn body(max: Value) -> Body {
    let lib = |l| Effect::Library(Box::new(l));
    Body {
        targets: Vec::new(),
        effects: vec![
            lib(Library::SearchUpTo {
                searcher: PlayerRef::You,
                owner: PlayerRef::You,
                filter: Filter::AllOf(vec![
                    Filter::Type(CardType::Land),
                    Filter::Zone(Zone::Library),
                ]),
                max,
                distinct: false,
                into: 0,
            }),
            lib(Library::Shuffle(PlayerSet::One(PlayerRef::You))),
        ],
        ..Default::default()
    }
}

fn ops(text: &str) -> String {
    format!("{:?}", assemble_text(&text.replace("; ", "\n")).expect("ops"))
}

/// X is read from the announcement, capped, then searched; the shuffle follows.
#[test]
fn an_x_maximum_is_capped_then_searched() {
    let c = compile(&body(Value::X), &Subtypes::default()).expect("compiles");
    assert_eq!(
        format!("{:?}", c.ops),
        ops("MIN r0, ctx.x, #254; SEARCH r0, #0, ctx.controller; SHUFFLE ctx.controller; RET")
    );
}

/// A fixed maximum is read the same way.
#[test]
fn a_fixed_maximum_is_read_too() {
    let c = compile(&body(Value::Fixed(3)), &Subtypes::default()).expect("compiles");
    assert_eq!(
        format!("{:?}", c.ops),
        ops("MIN r0, #3, #254; SEARCH r0, #0, ctx.controller; SHUFFLE ctx.controller; RET")
    );
}

/// A number that can be below 0 is held at 0 before the cap (CR 107.1b): a
/// creature's power can be negative, and `SEARCH` refuses a count word past
/// 0xFFFF.
#[test]
fn a_power_that_can_be_negative_is_held_at_zero() {
    let power = Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Source)));
    let c = compile(&body(power), &Subtypes::default()).expect("compiles");
    assert_eq!(
        format!("{:?}", c.ops),
        ops("GET r0, ctx.self, #1; MAX r1, r0, #0; MIN r1, r1, #254; SEARCH r1, #0, ctx.controller; SHUFFLE ctx.controller; RET")
    );
}

/// A number that cannot be below 0 gets no clamp: no extra op.
#[test]
fn a_count_gets_no_clamp() {
    let count = Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Creature),
    }));
    let c = compile(&body(count), &Subtypes::default()).expect("compiles");
    assert!(!format!("{:?}", c.ops).contains("Max"), "{:?}", c.ops);
}
