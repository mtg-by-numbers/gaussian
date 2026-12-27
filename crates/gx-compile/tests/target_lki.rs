//! Target last known information through compiled routines (D-LKI1/TLKI-c;
//! CR 608.2h): the compiler copies a target's original reference into a
//! register at the routine's first op, and every property, controller or
//! owner read of that target goes through the copy. A read after the target
//! moved then uses the `Resolve` frame's target LKI, and a read inside a
//! `May` or `If` block that did not run never happens.
//!
//! Each test compiles a body and compares its ops with `assemble_text`, as
//! `object_property.rs` does.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{assemble_text, compile};
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Destination, Effect, Players, Recipient, Target, TargetBase, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::modal::Modal;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::prop;

fn creature() -> Target {
    Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    }
}

fn power_of(i: u8) -> Value {
    Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Target(i))))
}

fn assert_ops(b: &Body, expect: &str) {
    let c = compile(b, &Subtypes::default()).expect("compiles");
    let want = assemble_text(&format!("{expect}\nRET")).expect("expected text assembles");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"), "{expect}");
}

/// (a) CR 608.2h, 700.2a: a mode exiles the target and reads its power, so
/// the copy is taken at pc 0 and the read uses it, not the followed register.
#[test]
fn modal_move_then_read_uses_the_copy() {
    let b = Body {
        targets: vec![creature()],
        effects: vec![Effect::Modal(Box::new(Modal {
            modes: vec![(
                0,
                vec![
                    Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile),
                    Effect::GainLife(PlayerSet::One(PlayerRef::You), power_of(0)),
                ],
            )],
        }))],
        ..Default::default()
    };
    assert_ops(
        &b,
        &format!(
            "LOAD r1, r0\nMODE r2\nDIV r3, r2, #2\nMUL r3, r3, #2\nNE r3, r2, r3\n\
             JUMP_IF_NOT r3, #9\nEXILE r0\nGET r3, r1, #{}\nGAIN_LIFE ctx.controller, r3",
            prop::POWER
        ),
    );
}

/// (b) CR 608.2d, 608.2h: a declined `May` moves nothing. The copy is still
/// taken before the block and the read after it uses the copy.
#[test]
fn may_move_then_read_uses_the_copy() {
    let b = Body {
        targets: vec![creature()],
        effects: vec![
            Effect::May(vec![Effect::Move(
                ObjSet::One(ObjRef::Target(0)),
                Destination::Exile,
            )]),
            Effect::GainLife(PlayerSet::One(PlayerRef::You), power_of(0)),
        ],
        ..Default::default()
    };
    assert_ops(
        &b,
        &format!(
            "LOAD r1, r0\nCHOOSE_MAY r2, ctx.controller\nJUMP_IF_NOT r2, #4\nEXILE r0\n\
             GET r2, r1, #{}\nGAIN_LIFE ctx.controller, r2",
            prop::POWER
        ),
    );
}

/// CR 608.2d: a "you may" whose step moves an "up to" target is asked only when
/// that target was chosen: a dead register skips `JUMP_IF`, so the fall through
/// jumps past the question.
#[test]
fn may_move_of_an_optional_target_is_not_asked_without_it() {
    let b = Body {
        targets: vec![Target {
            kind: TargetKind::UpTo(TargetBase::Object(Zone::Battlefield), 0),
            ..creature()
        }],
        effects: vec![Effect::May(vec![Effect::Move(
            ObjSet::One(ObjRef::Target(0)),
            Destination::Exile,
        )])],
        ..Default::default()
    };
    assert_ops(
        &b,
        "JUMP_IF r0, #2\nJUMP #5\nCHOOSE_MAY r1, ctx.controller\nJUMP_IF_NOT r1, #5\nEXILE r0",
    );
}

/// CR 118.3, 608.2d (the question test, "no question that cannot be carried
/// out"): a "you may" whose first step moves an "up to" target is not asked
/// when that target was not chosen, and a later step that reads no target does
/// not run either: the fall through jumps past every step.
#[test]
fn a_may_whose_first_step_is_impossible_asks_nothing_and_runs_no_later_step() {
    let b = Body {
        targets: vec![Target {
            kind: TargetKind::UpTo(TargetBase::Object(Zone::Battlefield), 0),
            ..creature()
        }],
        effects: vec![Effect::May(vec![
            Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile),
            Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(1)),
        ])],
        ..Default::default()
    };
    assert_ops(
        &b,
        "JUMP_IF r0, #2\nJUMP #6\nCHOOSE_MAY r1, ctx.controller\nJUMP_IF_NOT r1, #6\nEXILE r0\nDRAW ctx.controller, #1",
    );
}

