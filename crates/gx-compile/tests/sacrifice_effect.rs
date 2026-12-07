//! Compiling `Effect::Sacrifice` (CR 701.21a, 101.4):
//! - `one`, `PlayerSet::All`: `LOAD rK, #255`, `CHOOSE_OBJ r0, #f, rK`, `MOVE_SET s0, #3, #2`;
//! - `one`, `PlayerSet::One(p)`: `CHOOSE_OBJ r0, #f, <seat>`, `MOVE_SET s0, #3, #2`;
//! - a `one` sacrifice after a line that names `s0` uses the next free set register;
//! - not `one`, `PlayerSet::All`: `FOR_EACH_OBJ` loop of `MOVE r, #3, #2` in one batch.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::effect::{Body, Effect, Mana, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::library::Library;

fn creatures_on_battlefield() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)]),
    }
}

fn assert_ops(body: &Body, expect: &str, expect_sets: u8) {
    let compiled = routine::compile(body, &Subtypes::default()).expect("compiles");
    let want = assemble_text(&format!("{expect}\nRET")).expect("expected text assembles");
    assert_eq!(
        format!("{:?}", compiled.ops),
        format!("{want:?}"),
        "{expect}"
    );
    assert_eq!(compiled.regs >> 4, expect_sets, "set register count");
}

/// CR 701.21a, 101.4: "Each player sacrifices a creature."
#[test]
fn each_player_sacrifices_one_compiles_to_all_seats_choose_and_move_set() {
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Sacrifice {
            players: PlayerSet::All,
            set: creatures_on_battlefield(),
            one: true,
        }],
        ..Default::default()
    };
    assert_ops(
        &body,
        "LOAD r0, #255\nCHOOSE_OBJ r0, #0, r0\nMOVE_SET s0, #3, #2",
        1,
    );
}

/// CR 701.21a: "Target player sacrifices a creature" and "You sacrifice a creature."
#[test]
fn one_player_sacrifices_one_compiles_to_seat_choose_and_move_set() {
    let target_body = Body {
        targets: vec![Target {
            kind: TargetKind::Player,
            filter: Filter::Any,
            players: Players::All,
        }],
        effects: vec![Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::Target(0)),
            set: creatures_on_battlefield(),
            one: true,
        }],
        ..Default::default()
    };
    assert_ops(
        &target_body,
        "CHOOSE_OBJ r0, #0, r0\nMOVE_SET s0, #3, #2",
        1,
    );

    let you_body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::You),
            set: creatures_on_battlefield(),
            one: true,
        }],
        ..Default::default()
    };
    assert_ops(
        &you_body,
        "CHOOSE_OBJ r0, #0, ctx.controller\nMOVE_SET s0, #3, #2",
        1,
    );
}

/// CR 701.21a: "Each player sacrifices all creatures they control."
#[test]
fn each_player_sacrifices_all_compiles_to_batched_move_cause_sacrifice() {
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Sacrifice {
            players: PlayerSet::All,
            set: creatures_on_battlefield(),
            one: false,
        }],
        ..Default::default()
    };
    assert_ops(
        &body,
        "BATCH_OPEN\nFOR_EACH_OBJ r0, #0, #4\nMOVE r0, #3, #2\nNEXT #1\nBATCH_CLOSE",
        0,
    );
}

