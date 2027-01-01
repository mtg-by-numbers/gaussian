//! Compiling `Library::ExileTop { player, n }` (CR 401.1, 406.1, 406.2, 608.2c):
//! moves the top `n` cards of `player`'s library to face-up exile in one batch
//! via `TAKE_TOP` + `MOVE_SET`, recording moved objects for `Moved` /
//! `MovedWhere` / `Sum(_, Moved)` result tracking.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::library::Library;
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::Value;
use gx_prog::op::{Arg, Instr, Opcode};

fn exile_top(player: PlayerRef, n: Value) -> Effect {
    Effect::Library(Box::new(Library::ExileTop { player, n }))
}

fn compile(effects: Vec<Effect>) -> Result<routine::Compiled, String> {
    routine::compile(
        &Body {
            targets: Vec::new(),
            effects,
            ..Default::default()
        },
        &Subtypes::default(),
    )
}

fn codes(c: &routine::Compiled) -> Vec<u16> {
    c.ops.iter().map(|o| o.code()).collect()
}

/// CR 401.1, 406.1, 406.2: a constant exile of the top N cards compiles to
/// `TAKE_TOP` + `MOVE_SET` to exile in library order with `Cause::Exile`.
#[test]
fn exile_top_constant_for_you_compiles_to_take_top_and_move_set() {
    let got = compile(vec![exile_top(PlayerRef::You, Value::Fixed(3))]).expect("compiles");
    let want = assemble_text("TAKE_TOP s0, ctx.controller, #3\nMOVE_SET s0, #4101, #3\nRET")
        .expect("assembles");
    assert_eq!(format!("{:?}", got.ops), format!("{:?}", want));
    assert!(got.library, "cards leave a library");
    assert_eq!(got.regs >> 4, 1, "one set register");
}

/// A zero count still compiles to the same pair (no-op at runtime).
#[test]
fn exile_top_zero_compiles() {
    let got = compile(vec![exile_top(PlayerRef::You, Value::Fixed(0))]).expect("compiles");
    let want = assemble_text("TAKE_TOP s0, ctx.controller, #0\nMOVE_SET s0, #4101, #3\nRET")
        .expect("assembles");
    assert_eq!(format!("{:?}", got.ops), format!("{:?}", want));
}

/// CR 115.1, 603.2: target player, active player, and trigger event subject
/// each resolve as the seat operand of `TAKE_TOP`.
#[test]
fn exile_top_other_players_compile() {
    let targeted = routine::compile(
        &Body {
            targets: vec![Target {
                kind: TargetKind::Player,
                filter: Filter::Any,
                players: Players::All,
            }],
            effects: vec![exile_top(PlayerRef::Target(0), Value::Fixed(2))],
            ..Default::default()
        },
        &Subtypes::default(),
    )
    .expect("target player compiles");
    let want =
        assemble_text("TAKE_TOP s0, r0, #2\nMOVE_SET s0, #4101, #3\nRET").expect("assembles");
    assert_eq!(targeted.targets, 1);
    assert_eq!(format!("{:?}", targeted.ops), format!("{:?}", want));

    let active = compile(vec![exile_top(PlayerRef::ActivePlayer, Value::Fixed(2))])
        .expect("active player compiles");
    let want_active = assemble_text("TAKE_TOP s0, ctx.active, #2\nMOVE_SET s0, #4101, #3\nRET")
        .expect("assembles");
    assert_eq!(format!("{:?}", active.ops), format!("{:?}", want_active));

    let trig = routine::compile_trigger(
        &Body {
            targets: Vec::new(),
            effects: vec![exile_top(PlayerRef::EventSubject, Value::Fixed(2))],
            ..Default::default()
        },
        &Subtypes::default(),
        Zone::Graveyard,
    )
    .expect("event subject compiles");
    let want_trig = assemble_text("TAKE_TOP s0, ctx.event_a, #2\nMOVE_SET s0, #4101, #3\nRET")
        .expect("assembles");
    assert!(trig.reads_event_subject);
    assert_eq!(format!("{:?}", trig.ops), format!("{:?}", want_trig));
}

