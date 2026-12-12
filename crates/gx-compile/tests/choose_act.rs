//! Compiling `Effect::ChooseAct` (CR 608.2d, 609.3): one pick list of `n`
//! permanents the chooser controls, then one batch over the pick.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::effect::{Body, ChooseAct, ChooseActKind, Destination, Effect, Target};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, Zone};

fn creatures() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)]),
    }
}

fn choose(player: PlayerRef, n: u8, act: ChooseActKind) -> Effect {
    Effect::ChooseAct(Box::new(ChooseAct {
        player,
        set: creatures(),
        n,
        act,
    }))
}

fn body(targets: Vec<Target>, effects: Vec<Effect>) -> Body {
    Body {
        targets,
        effects,
        ..Default::default()
    }
}

fn text(b: &Body) -> String {
    let got = routine::compile(b, &Subtypes::default()).expect("compiles");
    format!("{:?}", got.ops)
}

fn same(b: &Body, want: &str) {
    let want = assemble_text(want).expect("expected text assembles");
    assert_eq!(text(b), format!("{want:?}"));
}

#[test]
fn a_destroy_loops_over_the_pick() {
    same(
        &body(
            Vec::new(),
            vec![choose(PlayerRef::You, 1, ChooseActKind::Destroy)],
        ),
        "CHOOSE_OBJ r0, #0, ctx.controller\nBATCH_OPEN\nFOR_EACH_IN r0, s0, #5\nDESTROY r0\nNEXT #2\nBATCH_CLOSE\nRET",
    );
}

/// "Return two": the count rides above the seat and the move is one `MOVE_SET`.
#[test]
fn n_picks_move_as_one_set() {
    same(
        &body(
            Vec::new(),
            vec![choose(
                PlayerRef::You,
                2,
                ChooseActKind::Move(Destination::Hand),
            )],
        ),
        "ADD r0, ctx.controller, #512\nCHOOSE_OBJ r0, #0, r0\nMOVE_SET s0, #1, #0\nRET",
    );
}
