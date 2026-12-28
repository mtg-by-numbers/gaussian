//! Compiling `Effect::PutFromHand` (CR 608.2d, 110.2, 614.1d): the controller
//! picks a card of their hand that passes the filter with `CHOOSE_HAND`, and the
//! pick goes onto the battlefield under their control, tapped when the effect
//! says so.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter};

/// A hand card that must be a land.
fn land() -> Filter {
    Filter::AllOf(vec![Filter::Card, Filter::Type(CardType::Land)])
}

fn body(effects: Vec<Effect>) -> Body {
    Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    }
}

fn put_from_hand(filter: Filter, upto: u8, tapped: bool) -> Effect {
    Effect::PutFromHand {
        filter,
        upto,
        tapped,
    }
}

/// "You may put a land card from your hand onto the battlefield", untapped
/// or (CR 614.1d: flag bit 0 of the put) tapped.
#[test]
fn a_may_put_from_hand_compiles_to_choose_hand_and_a_put_loop() {
    for (tapped, flag) in [(false, 0), (true, 1)] {
        let b = body(vec![put_from_hand(land(), 1, tapped)]);
        let got = routine::compile(&b, &Subtypes::default()).expect("compiles");
        let want = assemble_text(&format!(
            "ADD r0, ctx.controller, k10\n\
             CHOOSE_HAND r0, #0, r0\n\
             BATCH_OPEN\n\
             FOR_EACH_IN r0, s0, #6\n\
             PUT_ONTO_BATTLEFIELD r0, ctx.controller, #{flag}\n\
             NEXT #3\n\
             BATCH_CLOSE\n\
             RET"
        ))
        .expect("expected text assembles");
        assert_eq!(
            format!("{:?}", got.ops),
            format!("{want:?}"),
            "tapped {tapped}"
        );
        assert_eq!(got.regs >> 4, 1, "one set register");
    }
}

/// CR 608.2c: a second put in one body takes the next set register, so the
/// first put's pick is not overwritten.
#[test]
fn a_second_put_uses_the_next_set_register() {
    let one = put_from_hand(land(), 1, false);
    let b = body(vec![one.clone(), one]);
    let got = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let picks = |reg: u8| {
        got.ops
            .iter()
            .filter(|o| o.code() == 0x3B && o.a == u16::from(reg))
            .count()
    };
    assert_eq!((picks(0), picks(1)), (1, 1), "one pick per set register");
    assert_eq!(got.regs >> 4, 2, "two set registers");
}

/// CR 508.4: "put a creature card from your hand onto the battlefield tapped
/// and attacking" is the tapped put, then per card the source's attack target
/// (dead when the source attacks nothing), `ENTER_ATTACKING` and the
/// controller's `RESELECT` of what it attacks.
#[test]
fn a_put_attacking_compiles_to_the_put_loop_then_enter_attacking_and_reselect() {
    let b = body(vec![Effect::PutAttacking { from: land() }]);
    let got = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let want = assemble_text(
        "ADD r0, ctx.controller, k10\n\
         CHOOSE_HAND r0, #0, r0\n\
         FOR_EACH_IN r0, s0, #9\n\
         GET r1, ctx.self, #14\n\
         ENTER_ATTACKING ctx.self, r1, #3\n\
         PUT_ONTO_BATTLEFIELD r0, ctx.controller, #1\n\
         ENTER_ATTACKING r0, r1\n\
         RESELECT r0, #0\n\
         NEXT #2\n\
         RET",
    )
    .expect("expected text assembles");
    assert_eq!(format!("{:?}", got.ops), format!("{want:?}"));
}

/// CR 608.2d: "you may" around one choice of one card of a set is that one
/// pick list ("up to one", a done to decline) and no `CHOOSE_MAY` before it.
#[test]
fn a_may_around_a_one_card_choice_is_the_pick_list_alone() {
    use gx_ir::effect::{ChooseCards, Destination};
    use gx_ir::filter::{ObjSet, PlayerRef, PlayerSet, Zone};
    let ops = |e: Effect| {
        let got = routine::compile(&body(vec![e]), &Subtypes::default()).expect("compiles");
        format!("{:?} {:?}", got.ops, got.words)
    };
    let may = |e: Effect| Effect::May(vec![e]);
    let put = put_from_hand(land(), 1, false);
    assert_eq!(ops(may(put.clone())), ops(put));
    let attack = Effect::PutAttacking { from: land() };
    assert_eq!(ops(may(attack.clone())), ops(attack));
    let cards = |n: u8, upto: bool| {
        Effect::ChooseCards(Box::new(ChooseCards {
            player: PlayerRef::You,
            set: ObjSet::Zone {
                zone: Zone::Hand,
                players: Some(PlayerSet::One(PlayerRef::You)),
                filter: land(),
            },
            n,
            upto,
            to: Some(Destination::Graveyard),
            tapped: false,
        }))
    };
    // The exact one card under a "may" is the up-to-one choice, not an
    // optional exact one; two cards keep the yes or no.
    assert_eq!(ops(may(cards(1, false))), ops(cards(1, true)));
    assert_ne!(ops(may(cards(1, false))), ops(cards(1, false)));
    assert_ne!(ops(may(cards(2, true))), ops(cards(2, true)));
}

/// Every shape the compile does not build refuses by name.
#[test]
fn the_shapes_not_built_refuse_by_name() {
    let refused =
        |e: Effect| routine::compile(&body(vec![e]), &Subtypes::default()).expect_err("refuses");
    assert_eq!(
        refused(put_from_hand(land(), 2, false)),
        "engine:put from hand count"
    );
    assert_eq!(
        refused(put_from_hand(land(), 0, false)),
        "engine:put from hand count"
    );
}