/// CR 608.2d: "you may play the exiled card" is asked only while a card is
/// still in exile under the link: `LINKED_SET` and `COUNT_SET` read it, and a
/// count of 0 skips `JUMP_IF`, so the fall through jumps past the question.
#[test]
fn may_play_hidden_is_not_asked_without_an_exiled_card() {
    let b = Body {
        effects: vec![Effect::May(vec![Effect::PlayHidden { link: 2 }])],
        ..Default::default()
    };
    assert_ops(
        &b,
        "LINKED_SET s0, #2\nCOUNT_SET r0, s0, #0\nJUMP_IF r0, #4\nJUMP #7\nCHOOSE_MAY r0, ctx.controller\nJUMP_IF_NOT r0, #7\nHIDDEN #2",
    );
}

/// (c) CR 608.2c, 608.2h: a false `If` skips the move, and the read after it
/// uses the copy.
#[test]
fn if_move_then_read_uses_the_copy() {
    let b = Body {
        targets: vec![creature()],
        effects: vec![
            Effect::If {
                cond: Cond::Compare(Value::Fixed(1), Cmp::Eq, Value::Fixed(1)),
                then: vec![Effect::Move(
                    ObjSet::One(ObjRef::Target(0)),
                    Destination::Exile,
                )],
                otherwise: Vec::new(),
            },
            Effect::GainLife(PlayerSet::One(PlayerRef::You), power_of(0)),
        ],
        ..Default::default()
    };
    assert_ops(
        &b,
        &format!(
            "LOAD r1, r0\nEQ r2, #1, #1\nJUMP_IF r2, #4\nJUMP #5\nEXILE r0\n\
             GET r2, r1, #{}\nGAIN_LIFE ctx.controller, r2",
            prop::POWER
        ),
    );
}

/// (d) CR 608.2h: a destroyed target's controller and power both read the
/// copy, so the read after `DESTROY` is the stale reference, not the
/// followed register.
#[test]
fn destroy_then_read_controller_and_power_uses_the_copy() {
    let b = Body {
        targets: vec![creature()],
        effects: vec![
            Effect::Destroy(ObjSet::One(ObjRef::Target(0))),
            Effect::GainLife(
                PlayerSet::One(PlayerRef::ControllerOf(ObjRef::Target(0))),
                power_of(0),
            ),
        ],
        ..Default::default()
    };
    assert_ops(
        &b,
        &format!(
            "LOAD r1, r0\nDESTROY r0\nGET r2, r1, #{}\nGET r3, r1, #{}\nGAIN_LIFE r3, r2",
            prop::POWER,
            prop::CONTROLLER
        ),
    );
}

/// (e) CR 608.2h: a target moved to a hand, then its owner read, goes
/// through the copy.
#[test]
fn move_to_hand_then_owner_uses_the_copy() {
    let b = Body {
        targets: vec![creature()],
        effects: vec![
            Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Hand),
            Effect::GainLife(
                PlayerSet::One(PlayerRef::OwnerOf(ObjRef::Target(0))),
                Value::Fixed(2),
            ),
        ],
        ..Default::default()
    };
    assert_ops(
        &b,
        &format!(
            "LOAD r1, r0\nMOVE r0, #1, #0\nGET r2, r1, #{}\nGAIN_LIFE r2, #2",
            prop::OWNER
        ),
    );
}

/// (f) CR 608.2h: a body with no property, controller or owner read of a
/// target emits no `LOAD`; its text is the same as before the copy existed.
#[test]
fn body_without_info_read_emits_no_copy() {
    let b = Body {
        targets: vec![creature()],
        effects: vec![
            Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile),
            Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(3)),
        ],
        ..Default::default()
    };
    assert_ops(&b, "EXILE r0\nGAIN_LIFE ctx.controller, #3");
}

/// (g) CR 603.4, 608.2h: a leading intervening "if" that reads the target's
/// power still compiles as the first effect past the copies at pc 0.
#[test]
fn intervening_read_uses_the_copy_and_stays_first() {
    let b = Body {
        targets: vec![creature()],
        effects: vec![
            Effect::Intervening(Cond::Compare(power_of(0), Cmp::Gt, Value::Fixed(0))),
            Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile),
        ],
        ..Default::default()
    };
    assert_ops(
        &b,
        &format!(
            "LOAD r1, r0\nGET r2, r1, #{}\nLT r2, #0, r2\nJUMP_IF r2, #5\nRET\nEXILE r0",
            prop::POWER
        ),
    );
}

/// Issue #1429 item 31 (CR 400.7, 608.2h): exile-and-return via `Library::Put`
/// followed by reading the returned target's power refuses instead of reading
/// stale pre-exile `TargetLki`.
#[test]
fn exile_and_return_then_read_power_refuses() {
    let b = Body {
        targets: vec![creature()],
        effects: vec![
            Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile),
            Effect::Library(Box::new(Library::Put {
                from: Chosen::Set(ObjSet::One(ObjRef::Target(0))),
                to: Dest::Battlefield,
                tapped: false,
                controller: PlayerRef::OwnerOf(ObjRef::Target(0)),
            })),
            Effect::GainLife(PlayerSet::One(PlayerRef::You), power_of(0)),
        ],
        ..Default::default()
    };
    assert_eq!(
        compile(&b, &Subtypes::default()).err().as_deref(),
        Some("compile:target read after return")
    );
}

