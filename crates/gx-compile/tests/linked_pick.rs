//! Compiling a pick among the cards exiled with the source (`put_from_hand`'s
//! linked arm; CR 607.2a, 608.2d): `LINKED_SET` fills a set register with the
//! cards this source exiled, and the controller's one `CHOOSE_HAND` pick list
//! (set mode) is over that register, so a card another source exiled is never
//! a candidate. The pick then moves to a hand or enters in one batch.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::effect::{Body, ChooseCards, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef};

fn linked(filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: gx_ir::filter::Zone::Exile,
        players: None,
        filter,
    }
}

fn pick(set: ObjSet, n: u8, to: Option<Destination>, player: PlayerRef) -> Effect {
    Effect::ChooseCards(Box::new(ChooseCards {
        player,
        set,
        n,
        upto: false,
        to,
        tapped: false,
    }))
}

fn compiled(e: Effect) -> Result<String, String> {
    let b = Body {
        targets: Vec::new(),
        effects: vec![e],
        ..Default::default()
    };
    routine::compile(&b, &Subtypes::default()).map(|r| format!("{:?}", r.ops))
}

fn text(s: &str) -> String {
    format!("{:?}", assemble_text(s).expect("expected text assembles"))
}

/// "Put a creature card exiled with this onto the battlefield": the linked
/// set into `s0`, one pick list of it (set mode, exactly one), then the put.
#[test]
fn a_creature_card_exiled_with_this_enters_from_one_pick_list() {
    let set = linked(Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::ExiledWith { link: 0 },
    ]));
    let got = compiled(pick(set, 1, None, PlayerRef::You));
    let want = text(
        "LINKED_SET s0, #0\nADD r0, ctx.controller, k10\nCHOOSE_HAND r0, #0, r0\nBATCH_OPEN\n\
         FOR_EACH_IN r1, s0, #7\nPUT_ONTO_BATTLEFIELD r1, ctx.controller, #0\nNEXT #4\nBATCH_CLOSE\nRET",
    );
    assert_eq!(got, Ok(want));
}

/// "Return a card exiled with this to its owner's hand": no filter beyond the
/// link, and the pick moves to the hand.
#[test]
fn a_card_exiled_with_this_returns_to_hand() {
    let got = compiled(pick(linked(Filter::ExiledWith { link: 0 }), 1, Some(Destination::Hand), PlayerRef::You));
    let want = text("LINKED_SET s0, #0\nADD r0, ctx.controller, k1\nCHOOSE_HAND r0, #0, r0\nMOVE_SET s0, #1, #0\nRET");
    assert_eq!(got, Ok(want));
}

/// Another chooser keeps a named refusal: only the controller picks here.
#[test]
fn another_chooser_refuses_by_name() {
    let got = compiled(pick(linked(Filter::ExiledWith { link: 0 }), 1, None, PlayerRef::Target(0)));
    assert_eq!(got, Err("engine:linked pick chooser".to_owned()));
}
