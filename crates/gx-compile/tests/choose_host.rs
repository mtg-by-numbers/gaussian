//! Compiling `Effect::AttachToChosen` (CR 608.2d, 701.3a): the members the
//! attachment can be attached to, one `CHOOSE_HAND` pick list among them for the
//! chooser, then `ATTACH_TO` of the attachment to each pick.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::effect::{AttachHost, Body, Effect, KeywordAct};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, Zone};

fn lands() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Land)]),
    }
}

fn body(effects: Vec<Effect>) -> Body {
    Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    }
}

fn host(player: PlayerRef, set: ObjSet) -> Effect {
    Effect::AttachToChosen {
        what: ObjRef::Source,
        player,
        set,
    }
}

fn text(e: Effect) -> String {
    let got = routine::compile(&body(vec![e]), &Subtypes::default()).expect("compiles");
    format!("{:?}", got.ops)
}

/// The set's members the source can be attached to (`SET_OP` 5) are one pick list
/// for the controller, then the source is attached to each pick; an empty pick
/// runs the loop zero times.
#[test]
fn a_choice_compiles_to_one_pick_list_and_an_attach_loop() {
    let got = routine::compile(
        &body(vec![host(PlayerRef::You, lands())]),
        &Subtypes::default(),
    )
    .expect("compiles");
    let want = assemble_text(
        "SET_OP s0, s0, #0\nFOR_EACH_OBJ r0, #0, #4\nSET_ADD s0, r0, #0\nNEXT #1\nSET_OP s0, s0, #5\n\
         ADD r1, ctx.controller, k10\nCHOOSE_HAND r0, #0, r1\nFOR_EACH_IN r2, s0, #10\n\
         ATTACH_TO ctx.self, r2\nNEXT #7\nRET",
    )
    .expect("expected text assembles");
    assert_eq!(format!("{:?}", got.ops), format!("{want:?}"));
}

/// Another player picks: the seat is theirs, still one pick list.
#[test]
fn another_chooser_is_asked_not_the_controller() {
    let a = text(host(PlayerRef::You, lands()));
    let b = text(host(PlayerRef::Target(0), lands()));
    assert_ne!(a, b);
}

/// A set that is not the shared battlefield refuses by name.
#[test]
fn another_set_refuses_by_name() {
    let hand = ObjSet::Zone {
        zone: Zone::Hand,
        players: None,
        filter: Filter::Any,
    };
    let err = routine::compile(
        &body(vec![host(PlayerRef::You, hand)]),
        &Subtypes::default(),
    )
    .expect_err("refuses");
    assert_eq!(err, "engine:choose host set");
}

/// "Attach any number of them to it" (CR 701.3a, 608.2d) as the first thing a routine does: the pick of
/// the host is left in one set register and what is attached to it is gathered in another.
#[test]
fn hosts_and_attachments_are_kept_in_two_sets() {
    let e = Effect::KeywordAct(Box::new(KeywordAct::AttachChosen {
        what: lands(),
        player: PlayerRef::You,
        picks: (0, u8::MAX),
        host: AttachHost::Among(lands()),
    }));
    let got = routine::compile(&body(vec![e]), &Subtypes::default()).expect("compiles");
    let mut t = String::new();
    gx_prog::op::disassemble(&got.ops, &mut t).expect("disassembles");
    let loops: Vec<&str> = t
        .lines()
        .filter_map(|l| l.trim().strip_prefix("FOR_EACH_IN ")?.split(", ").nth(1))
        .collect();
    assert_eq!(loops.len(), 2, "{t}");
    assert_ne!(loops.first(), loops.last(), "{t}");
}