/// Refused player sets, mana ability, open batch, and set register conflict.
#[test]
fn refused_sacrifice_shapes_report_named_reasons() {
    let compile_err = |b: &Body| routine::compile(b, &Subtypes::default()).err();

    let all_one_player = Body {
        targets: Vec::new(),
        effects: vec![Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::You),
            set: creatures_on_battlefield(),
            one: false,
        }],
        ..Default::default()
    };
    assert_eq!(
        compile_err(&all_one_player).as_deref(),
        Some("engine:sacrifice players")
    );

    let all_opponents = Body {
        targets: Vec::new(),
        effects: vec![Effect::Sacrifice {
            players: PlayerSet::Opponents(PlayerRef::You),
            set: creatures_on_battlefield(),
            one: false,
        }],
        ..Default::default()
    };
    assert_eq!(
        compile_err(&all_opponents).as_deref(),
        Some("engine:sacrifice players")
    );

    let one_opponents_target = Body {
        targets: vec![Target {
            kind: TargetKind::Player,
            filter: Filter::Any,
            players: Players::All,
        }],
        effects: vec![Effect::Sacrifice {
            players: PlayerSet::Opponents(PlayerRef::Target(0)),
            set: creatures_on_battlefield(),
            one: true,
        }],
        ..Default::default()
    };
    assert_eq!(
        compile_err(&one_opponents_target).as_deref(),
        Some("engine:sacrifice players")
    );

    let in_mana = Body {
        targets: Vec::new(),
        effects: vec![
            Effect::AddMana(vec![(Mana::B, 1)]),
            Effect::Sacrifice {
                players: PlayerSet::All,
                set: creatures_on_battlefield(),
                one: true,
            },
        ],
        ..Default::default()
    };
    assert_eq!(
        compile_err(&in_mana).as_deref(),
        Some("engine:sacrifice in a mana ability")
    );

    let in_batch = Body {
        targets: Vec::new(),
        effects: vec![Effect::If {
            cond: Cond::OnEvent(Box::new(Cond::All(Vec::new()))),
            then: vec![
                Effect::Destroy(ObjSet::One(ObjRef::Source)),
                Effect::Sacrifice {
                    players: PlayerSet::All,
                    set: creatures_on_battlefield(),
                    one: true,
                },
            ],
            otherwise: Vec::new(),
        }],
        ..Default::default()
    };
    assert_eq!(
        compile_err(&in_batch).as_deref(),
        Some("engine:sacrifice choice in a batch")
    );
}

/// CR 608.2c, 701.21a: two sacrifices in one routine ("each player
/// sacrifices a creature, then each player sacrifices a land") each take
/// their own set register, so the second never reads the first's picks (the
/// seat operand's scratch register is free again after the first choice).
#[test]
fn a_second_sacrifice_takes_the_next_set_register() {
    let lands = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Land)]),
    };
    let body = Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Sacrifice {
                players: PlayerSet::All,
                set: creatures_on_battlefield(),
                one: true,
            },
            Effect::Sacrifice {
                players: PlayerSet::All,
                set: lands,
                one: true,
            },
        ],
        ..Default::default()
    };
    assert_ops(
        &body,
        "LOAD r0, #255\nCHOOSE_OBJ r0, #0, r0\nMOVE_SET s0, #3, #2\n\
         LOAD r0, #255\nCHOOSE_OBJ r1, #10, r0\nMOVE_SET s1, #3, #2",
        2,
    );
}

/// A search writes `s0` (CR 701.23): the sacrifice after it takes `s1`.
#[test]
fn a_sacrifice_after_a_search_takes_another_set_register() {
    let body = Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Library(Box::new(Library::Search {
                searcher: PlayerRef::You,
                owner: PlayerRef::You,
                filter: Filter::Any,
                max: 1,
                exact: false,
                into: 0,
            })),
            Effect::Sacrifice {
                players: PlayerSet::All,
                set: creatures_on_battlefield(),
                one: true,
            },
        ],
        ..Default::default()
    };
    let c = routine::compile(&body, &Subtypes::default()).expect("compiles");
    assert_eq!(c.regs >> 4, 2, "s0 for the search, s1 for the picks");
}

/// CR 701.21a, 400.7: "sacrifice this" moves the source to its owner's
/// graveyard only while the ability's controller controls it; a source that
/// left is a new object, whose dead read skips the move.
#[test]
fn sacrifice_this_moves_the_source_under_a_control_guard() {
    let body = |players| Body {
        targets: Vec::new(),
        effects: vec![Effect::Sacrifice {
            players,
            set: ObjSet::One(ObjRef::Source),
            one: false,
        }],
        ..Default::default()
    };
    let ctl = gx_prog::filter::prop::CONTROLLER;
    assert_ops(
        &body(PlayerSet::One(PlayerRef::You)),
        &format!(
            "GET r0, ctx.self, #{ctl}\nEQ r0, r0, ctx.controller\nJUMP_IF r0, #4\nJUMP #5\n\
             MOVE ctx.self, #3, #2"
        ),
        0,
    );
    let e = routine::compile(&body(PlayerSet::All), &Subtypes::default()).unwrap_err();
    assert_eq!(e, "engine:sacrifice players");
}
