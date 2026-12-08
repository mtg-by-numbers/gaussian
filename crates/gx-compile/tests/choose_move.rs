//! Compiling `Effect::ChooseMove` (CR 608.2d, 400.3): the controller picks one
//! permanent they control with `CHOOSE_OBJ` and `MOVE_SET` sends it to its
//! owner's hand (zone `#1`).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, Relation, Zone};

fn lands_you_control() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Land),
            Filter::Controller(Relation::You),
        ]),
    }
}

fn body(effects: Vec<Effect>) -> Body {
    Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    }
}

fn choose_move(player: PlayerRef, set: ObjSet, to: Destination) -> Effect {
    Effect::ChooseMove { player, set, to }
}

/// "Return a land you control to its owner's hand."
#[test]
fn a_controllers_choice_compiles_to_choose_obj_and_a_move_set_to_hand() {
    let b = body(vec![choose_move(
        PlayerRef::You,
        lands_you_control(),
        Destination::Hand,
    )]);
    let got = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let want = assemble_text("CHOOSE_OBJ r0, #0, ctx.controller\nMOVE_SET s0, #1, #0\nRET")
        .expect("expected text assembles");
    assert_eq!(format!("{:?}", got.ops), format!("{want:?}"));
    assert_eq!(got.regs >> 4, 1, "one set register");
}

/// A second choice in one body takes the next set register, so the first
/// choice's pick is not overwritten (CR 608.2c).
#[test]
fn a_second_choice_uses_the_next_set_register() {
    let one = choose_move(PlayerRef::You, lands_you_control(), Destination::Hand);
    let b = body(vec![one.clone(), one]);
    let got = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let picks = |reg: u8| {
        got.ops
            .iter()
            .filter(|o| o.code() == 0x32 && o.a == u16::from(reg))
            .count()
    };
    assert_eq!((picks(0), picks(1)), (1, 1), "one pick per set register");
    assert_eq!(got.regs >> 4, 2, "two set registers");
}

/// Every shape the compile does not build refuses by name.
#[test]
fn the_shapes_not_built_refuse_by_name() {
    let refused =
        |e: Effect| routine::compile(&body(vec![e]), &Subtypes::default()).expect_err("refuses");
    assert_eq!(
        refused(choose_move(
            PlayerRef::Target(0),
            lands_you_control(),
            Destination::Hand
        )),
        "engine:choose move shape"
    );
    let exile = routine::compile(
        &body(vec![choose_move(
            PlayerRef::You,
            lands_you_control(),
            Destination::Exile,
        )]),
        &Subtypes::default(),
    )
    .expect("exile compiles");
    let want_exile = assemble_text("CHOOSE_OBJ r0, #0, ctx.controller\nMOVE_SET s0, #5, #3\nRET")
        .expect("expected text assembles");
    assert_eq!(format!("{:?}", exile.ops), format!("{want_exile:?}"));
    assert_eq!(
        refused(choose_move(
            PlayerRef::You,
            lands_you_control(),
            Destination::LibraryShuffled
        )),
        "engine:choose move shape"
    );
    let hand = ObjSet::Zone {
        zone: Zone::Hand,
        players: None,
        filter: Filter::Any,
    };
    assert_eq!(
        refused(choose_move(PlayerRef::You, hand, Destination::Hand)),
        "engine:choose move set"
    );
}