/// CR 107.3: X, `EventAmount`, and object counts compile as the count operand.
#[test]
fn exile_top_computed_counts_compile() {
    let x = compile(vec![exile_top(PlayerRef::You, Value::X)]).expect("X compiles");
    let want_x = assemble_text("TAKE_TOP s0, ctx.controller, ctx.x\nMOVE_SET s0, #4101, #3\nRET")
        .expect("assembles");
    assert!(x.x, "reads ctx.x");
    assert_eq!(format!("{:?}", x.ops), format!("{:?}", want_x));

    let ev = compile(vec![exile_top(
        PlayerRef::You,
        Value::Expr(Box::new(Expr::EventAmount)),
    )])
    .expect("EventAmount compiles");
    let want_ev =
        assemble_text("TAKE_TOP s0, ctx.controller, ctx.event_n\nMOVE_SET s0, #4101, #3\nRET")
            .expect("assembles");
    assert_eq!(format!("{:?}", ev.ops), format!("{:?}", want_ev));

    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Creature),
    };
    let counted = compile(vec![exile_top(PlayerRef::You, Value::Count(Box::new(set)))])
        .expect("Count compiles");
    let k = codes(&counted);
    let count_op = Opcode::Count as u16;
    let take_op = Opcode::TakeTop as u16;
    let move_op = Opcode::MoveSet as u16;
    let c_pos = k.iter().position(|&x| x == count_op).expect("COUNT");
    let t_pos = k.iter().position(|&x| x == take_op).expect("TAKE_TOP");
    let m_pos = k.iter().position(|&x| x == move_op).expect("MOVE_SET");
    assert!(c_pos < t_pos && t_pos < m_pos, "{k:?}");
    assert!(
        counted.regs & 0x0f >= 1,
        "scalar reg counted: {:#x}",
        counted.regs
    );
}

/// CR 608.2c, 400.7j: `Moved(0)`, `MovedWhere(0, f)`, and `Sum(ManaValue, Moved(0))`
/// read the set register that `MOVE_SET` populated with exiled cards.
#[test]
fn exile_top_result_tracking_counts_and_sums_exiled_cards() {
    let count_all = compile(vec![
        exile_top(PlayerRef::You, Value::Fixed(3)),
        Effect::LoseLife(
            PlayerSet::One(PlayerRef::You),
            Value::Count(Box::new(ObjSet::Moved(0))),
        ),
    ])
    .expect("Count(Moved(0)) compiles");
    let want_count = assemble_text("COUNT_SET r0, s0, #1\nRET").expect("assembles");
    assert_eq!(
        format!("{:?}", count_all.ops[2]),
        format!("{:?}", want_count[0])
    );

    let count_creatures = compile(vec![
        exile_top(PlayerRef::You, Value::Fixed(3)),
        Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Count(Box::new(ObjSet::MovedWhere(
                0,
                Box::new(Filter::Type(CardType::Creature)),
            ))),
        ),
    ])
    .expect("Count(MovedWhere) compiles");
    let k = codes(&count_creatures);
    let mv = k
        .iter()
        .position(|&x| x == Opcode::MoveSet as u16)
        .expect("MOVE_SET");
    let test = k
        .iter()
        .position(|&x| x == Opcode::Test as u16)
        .expect("TEST");
    assert!(mv < test, "{k:?}");

    let sum_mv = compile(vec![
        exile_top(PlayerRef::You, Value::Fixed(3)),
        Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Expr(Box::new(Expr::Sum(Prop::ManaValue, ObjSet::Moved(0)))),
        ),
    ])
    .expect("Sum(ManaValue, Moved(0)) compiles");
    let k = codes(&sum_mv);
    let mv = k
        .iter()
        .position(|&x| x == Opcode::MoveSet as u16)
        .expect("MOVE_SET");
    let get = k
        .iter()
        .position(|&x| x == Opcode::Get as u16)
        .expect("GET");
    assert!(mv < get, "reads mana value of cards that reached exile: {k:?}");
}

