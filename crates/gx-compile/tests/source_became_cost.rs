//! "Exile it" as a resolving payment, where "it" is the card the source became
//! (`ObjRef::SourceBecame`, CR 400.7e, 406.2): that card is moved out of whichever
//! graveyard it is in, so no `spell_legs::EXILE_FROM_GRAVEYARD` leg offers the
//! payer's own cards. A card that became something in exile has no graveyard to
//! leave, so it refuses by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::pay::Pay;
use gx_ir::value::Value;
use gx_prog::op::Opcode;
use gx_prog::spell_legs::EXILE_FROM_GRAVEYARD;

fn payment(to: Destination) -> Body {
    let part = CostPart::Move {
        set: ObjSet::One(ObjRef::SourceBecame),
        count: 1,
        to,
    };
    Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Pay(Box::new(Pay {
                cost: Cost { parts: vec![part] },
            })),
            Effect::If {
                cond: Cond::Paid(0),
                then: vec![Effect::GainLife(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(1),
                )],
                otherwise: Vec::new(),
            },
        ],
        ..Default::default()
    }
}

#[test]
fn exiling_the_card_the_source_became_is_no_leg_of_a_cost() {
    let c = routine::compile(&payment(Destination::Exile), &Subtypes::default()).expect("compiles");
    let leg = u32::from(EXILE_FROM_GRAVEYARD) | 1 << 16;
    assert!(!c.words.contains(&leg), "{:?}", c.words);
    let moved = c.ops.iter().any(|o| o.opcode == Opcode::MoveSet as u8);
    assert!(moved, "the card itself is moved");
}

#[test]
fn a_card_that_became_something_in_exile_has_no_graveyard_to_leave() {
    let err = routine::compile_trigger(
        &payment(Destination::Exile),
        &Subtypes::default(),
        gx_ir::filter::Zone::Exile,
    )
    .unwrap_err();
    assert_eq!(err, "engine:cost move set");
}
