//! Compiling a sacrifice by one named player (CR 701.21a): `SacrificeN` with
//! `PlayerSet::One(p)` packs `seat | n << 8` into a register with `ADD`, and
//! `Sacrifice { One(You), one: false }` over a set that already requires
//! `Controller(You)` is the batch loop of the `All` arm. Any other player, or
//! a set without that atom, still refuses by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};

fn battlefield(filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    }
}

fn creatures() -> ObjSet {
    battlefield(Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Type(CardType::Creature),
    ]))
}

fn my_creatures() -> ObjSet {
    battlefield(Filter::AllOf(vec![
        Filter::Permanent,
        Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
        ]),
    ]))
}

fn player_target() -> Target {
    Target {
        kind: TargetKind::Player,
        filter: Filter::Any,
        players: Players::All,
    }
}

fn assert_ops(body: &Body, expect: &str) {
    let compiled = routine::compile(body, &Subtypes::default()).expect("compiles");
    let want = assemble_text(&format!("{expect}\nRET")).expect("expected text assembles");
    assert_eq!(
        format!("{:?}", compiled.ops),
        format!("{want:?}"),
        "{expect}"
    );
}

fn refusal(body: &Body) -> Option<String> {
    routine::compile(body, &Subtypes::default()).err()
}

fn sacrifice_n(players: PlayerSet, count: u8, targets: Vec<Target>) -> Body {
    Body {
        targets,
        effects: vec![Effect::SacrificeN {
            players,
            set: creatures(),
            count,
        }],
        ..Default::default()
    }
}

/// CR 701.21a: "You sacrifice three creatures" packs the count above the seat.
#[test]
fn you_sacrifice_n_packs_the_count_above_the_seat() {
    assert_ops(
        &sacrifice_n(PlayerSet::One(PlayerRef::You), 3, Vec::new()),
        "ADD r0, ctx.controller, #768\nCHOOSE_OBJ r0, #0, r0\nMOVE_SET s0, #3, #2",
    );
}

/// CR 701.21a: a targeted player sacrifices two.
#[test]
fn a_target_player_sacrifices_n_packs_the_count_above_the_seat() {
    assert_ops(
        &sacrifice_n(
            PlayerSet::One(PlayerRef::Target(0)),
            2,
            vec![player_target()],
        ),
        "ADD r1, r0, #512\nCHOOSE_OBJ r0, #0, r1\nMOVE_SET s0, #3, #2",
    );
}

/// CR 701.21a, 603.7c: the event's player sacrifices two.
#[test]
fn the_event_subject_sacrifices_n() {
    let body = sacrifice_n(PlayerSet::One(PlayerRef::EventSubject), 2, Vec::new());
    let got = refusal(&body);
    assert_ne!(got.as_deref(), Some("engine:sacrifice players"), "{got:?}");
}

/// A single pick stays the bare seat; other player sets stay refused.
#[test]
fn other_counted_players_still_refuse_by_name() {
    let opp = sacrifice_n(
        PlayerSet::Opponents(PlayerRef::Target(0)),
        2,
        vec![player_target()],
    );
    assert_eq!(refusal(&opp).as_deref(), Some("engine:sacrifice players"));
    let big = sacrifice_n(PlayerSet::One(PlayerRef::You), 128, Vec::new());
    assert_eq!(refusal(&big).as_deref(), Some("engine:sacrifice players"));
}

/// CR 701.21a: "Sacrifice all creatures you control" is the batch loop,
/// since every matched permanent is the sacrificer's.
#[test]
fn you_sacrifice_all_you_control_is_the_batch_loop() {
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::You),
            set: my_creatures(),
            one: false,
        }],
        ..Default::default()
    };
    assert_ops(
        &body,
        "BATCH_OPEN\nFOR_EACH_OBJ r0, #0, #4\nMOVE r0, #3, #2\nNEXT #1\nBATCH_CLOSE",
    );
}

/// Without the controller atom, or for another player, the refusal stays.
#[test]
fn a_sacrifice_all_without_the_controller_atom_still_refuses() {
    let loose = Body {
        targets: Vec::new(),
        effects: vec![Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::You),
            set: creatures(),
            one: false,
        }],
        ..Default::default()
    };
    assert_eq!(refusal(&loose).as_deref(), Some("engine:sacrifice players"));
    let other = Body {
        targets: vec![player_target()],
        effects: vec![Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::Target(0)),
            set: my_creatures(),
            one: false,
        }],
        ..Default::default()
    };
    assert_eq!(refusal(&other).as_deref(), Some("engine:sacrifice players"));
    // "Controller(You)" under AnyOf does not bind every member.
    let any = Body {
        targets: Vec::new(),
        effects: vec![Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::You),
            set: battlefield(Filter::AnyOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Controller(Relation::You),
            ])),
            one: false,
        }],
        ..Default::default()
    };
    assert_eq!(refusal(&any).as_deref(), Some("engine:sacrifice players"));
}

fn dynamic_sac(by: PlayerRef) -> Effect {
    use gx_ir::effect::{KEPT, Pick};
    use gx_ir::flow::Cond;
    use gx_ir::value::Value;
    Effect::If {
        cond: Cond::All(vec![]),
        then: vec![
            Effect::Pick(Box::new(Pick {
                by,
                from: creatures(),
                n: Some(Value::X),
                up_to: false,
                also: Vec::new(),
                share: gx_ir::effect::Share::Apart,
                whole: None,
at_random: false,
                rule: None,
                keep: KEPT + 63,
                rest: None,
                each: None,
                pile: false,
                votes: false,
            })),
            Effect::Sacrifice {
                players: PlayerSet::One(by),
                set: ObjSet::Moved(KEPT + 63),
                one: false,
            },
        ],
        otherwise: vec![],
    }
}

/// CR 101.4: a single-step `ForEachPlayer` dynamic sacrifice gathers every
/// seat's pick before sacrificing; a multi-step loop containing one refuses
/// rather than sacrificing seat by seat.
#[test]
fn dynamic_sacrifice_inside_multi_step_loop_refuses() {
    use gx_ir::players::{ForEach, Seats};
    use gx_ir::value::Value;
    let one_step = Body {
        effects: vec![Effect::ForEachPlayer(Box::new(ForEach {
            binding: 7,
            seats: Seats::All,
            body: vec![dynamic_sac(PlayerRef::Bound(7))],
        }))],
        ..Default::default()
    };
    assert!(routine::compile(&one_step, &Subtypes::default()).is_ok());

    let multi_step = Body {
        effects: vec![Effect::ForEachPlayer(Box::new(ForEach {
            binding: 7,
            seats: Seats::All,
            body: vec![
                dynamic_sac(PlayerRef::Bound(7)),
                Effect::Draw(PlayerSet::One(PlayerRef::Bound(7)), Value::Fixed(1)),
            ],
        }))],
        ..Default::default()
    };
    assert_eq!(
        refusal(&multi_step).as_deref(),
        Some("engine:sacrifice choice in a loop")
    );
}