/// Two `ExileTop` effects take distinct set registers, and an `ExileTop` after
/// a `Search` does not clobber the search's found set in `s0`.
#[test]
fn exile_top_allocates_distinct_set_registers() {
    let two = compile(vec![
        exile_top(PlayerRef::You, Value::Fixed(2)),
        exile_top(PlayerRef::You, Value::Fixed(3)),
        Effect::LoseLife(
            PlayerSet::One(PlayerRef::You),
            Value::Count(Box::new(ObjSet::Moved(0))),
        ),
        Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Count(Box::new(ObjSet::Moved(1))),
        ),
    ])
    .expect("two exile tops compile");
    assert_eq!(two.regs >> 4, 2, "two set registers");
    let counts: Vec<_> = two
        .ops
        .iter()
        .filter(|o| o.code() == Opcode::CountSet as u16)
        .collect();
    assert_eq!(counts.len(), 2);
    assert_eq!(counts[0].b, 0, "first reads s0");
    assert_eq!(counts[1].b, 1, "second reads s1");

    let after_search = compile(vec![
        Effect::Library(Box::new(Library::Search {
            searcher: PlayerRef::You,
            owner: PlayerRef::You,
            filter: Filter::Any,
            max: 1,
            exact: false,
            into: 0,
        })),
        exile_top(PlayerRef::You, Value::Fixed(1)),
    ])
    .expect("exile top after search compiles");
    assert_eq!(after_search.regs >> 4, 2, "s0 for search, s1 for exile top");
}

/// CR 101.4, 608.2c: `ExileTop` inside `ForEachPlayer` binds the loop seat.
#[test]
fn exile_top_inside_for_each_player_compiles() {
    let got = compile(vec![Effect::ForEachPlayer(Box::new(ForEach {
        binding: 0,
        seats: Seats::All,
        body: vec![exile_top(PlayerRef::Bound(0), Value::Fixed(2))],
    }))])
    .expect("ForEachPlayer(ExileTop) compiles");
    let k = codes(&got);
    assert!(k.contains(&(Opcode::ForEachSeat as u16)), "{k:?}");
    assert!(k.contains(&(Opcode::TakeTop as u16)), "{k:?}");
    assert!(k.contains(&(Opcode::MoveSet as u16)), "{k:?}");
    assert!(got.library);
}

/// CR 406.1, 608.2c, 611.2a: reading `ObjRef::Exiled(0)` after a single-card
/// `ExileTop` captures the exiled card into a pinned register and encodes
/// `MayPlayUntil`'s window; reading it before any exile refuses.
#[test]
fn exiled_result_register_and_may_play_until() {
    use gx_ir::filter::{CardType, ObjRef};
    use gx_ir::flow::Cond;
    use gx_ir::library::PlayUntil;

    let ok = compile(vec![
        exile_top(PlayerRef::You, Value::Fixed(1)),
        Effect::If {
            cond: Cond::Is(
                ObjRef::Exiled(0),
                Filter::Not(Box::new(Filter::Type(CardType::Land))),
            ),
            then: vec![Effect::Library(Box::new(Library::MayPlayUntil {
                card: ObjRef::Exiled(0),
                until: PlayUntil::EndOfYourNextTurn,
                cast_only: true,
            }))],
            otherwise: vec![],
        },
    ])
    .expect("Exiled(0) + MayPlayUntil compiles");
    let play = ok
        .ops
        .iter()
        .find(|o| o.code() == Opcode::Permit as u16)
        .expect("PERMIT emitted");
    assert!(matches!(Instr::decode(*play).expect("decodes").args[2], Arg::Imm(0)));
    let row = &ok.permits[0];
    assert_eq!((row.until, row.cast_only), (gx_prog::side::until::END_OF_YOUR_NEXT_TURN, true));

    let err = compile(vec![Effect::Library(Box::new(Library::MayPlayUntil {
        card: ObjRef::Exiled(0),
        until: PlayUntil::ThisTurn,
        cast_only: true,
    }))])
    .expect_err("reading Exiled(0) before any ExileTop refuses");
    assert_eq!(err, "compile:exiled object before its exile");
}

/// Negative counts, counts with bit 15 set, and mana abilities refuse by name.
#[test]
fn exile_top_refuses_invalid_shapes() {
    assert_eq!(
        compile(vec![exile_top(PlayerRef::You, Value::Fixed(-1))]).expect_err("negative"),
        "engine:exile top amount"
    );
    assert_eq!(
        compile(vec![exile_top(PlayerRef::You, Value::Fixed(0x8000))]).expect_err("bit 15"),
        "engine:exile top amount"
    );
    assert_eq!(
        compile(vec![
            Effect::AddMana(vec![(gx_ir::effect::Mana::R, 1)]),
            exile_top(PlayerRef::You, Value::Fixed(1)),
        ])
        .expect_err("mana ability"),
        "engine:exile top in a mana ability"
    );
}
