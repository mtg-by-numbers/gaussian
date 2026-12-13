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

// "You may tap (or exile) N things. When you do, ..." (CR 118.12, 603.12,
// 608.2d): N or nothing, so the choice is the optional payment it stands for.

fn untapped() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Creature),
            Filter::Not(Box::new(Filter::Tapped)),
        ]),
    }
}

fn yard() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(gx_ir::filter::PlayerSet::One(PlayerRef::You)),
        filter: Filter::Card,
    }
}

fn tap(n: u8) -> Effect {
    Effect::ChooseAct(Box::new(ChooseAct {
        player: PlayerRef::You,
        set: untapped(),
        n,
        act: ChooseActKind::Tap,
    }))
}

fn exile(n: u8) -> Effect {
    Effect::ChooseCards(Box::new(gx_ir::effect::ChooseCards {
        player: PlayerRef::You,
        set: yard(),
        n,
        upto: false,
        to: Some(Destination::Exile),
        tapped: false,
    }))
}

fn then_when_you_do(act: Effect) -> Body {
    let draw = body(
        Vec::new(),
        vec![Effect::Draw(
            gx_ir::filter::PlayerSet::One(PlayerRef::You),
            gx_ir::value::Value::Fixed(1),
        )],
    );
    body(
        Vec::new(),
        vec![Effect::May(vec![
            act,
            Effect::Reflexive {
                after: 0,
                body: Box::new(draw),
            },
        ])],
    )
}

fn ops_of(b: &Body) -> Result<String, String> {
    let c = routine::compile(b, &Subtypes::default())?;
    let mut out = String::new();
    gx_prog::op::disassemble(&c.ops, &mut out).expect("disassembles");
    Ok(out)
}

/// Two taps and two cards each ask the payment (`PAY_COST`, offered only if it
/// can be paid in full) and put the trigger (`REFLEX`) behind its result; one
/// card is the pick list of at most one, with no payment.
#[test]
fn n_things_are_an_optional_payment_with_the_trigger_behind_it() {
    for (act, paid) in [(tap(2), true), (exile(2), true), (exile(5), true), (exile(1), false)] {
        let got = ops_of(&then_when_you_do(act.clone())).unwrap_or_else(|e| panic!("{act:?}: {e}"));
        assert_eq!(got.contains("PAY_COST"), paid, "{act:?}: {got}");
        assert!(got.contains("REFLEX"), "{act:?}: {got}");
    }
}

/// Other shapes keep a named refusal: one tap, the same without "you may"
/// (fewer than asked would still act, CR 609.3), and a destroy.
#[test]
fn every_other_shape_after_a_choice_keeps_its_refusal() {
    let plain = |act: Effect| {
        let mut b = then_when_you_do(act);
        let Effect::May(steps) = b.effects.remove(0) else {
            unreachable!()
        };
        b.effects = steps;
        b
    };
    for b in [
        then_when_you_do(tap(1)),
        plain(tap(2)),
        plain(exile(2)),
        then_when_you_do(choose(PlayerRef::You, 2, ChooseActKind::Destroy)),
    ] {
        let got = ops_of(&b);
        assert!(got.as_ref().is_err_and(|e| e.starts_with("engine:")), "{got:?}");
    }
}

// "Choose some, act on the rest" (CR 608.2d, 609.3, 101.4): the picks are taken
// out of a set of every permanent the act names, then the act is one batch.

use gx_ir::effect::{ChooseRest, RestChooser};

fn rest(chooser: RestChooser, n: u8, up_to: bool, act: ChooseActKind) -> Body {
    body(
        Vec::new(),
        vec![Effect::ChooseRest(Box::new(ChooseRest {
            chooser,
            pick: creatures(),
            rest: creatures(),
            n,
            up_to,
            act,
        }))],
    )
}

#[test]
fn each_player_picks_in_one_round_and_the_rest_are_returned() {
    same(
        &rest(
            RestChooser::EachControls,
            1,
            false,
            ChooseActKind::Move(Destination::Hand),
        ),
        "LOAD r0, #511\nCHOOSE_OBJ r0, #0, r0\nSET_OP s1, s1, #0\nFOR_EACH_OBJ r1, #10, #6\nSET_ADD s1, r1, #0\nNEXT #3\nSET_OP s1, s0, #3\nMOVE_SET s1, #1, #0\nRET",
    );
}

// "One of each kind, then act on the rest" (CR 608.2d, 101.4): one pick list per
// kind added to the picks, then the rest taken out and sacrificed as one set.

use gx_ir::effect::{ChooseKinds, KindsChooser};

fn kinds(chooser: KindsChooser, up_to: bool) -> Body {
    let any = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Permanent,
    };
    body(
        Vec::new(),
        vec![Effect::ChooseKinds(Box::new(ChooseKinds {
            chooser,
            kinds: vec![Filter::Type(CardType::Artifact), Filter::Type(CardType::Creature)],
            pick: any.clone(),
            rest: any,
            up_to,
            act: ChooseActKind::Sacrifice,
        }))],
    )
}

#[test]
fn each_player_picks_one_list_per_kind_and_the_rest_is_sacrificed() {
    let got = text(&kinds(KindsChooser::EachControls, false));
    // Opcode 50 is `CHOOSE_OBJ`; the rest goes to the graveyard (zone 3) as a
    // sacrifice (cause 2) with one `MOVE_SET` (opcode 86).
    assert_eq!(got.matches("opcode: 50,").count(), 2, "{got}");
    assert_eq!(got.matches("opcode: 86, modes: 21, a: 2, b: 3, c: 2").count(), 1, "{got}");
    // One `FOR_EACH_SEAT` (opcode 8) holds both picks, each by the loop's seat.
    assert_eq!(got.matches("opcode: 8,").count(), 1, "{got}");
    assert_eq!(got.matches("opcode: 19, modes: 16, a: 1, b: 0, c: 256").count(), 2, "{got}");
}

#[test]
fn the_controller_picks_per_seat_per_kind() {
    let got = text(&kinds(KindsChooser::ForEachPlayer, true));
    // Two kinds over the eight seat offsets, each a `CHOOSE_OBJS` (opcode 55):
    // any controller's permanents are offered to the controller.
    assert_eq!(got.matches("opcode: 55,").count(), 16, "{got}");
}