/// Issue #1429 item 31 guard (CR 400.7, 608.2h): a plain flicker that reads
/// `OwnerOf(Target(0))` only for the `Put` itself (no read after the return)
/// still compiles.
#[test]
fn plain_flicker_with_owner_of_still_compiles() {
    let b = Body {
        targets: vec![creature()],
        effects: vec![
            Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile),
            Effect::Library(Box::new(Library::Put {
                from: Chosen::Set(ObjSet::One(ObjRef::Target(0))),
                to: Dest::Battlefield,
                tapped: false,
                controller: PlayerRef::OwnerOf(ObjRef::Target(0)),
            })),
        ],
        ..Default::default()
    };
    assert!(compile(&b, &Subtypes::default()).is_ok());
}

/// Issue #1429 item 32 (CR 608.2h): `Cond::Is(Target(0), Filter::Tapped)`
/// after `Destroy(Target(0))` takes a prologue `LOAD r1, r0` copy and emits
/// `TEST` against `r1`, not the followed register `r0`.
#[test]
fn cond_is_after_destroy_reads_saved_target_copy() {
    let b = Body {
        targets: vec![creature()],
        effects: vec![
            Effect::Destroy(ObjSet::One(ObjRef::Target(0))),
            Effect::If {
                cond: Cond::Is(ObjRef::Target(0), Filter::Tapped),
                then: vec![Effect::GainLife(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(3),
                )],
                otherwise: Vec::new(),
            },
        ],
        ..Default::default()
    };
    assert_ops(
        &b,
        "LOAD r1, r0\nDESTROY r0\nTEST r2, #0, r1\nJUMP_IF r2, #5\nJUMP #6\n\
         GAIN_LIFE ctx.controller, #3",
    );
}

/// Issue #1613 (CR 700.2a): the modes of a choose-one spell exclude each
/// other, so a return in one mode does not taint a read in another.
#[test]
fn modal_arms_do_not_share_a_return() {
    let put = Effect::Library(Box::new(Library::Put {
        from: Chosen::Set(ObjSet::One(ObjRef::Target(0))),
        to: Dest::Battlefield,
        tapped: false,
        controller: PlayerRef::OwnerOf(ObjRef::Target(0)),
    }));
    let b = Body {
        targets: vec![creature()],
        effects: vec![Effect::Modal(Box::new(Modal {
            modes: vec![
                (
                    0,
                    vec![
                        Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile),
                        put,
                    ],
                ),
                (
                    0,
                    vec![Effect::GainLife(
                        PlayerSet::One(PlayerRef::You),
                        power_of(0),
                    )],
                ),
            ],
        }))],
        ..Default::default()
    };
    assert!(compile(&b, &Subtypes::default()).is_ok());
}

/// CR 608.2b, 608.2h: a target that left before the resolution has no last-known controller
/// here, so a second target "that creature's controller controls" refuses, unless the first
/// deals all the damage there is and nothing happens without it.
#[test]
fn a_target_of_an_earlier_targets_controller_refuses() {
    let second = Target {
        filter: Filter::Controller(Relation::ControllerOf(ObjRef::Target(0))),
        ..creature()
    };
    let by_first = Effect::DamageFrom {
        source: ObjRef::Target(0),
        to: Recipient::Objects(ObjSet::One(ObjRef::Target(1))),
        amount: power_of(0),
    };
    let gain = Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1));
    let got = |effects: Vec<Effect>| {
        let targets = vec![creature(), second.clone()];
        let b = Body {
            targets,
            effects,
            ..Default::default()
        };
        compile(&b, &Subtypes::default()).err()
    };
    assert_eq!(got(vec![by_first.clone()]), None);
    let want = "engine:target of an earlier target's controller";
    assert_eq!(got(vec![by_first, gain]).as_deref(), Some(want));
}

/// Issue #7670 (CR 400.7, 608.2c): "if it's still in the graveyard" after a move asks where the card
/// is now, so it reads the followed register and takes no copy; its tap status would take one.
#[test]
fn a_zone_test_after_a_move_follows_the_card() {
    let body = |f: Filter| Body {
        targets: vec![creature()],
        effects: vec![
            Effect::Destroy(ObjSet::One(ObjRef::Target(0))),
            Effect::If {
                cond: Cond::Is(ObjRef::Target(0), f),
                then: vec![Effect::Move(
                    ObjSet::One(ObjRef::Target(0)),
                    Destination::Exile,
                )],
                otherwise: Vec::new(),
            },
        ],
        ..Default::default()
    };
    let copies = |f: Filter| {
        let copy = assemble_text("LOAD r1, r0\nRET").expect("assembles");
        let c = compile(&body(f), &Subtypes::default()).expect("compiles");
        format!("{:?}", c.ops[0]) == format!("{:?}", copy[0])
    };
    assert!(!copies(Filter::Zone(Zone::Graveyard)));
    assert!(copies(Filter::Tapped));
}
