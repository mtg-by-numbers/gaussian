//! A search for up to a counted number of cards reads the number before the
//! search and caps it at 254, as 255 means any number (CR 107.3, 701.23a);
//! the shuffle after it is its own instruction (CR 701.24a).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{assemble_text, compile};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet, Zone};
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
