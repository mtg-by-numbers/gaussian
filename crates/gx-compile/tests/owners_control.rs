//! Each player gains control of the permanents they own: one layer-2 effect
//! for each permanent whose controller is not its owner, the seat read from
//! its owner as the effect is made (CR 613.1b, 611.2d, 108.3).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{assemble_text, compile};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter};

fn body() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::OwnersGainControl(Filter::Type(CardType::Creature))],
        ..Default::default()
    }
}

fn ops(text: &str) -> String {
    format!("{:?}", assemble_text(&text.replace("; ", "\n")).expect("ops"))
}

/// The loop skips a permanent its owner controls with no ending control
/// effect on it, and makes one effect, its seat read from the owner, for each
/// of the rest.
#[test]
fn each_permanent_held_by_another_seat_gets_one_effect_for_its_owner() {
    let c = compile(&body(), &Subtypes::default()).expect("compiles");
    let text = format!("{:?}", c.ops);
    assert_eq!(
        text,
        ops("FOR_EACH_OBJ r1, #0, #9; GET r0, r1, #5; GET r2, r1, #4; EQ r2, r2, r0; GET r3, r1, #29; LT r2, r3, r2; JUMP_IF r2, #8; ADD_EFFECT #0, r1, #0; NEXT #0; RET")
    );
}
