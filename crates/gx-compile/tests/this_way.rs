//! Compiling "for each creature sacrificed (destroyed) this way" (CR 608.2c,
//! 400.7j): `ObjSet::Moved(i)` counted as `COUNT_SET` over the set register the
//! move of effect `i` left. A sacrifice already fills `s0` through `MOVE_SET`;
//! a destroy a later instruction counts is compiled through the set path
//! (`MOVE_SET .., #3, #1`, which spares an indestructible member); any other
//! destroy keeps today's batch loop.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Counter, Destination, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value;
use gx_prog::filter::prop;

fn creatures(filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    }
}

fn body(effects: Vec<Effect>) -> Body {
    Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    }
}

fn moved(i: u8) -> Value {
    Value::Count(Box::new(ObjSet::Moved(i)))
}

/// "Each opponent sacrifices a creature."
fn sacrifice() -> Effect {
    Effect::Sacrifice {
        players: PlayerSet::Opponents(PlayerRef::You),
        set: creatures(Filter::Type(CardType::Creature)),
        one: true,
    }
}

/// "Destroy all creatures with flying."
fn destroy() -> Effect {
    Effect::Destroy(creatures(Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Keyword(Keyword::Flying),
    ])))
}

/// "Create a token for each (n)": `count` tokens for the controller.
fn tokens(count: Value) -> Effect {
    Effect::CreateTokens(Box::new(CreateTokens {
        count,
        who: PlayerRef::You,
        face: TokenFace::default(),
    }))
}

/// "Put a +1/+1 counter on this for each (n)".
fn counters(count: Value) -> Effect {
    Effect::AddCounters {
        on: ObjSet::One(ObjRef::Source),
        counter: Counter::PlusOne,
        count,
    }
}

fn compile(effects: Vec<Effect>) -> Result<routine::Compiled, String> {
    routine::compile(&body(effects), &Subtypes::default())
}

fn text(c: &routine::Compiled) -> String {
    format!("{:?}", c.ops)
}

/// CR 608.2c, 400.7j: the token count reads the set the sacrifice left in `s0`.
#[test]
fn a_sacrifice_count_reads_the_sacrificed_set() {
    let got = compile(vec![sacrifice(), tokens(moved(0))]).expect("compiles");
    let own = compile(vec![sacrifice()]).expect("a sacrifice alone compiles");
    // The sacrifice's own three ops are untouched; `COUNT_SET r0, s0, #1` follows.
    assert_eq!(
        format!("{:?}", &got.ops[..3]),
        format!("{:?}", &own.ops[..3])
    );
    let want = assemble_text("COUNT_SET r0, s0, #1\nRET").expect("assembles");
    assert_eq!(format!("{:?}", got.ops[3]), format!("{:?}", want[0]));
    assert_eq!(got.regs >> 4, 1, "one set register");
}

/// CR 608.2c, 701.8a: "destroy all creatures with flying; a counter for each
/// destroyed this way" compiles the destroy through the set path.
#[test]
fn a_destroy_count_goes_through_the_set_path() {
    let got = compile(vec![destroy(), counters(moved(0))]).expect("compiles");
    let f = got.ops.iter().filter(|o| o.code() == 0x07).count();
    assert_eq!(f, 1, "one loop filling the set: {}", text(&got));
    let kinds: Vec<u16> = got.ops.iter().map(|o| o.code()).collect();
    // MOVE_SET (destroy cause) precedes the COUNT_SET that reads it.
    let mv = kinds.iter().position(|&k| k == 0x56).expect("a MOVE_SET");
    let ct = kinds.iter().position(|&k| k == 0x2E).expect("a COUNT_SET");
    assert!(mv < ct, "{kinds:?}");
}

/// The destroy no later instruction counts keeps today's batch loop.
#[test]
fn a_destroy_nothing_counts_is_unchanged() {
    let got = compile(vec![destroy(), counters(Value::Fixed(1))]).expect("compiles");
    assert!(
        got.ops.iter().all(|o| o.code() != 0x2E && o.code() != 0x56),
        "{}",
        text(&got)
    );
}

/// A count of what no earlier effect moved refuses by name.
#[test]
fn a_count_with_no_mover_refuses() {
    for e in [
        compile(vec![sacrifice(), tokens(moved(1))]),
        compile(vec![counters(moved(0))]),
    ] {
        assert_eq!(e.expect_err("refuses"), "compile:this way set");
    }
}

/// An instruction that acts on what an earlier one moved walks that set (CR 608.2c, 400.7j).
#[test]
fn an_instruction_acts_on_the_moved_set() {
    let got = compile(vec![sacrifice(), Effect::Destroy(ObjSet::Moved(0))]).expect("compiles");
    let kinds: Vec<u16> = got.ops.iter().map(|o| o.code()).collect();
    let filled = kinds.iter().position(|&k| k == 0x56).expect("a MOVE_SET");
    assert!(
        kinds.iter().skip(filled).any(|&k| k == 0x42),
        "one step for each object moved: {}",
        text(&got)
    );
}

/// A second sacrifice takes the next set register, so effect 0's set stays
/// intact and its count still reads it.
#[test]
fn a_later_sacrifice_takes_the_next_set_register() {
    let c = compile(vec![sacrifice(), sacrifice(), tokens(moved(0))]).expect("compiles");
    assert_eq!(c.regs >> 4, 2, "two set registers");
    let counts: Vec<_> = c.ops.iter().filter(|o| o.code() == 0x2E).collect();
    assert_eq!(counts.len(), 1);
    assert_eq!(counts[0].b, 0, "it reads s0, effect 0's set");
}

/// A later collect of the tokens just made would empty the register: `s0` is
/// named first, so the sacrifice keeps `s1` and the read still finds its set
/// (CR 608.2c).
#[test]
fn a_set_read_past_a_collected_creation_keeps_its_own_register() {
    let made = Effect::AddCounters {
        on: ObjSet::Created(1),
        counter: Counter::PlusOne,
        count: moved(0),
    };
    let got = compile(vec![sacrifice(), tokens(Value::Fixed(1)), made]).expect("compiles");
    let counts: Vec<_> = got.ops.iter().filter(|o| o.code() == 0x2E).collect();
    assert_eq!(counts.len(), 1, "{}", text(&got));
    assert_eq!(counts[0].b, 1, "it reads s1, the sacrifice's set: {}", text(&got));
}

/// "Sacrifice a creature" by one player (`who`), one pick.
fn sacrifice_by(who: PlayerSet) -> Effect {
    Effect::Sacrifice {
        players: who,
        set: creatures(Filter::Type(CardType::Creature)),
        one: true,
    }
}

/// "You gain life equal to that creature's `p`".
fn gain_equal(p: Prop, k: u8) -> Effect {
    Effect::GainLife(
        PlayerSet::One(PlayerRef::You),
        Value::Expr(Box::new(Expr::Sum(p, ObjSet::Moved(k)))),
    )
}

/// CR 608.2h: "sacrifice a creature. You gain life equal to that creature's
/// toughness" reads the toughness between the choice and the move, so the
/// sacrificed creature is read as it last existed on the battlefield.
#[test]
fn that_creatures_toughness_is_read_before_the_move() {
    let got = compile(vec![
        sacrifice_by(PlayerSet::One(PlayerRef::You)),
        gain_equal(Prop::Toughness, 0),
    ])
    .expect("compiles");
    let kinds: Vec<u16> = got.ops.iter().map(|o| o.code()).collect();
    let choose = assemble_text("CHOOSE_OBJ r0, #0, ctx.controller").expect("assembles")[0].code();
    let want = assemble_text(
        "LOAD r1, #0\nFOR_EACH_IN r0, s0, #5\nGET r1, r0, #2\nNEXT #2\nMOVE_SET s0, #3, #2",
    )
    .expect("assembles");
    let at = kinds
        .iter()
        .position(|&k| k == choose)
        .expect("a CHOOSE_OBJ");
    assert_eq!(
        format!("{:?}", &got.ops[at + 1..at + 6]),
        format!("{:?}", &want[..5]),
        "{}",
        text(&got)
    );
}

/// The capture is made only for the property read; a body that only counts
/// the set keeps its ops.
#[test]
fn a_count_alone_takes_no_capture() {
    let got = compile(vec![
        sacrifice_by(PlayerSet::One(PlayerRef::You)),
        tokens(moved(0)),
    ])
    .expect("compiles");
    let each_in = assemble_text("FOR_EACH_IN r2, s0, #6").expect("assembles")[0].code();
    assert!(
        got.ops.iter().all(|o| o.code() != each_in),
        "{}",
        text(&got)
    );
}

/// "Exile target creature" / "return target creature to its owner's hand".
fn move_target(d: Destination) -> Effect {
    Effect::Move(ObjSet::One(ObjRef::Target(0)), d)
}

fn targeted(effects: Vec<Effect>) -> Result<routine::Compiled, String> {
    let targets = vec![Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    }];
    routine::compile(
        &Body {
            targets,
            effects,
            ..Default::default()
        },
        &Subtypes::default(),
    )
}

fn codes(c: &routine::Compiled) -> Vec<u16> {
    c.ops.iter().map(|o| o.code()).collect()
}

/// CR 608.2c, 608.2h: "exile target creature; you gain life equal to its
/// power" reads the power before the move and moves through `MOVE_SET`.
#[test]
fn a_move_that_is_read_goes_through_the_set_path() {
    let got = targeted(vec![
        move_target(Destination::Exile),
        gain_equal(Prop::Power, 0),
    ])
    .expect("compiles");
    let kinds = codes(&got);
    let get = assemble_text("GET r1, r0, #1").expect("assembles")[0].code();
    let mv = kinds.iter().position(|&k| k == 0x56).expect("a MOVE_SET");
    let at = kinds.iter().position(|&k| k == get).expect("a GET");
    assert!(at < mv, "the power is read before the move: {}", text(&got));
    let want = assemble_text("MOVE_SET s0, #5, #3").expect("assembles");
    assert_eq!(format!("{:?}", got.ops[mv]), format!("{:?}", want[0]));
}

/// A count of what a move made also reads its set; the move to hand and to the graveyard name their zones. Of
/// permanents that go to a hand the set gathers one card each (`op::ONE_FOR_EACH`; CR 713.8e, 731.3).
#[test]
fn a_moved_count_reads_the_set() {
    for (d, line) in [
        (Destination::Hand, "MOVE_SET s0, #1, #8192"),
        (Destination::Graveyard, "MOVE_SET s0, #3, #0"),
        (Destination::LibraryBottom, "MOVE_SET s0, #256, #0"),
    ] {
        let got = targeted(vec![move_target(d), tokens(moved(0))]).expect("compiles");
        let want = assemble_text(line).expect("assembles");
        assert!(
            got.ops
                .iter()
                .any(|o| format!("{o:?}") == format!("{:?}", want[0])),
            "{}",
            text(&got)
        );
        assert!(codes(&got).contains(&0x2E), "a COUNT_SET: {}", text(&got));
    }
}

/// A move nothing reads keeps its per-object op; a read of a move to a place
/// `MOVE_SET` cannot put refuses by name.
#[test]
fn an_unread_move_is_unchanged_and_a_shuffle_refuses() {
    let got = targeted(vec![
        move_target(Destination::Exile),
        tokens(Value::Fixed(1)),
    ])
    .expect("compiles");
    assert!(!codes(&got).contains(&0x56), "{}", text(&got));
    for d in [Destination::LibraryFromTop(3), Destination::LibraryShuffled] {
        let e = targeted(vec![move_target(d), tokens(moved(0))]);
        assert_eq!(e.expect_err("refuses"), "compile:this way set");
    }
}

/// CR 608.2c, 608.2h: "exile all creatures; you gain life equal to their total
/// power" sums the power of every member as it last existed, before the move.
#[test]
fn a_property_of_a_moved_group_is_summed_before_the_move() {
    let got = compile(vec![
        Effect::Move(
            creatures(Filter::Type(CardType::Creature)),
            Destination::Exile,
        ),
        gain_equal(Prop::Power, 0),
    ])
    .expect("compiles");
    let kinds = codes(&got);
    let add = assemble_text("ADD r2, r2, r3").expect("assembles")[0].code();
    let mv = kinds.iter().position(|&k| k == 0x56).expect("a MOVE_SET");
    let at = kinds.iter().position(|&k| k == add).expect("an ADD");
    assert!(at < mv, "the sum is made before the move: {}", text(&got));
}

/// A single target still reads with a plain `GET` and no sum.
#[test]
fn a_single_moved_object_takes_no_sum() {
    let got = targeted(vec![
        move_target(Destination::Exile),
        gain_equal(Prop::Power, 0),
    ])
    .expect("compiles");
    let add = assemble_text("ADD r2, r2, r3").expect("assembles")[0].code();
    assert!(!codes(&got).contains(&add), "{}", text(&got));
}

/// Several choosers make several members: the read is their total, each
/// power added before the move (CR 608.2h); a destroy's total is folded after
/// the move over the members it destroyed; a read of what no sacrifice moved
/// refuses.
#[test]
fn a_property_of_several_sacrifices_is_their_total_and_of_none_refuses() {
    let add = assemble_text("ADD r2, r2, r3").expect("assembles")[0].code();
    let several = compile(vec![sacrifice(), gain_equal(Prop::Power, 0)]).expect("compiles");
    assert!(codes(&several).contains(&add), "{}", text(&several));
    let destroyed = compile(vec![destroy(), gain_equal(Prop::Power, 0)]).expect("compiles");
    // `MOVE_SET` (0x56) keeps each member's image (cause bit 8); the fold reads it.
    assert!(destroyed.ops.iter().any(|o| o.code() == 0x56 && o.c == 0x101), "{}", text(&destroyed));
    assert!(destroyed.ops.iter().any(|o| o.code() == 0x20 && o.c == 0x8001), "{}", text(&destroyed));
    let none = compile(vec![gain_equal(Prop::Power, 0)]);
    assert_eq!(none.expect_err("refuses"), "compile:this way set");
}

/// CR 608.2c, 400.7j: "for each creature card exiled this way" over a
/// graveyard exile moves the graveyard through `MOVE_SET` and then tests the
/// set's cards against the filter alone (they are in exile, not the graveyard).
#[test]
fn a_filtered_count_of_an_exiled_graveyard_reads_the_set() {
    let yard = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Any,
    };
    let count = Value::Count(Box::new(ObjSet::MovedWhere(
        0,
        Box::new(Filter::Type(CardType::Creature)),
    )));
    let got =
        compile(vec![Effect::Move(yard, Destination::Exile), tokens(count)]).expect("compiles");
    let kinds = codes(&got);
    let mv = kinds.iter().position(|&k| k == 0x56).expect("a MOVE_SET");
    let each = assemble_text("FOR_EACH_IN r0, s0, #1").expect("assembles")[0].code();
    let at = kinds
        .iter()
        .position(|&k| k == each)
        .expect("a FOR_EACH_IN");
    assert!(mv < at, "{}", text(&got));
    let want = assemble_text("MOVE_SET s0, #5, #3").expect("assembles");
    assert_eq!(format!("{:?}", got.ops[mv]), format!("{:?}", want[0]));
}

fn op_code(text: &str) -> u16 {
    assemble_text(text).expect("assembles")[0].code()
}

fn in_exile(k: u8) -> ObjSet {
    ObjSet::MovedWhere(k, Box::new(Filter::Zone(Zone::Exile)))
}

fn put_bf(from: ObjSet, tapped: bool, controller: PlayerRef) -> Effect {
    Effect::Library(Box::new(Library::Put {
        from: Chosen::Set(from),
        to: Dest::Battlefield,
        tapped,
        controller,
    }))
}

/// CR 400.7, 406.1, 608.2c: exiling a target creature then returning cards
/// remaining in exile (`MovedWhere(0, Zone(Exile))`) to the battlefield emits
/// `MOVE_SET`, `FOR_EACH_IN`, live-zone `TEST`, and `PUT_ONTO_BATTLEFIELD`.
#[test]
fn exile_then_put_moved_where_in_exile_to_battlefield_compiles() {
    let got = targeted(vec![
        move_target(Destination::Exile),
        put_bf(in_exile(0), false, PlayerRef::You),
    ])
    .expect("exile + Put(MovedWhere(Zone::Exile)) compiles");
    let k = codes(&got);
    let mv = k.iter().position(|&c| c == 0x56).expect("MOVE_SET");
    let each = k
        .iter()
        .position(|&c| c == op_code("FOR_EACH_IN r1, s0, #0"))
        .expect("FOR_EACH_IN");
    let test = k
        .iter()
        .position(|&c| c == op_code("TEST r2, #0, r1"))
        .expect("TEST");
    let put = k
        .iter()
        .position(|&c| c == op_code("PUT_ONTO_BATTLEFIELD r1, ctx.controller, #0"))
        .expect("PUT_ONTO_BATTLEFIELD");
    assert!(mv < each && each < test && test < put);
    assert!(got.library && got.regs >> 4 == 1 && (got.regs & 0x0f) >= 3);
}

/// CR 400.7, 110.2a, 614.1d: returning an exiled target tapped under its
/// owner's control reads `OWNER` from the target copy and sets the tapped flag.
#[test]
fn exile_then_put_moved_where_tapped_under_owner_compiles() {
    let got = targeted(vec![
        move_target(Destination::Exile),
        put_bf(in_exile(0), true, PlayerRef::OwnerOf(ObjRef::Target(0))),
    ])
    .expect("exile + tapped Put under OwnerOf compiles");
    let k = codes(&got);
    assert!(k.contains(&op_code(&format!("GET r2, r1, #{}", prop::OWNER))));
    let put_code = op_code("PUT_ONTO_BATTLEFIELD r3, r2, #1");
    let put_op = got.ops.iter().find(|o| o.code() == put_code).expect("PUT");
    assert_eq!(put_op.c, 1, "tapped flag set");
}

/// CR 400.7, 608.2c: bare `ObjSet::Moved(0)` as `Library::Put` or `Move` source
/// iterates `s0` without a redundant `TEST`.
#[test]
fn exile_then_bare_moved_to_battlefield_and_hand_compile() {
    for (follow, want_op) in [
        (
            put_bf(ObjSet::Moved(0), false, PlayerRef::You),
            "PUT_ONTO_BATTLEFIELD r1, ctx.controller, #0",
        ),
        (
            Effect::Move(ObjSet::Moved(0), Destination::Hand),
            "MOVE r1, #1, #0",
        ),
    ] {
        let got = targeted(vec![move_target(Destination::Exile), follow]).expect("compiles");
        let k = codes(&got);
        assert!(k.contains(&op_code("FOR_EACH_IN r1, s0, #0")));
        assert!(!k.contains(&op_code("TEST r2, #0, r1")));
        assert!(k.contains(&op_code(want_op)));
    }
}

/// CR 400.7, 608.2c: `Effect::Move(ObjSet::MovedWhere(0, Zone(Exile)), d)`
/// compiles for non-mill movers (hand, graveyard, library).
#[test]
fn exile_then_move_moved_where_to_zones_compiles() {
    for (dest, expected) in [
        (Destination::Hand, "MOVE r1, #1, #0"),
        (Destination::Graveyard, "MOVE r1, #3, #0"),
        (Destination::LibraryBottom, "MOVE r1, #256, #0"),
    ] {
        let got = targeted(vec![
            move_target(Destination::Exile),
            Effect::Move(in_exile(0), dest),
        ])
        .expect("exile + Move(MovedWhere) compiles");
        let k = codes(&got);
        assert!(k.contains(&op_code("TEST r2, #0, r1")));
        assert!(k.contains(&op_code(expected)));
    }
}

/// CR 608.2f, 400.7: exiling a union of two targets then returning cards
/// remaining in exile collects both targets into `s0` before `MOVE_SET`.
#[test]
fn exile_target_union_then_put_moved_where_compiles() {
    let target = Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    };
    let union = ObjSet::Union(vec![
        ObjSet::One(ObjRef::Target(0)),
        ObjSet::One(ObjRef::Target(1)),
    ]);
    let got = routine::compile(
        &Body {
            targets: vec![target.clone(), target],
            effects: vec![
                Effect::Move(union, Destination::Exile),
                put_bf(in_exile(0), false, PlayerRef::You),
            ],
            ..Default::default()
        },
        &Subtypes::default(),
    )
    .expect("exile union + Put(MovedWhere) compiles");
    let add = op_code("SET_ADD s0, r0, #0");
    assert_eq!(got.ops.iter().filter(|o| o.code() == add).count(), 2);
}

/// CR 608.2c: chained this-way moves (exile -> hand -> draw count) record the
/// second move into a fresh set register `s1`, and unrecorded sources refuse.
#[test]
fn chained_exile_move_and_unrecorded_moved_refusals() {
    let got = compile(vec![
        Effect::Move(
            creatures(Filter::Type(CardType::Creature)),
            Destination::Exile,
        ),
        Effect::Move(in_exile(0), Destination::Hand),
        Effect::Draw(PlayerSet::One(PlayerRef::You), moved(1)),
    ])
    .expect("chained move_this_way compiles");
    assert_eq!(got.regs >> 4, 2, "two set registers (s0 and s1)");
    let count_op = got
        .ops
        .iter()
        .find(|o| o.code() == 0x2E)
        .expect("COUNT_SET");
    assert_eq!(count_op.b, 1, "counts s1");
    for eff in [
        Effect::Move(ObjSet::Moved(0), Destination::Hand),
        Effect::Move(in_exile(0), Destination::Hand),
        put_bf(ObjSet::Moved(0), false, PlayerRef::You),
        put_bf(in_exile(0), false, PlayerRef::You),
    ] {
        assert_eq!(
            compile(vec![eff]).expect_err("refuses"),
            "compile:this way set"
        );
    }
}

/// CR 110.2a, 400.7, 608.2c, 608.2d, 608.2f: `Dest::BattlefieldUnderOwner` sets
/// `put_flag::OWNER` (32), sentinel `Move` union batches compile through
/// `move_this_way`, and `May([exile, return])` records and reads the exiled set.
#[test]
fn exile_batch_optional_and_under_owner_compile() {
    use gx_ir::flow::Cond;
    let put_owner = |tapped: bool| {
        Effect::Library(Box::new(Library::Put {
            from: Chosen::Set(in_exile(0)),
            to: Dest::BattlefieldUnderOwner,
            tapped,
            controller: PlayerRef::You,
        }))
    };
    let target = Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    };
    let batch = Effect::If {
        cond: Cond::OnEvent(Box::new(Cond::All(Vec::new()))),
        then: vec![
            Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile),
            Effect::Move(ObjSet::One(ObjRef::Target(1)), Destination::Exile),
        ],
        otherwise: Vec::new(),
    };
    let got = routine::compile(
        &Body {
            targets: vec![target.clone(), target],
            effects: vec![batch, put_owner(true)],
            ..Default::default()
        },
        &Subtypes::default(),
    )
    .expect("sentinel Move batch + Put(BattlefieldUnderOwner) compiles");
    let put_code = op_code("PUT_ONTO_BATTLEFIELD r1, ctx.controller, #33");
    let put_op = got.ops.iter().find(|o| o.code() == put_code).expect("PUT");
    assert_eq!(put_op.c, 33, "tapped (1) | owner (32)");

    let opt = targeted(vec![Effect::May(vec![
        move_target(Destination::Exile),
        put_owner(false),
    ])])
    .expect("May([exile, return]) compiles");
    let put_op = opt.ops.iter().find(|o| o.code() == put_code).expect("PUT");
    assert_eq!(put_op.c, 32, "owner flag (32)");
}

/// CR 712.11a, 714.4, 110.2a, 614.1d: `Dest::BattlefieldTurned` sets
/// `put_flag::TRANSFORMED` (2), combines cleanly with `TAPPED` (1) and
/// `OWNER` (32 via `OwnerOf(SourceCard)`), and compiles a transforming Saga's
/// exile-and-return chapter.
#[test]
fn battlefield_transformed_compiles_flags_and_transforming_saga() {
    let put_code = op_code("PUT_ONTO_BATTLEFIELD r1, ctx.controller, #2");
    let cases = [
        (false, PlayerRef::You, 2u16),
        (true, PlayerRef::You, 3u16),
        (false, PlayerRef::OwnerOf(ObjRef::SourceCard), 34u16),
        (true, PlayerRef::OwnerOf(ObjRef::SourceCard), 35u16),
    ];
    for (tapped, controller, want_flags) in cases {
        let body = Body {
            effects: vec![
                Effect::Move(ObjSet::One(ObjRef::Source), Destination::Exile),
                Effect::Library(Box::new(Library::Put {
                    from: Chosen::Set(in_exile(0)),
                    to: Dest::BattlefieldTurned(gx_ir::library::Turned::Transformed),
                    tapped,
                    controller,
                })),
            ],
            ..Default::default()
        };
        let got = routine::compile(&body, &Subtypes::default())
            .expect("exile source + return BattlefieldTurned(Transformed) compiles");
        let put_op = got.ops.iter().find(|o| o.code() == put_code).expect("PUT");
        assert_eq!(
            put_op.c, want_flags,
            "tapped={tapped}, controller={controller:?}"
        );
    }
}

/// D-20261216-1; CR 608.2h, 400.7j: `MovedBefore` sets `MOVE_SET` bit 8 and
/// reads last-known controller and power through `GET` with `prop::MOVED_LKI`.
#[test]
fn moved_before_compiles_capture_and_lki_reads() {
    use gx_ir::{arith::Expr, effect::Counter, filter::{PlayerSet, Prop, Relation}, players::{ForEach, Seats}, tokens::{CreateTokens, TokenFace}};
    use gx_prog::filter::prop;

    let cr = ObjSet::Zone { zone: Zone::Battlefield, players: None, filter: Filter::Type(CardType::Creature) };
    let mb = ObjSet::MovedBefore(0, Box::new(Filter::Controller(Relation::Bound(0))));
    let each = |body| Effect::ForEachPlayer(Box::new(ForEach { binding: 0, seats: Seats::All, body }));
    let face = TokenFace { types: vec![CardType::Creature], pt: Some((0, 0)), ..Default::default() };
    let body = Body {
        effects: vec![
            Effect::Move(cr.clone(), Destination::Exile),
            each(vec![
                Effect::CreateTokens(Box::new(CreateTokens { who: PlayerRef::Bound(0), count: Value::Fixed(1), face })),
                Effect::AddCounters { on: ObjSet::Created(1), counter: Counter::PlusOne, count: Value::Expr(Box::new(Expr::Sum(Prop::Power, mb.clone()))) },
            ]),
        ],
        ..Default::default()
    };
    let got = routine::compile(&body, &Subtypes::default()).expect("exile + per-player power");
    let (ms, get, lki) = (op_code("MOVE_SET s1, #5, #259"), op_code("GET r0, r1, #0"), |p: u8| u16::from(p) | (u16::from(prop::MOVED_LKI | 1) << 8));
    assert!(got.ops.iter().any(|o| o.code() == ms && o.c == 259));
    assert!(got.ops.iter().any(|o| o.code() == get && o.c == lki(prop::CONTROLLER)));
    assert!(got.ops.iter().any(|o| o.code() == get && o.c == lki(prop::POWER)));
    let destroy = Body { effects: vec![Effect::Destroy(cr), each(vec![Effect::LoseLife(PlayerSet::One(PlayerRef::Bound(0)), Value::Count(Box::new(mb)))])], ..Default::default() };
    assert!(routine::compile(&destroy, &Subtypes::default()).expect("destroy").ops.iter().any(|o| o.code() == ms && o.c == 257));
}

/// CR 608.2c, 608.2h: "for each creature destroyed this way, its controller creates a token" is a
/// loop over every seat whose body is guarded by that seat's own last-known count.
#[test]
fn a_loop_guarded_by_the_seats_moved_count_compiles() {
    use gx_ir::{filter::Relation, flow::Cond, players::{ForEach, Seats}, tokens::{CreateTokens, TokenFace}, value::Cmp};

    let cr = ObjSet::Zone { zone: Zone::Battlefield, players: None, filter: Filter::Type(CardType::Creature) };
    let mb = || ObjSet::MovedBefore(0, Box::new(Filter::Controller(Relation::Bound(0))));
    let face = TokenFace { types: vec![CardType::Creature], pt: Some((1, 1)), ..Default::default() };
    let make = Effect::CreateTokens(Box::new(CreateTokens { who: PlayerRef::Bound(0), count: Value::Count(Box::new(mb())), face }));
    let guard = Cond::Compare(Value::Count(Box::new(mb())), Cmp::Gt, Value::Fixed(0));
    let body = Body {
        effects: vec![
            Effect::DestroyNoRegen(cr),
            Effect::ForEachPlayer(Box::new(ForEach {
                binding: 0,
                seats: Seats::All,
                body: vec![Effect::If { cond: guard, then: vec![make], otherwise: Vec::new() }],
            })),
        ],
        ..Default::default()
    };
    let got = routine::compile(&body, &Subtypes::default()).expect("the guarded per-seat loop compiles");
    // Cause destroy (1), last-known capture (bit 8), can't be regenerated (bit 9).
    let ms = op_code("MOVE_SET s1, #3, #769");
    assert!(got.ops.iter().any(|o| o.code() == ms && o.c == 0x301));
}

/// CR 400.7j, 614.6: `MOVE_SET` sets `FOUND_IN_PUBLIC` when the later words speak of the card
/// itself (including `ObjSet::Top` of one card), and leaves it clear for "cards put there this
/// way" and hidden-zone (`Hand`) moves.
#[test]
fn found_in_public_distinguishes_the_card_from_this_way_and_hand() {
    use gx_ir::effect::{Destination, Target, TargetKind};
    use gx_ir::filter::{ObjRef, Top};
    use gx_ir::flow::Cond;
    use gx_ir::tokens::{CreateTokens, TokenFace};
    use gx_ir::value::Cmp;

    let ms = op_code("MOVE_SET s0, #3, #0");
    let flag = gx_prog::op::FOUND_IN_PUBLIC;
    let has_flag = |b: &Body| {
        let got = routine::compile(b, &Subtypes::default()).expect("compiles");
        got.ops
            .iter()
            .find(|o| o.code() == ms)
            .expect("MOVE_SET")
            .c
            & flag
            != 0
    };

    // 1. Top/bottom card of library -> graveyard; "if it's a creature card, create a token".
    let top_one = ObjSet::Top(Box::new(Top {
        player: PlayerRef::You,
        n: Value::Fixed(1),
        zone: gx_ir::filter::Zone::Library,
        bottom: false,
        filter: gx_ir::filter::Filter::Any,
    }));
    let face = TokenFace {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        ..Default::default()
    };
    let make = Effect::CreateTokens(Box::new(CreateTokens {
        who: PlayerRef::You,
        count: Value::Fixed(1),
        face,
    }));
    let the_card = Body {
        effects: vec![
            Effect::Move(top_one, Destination::Graveyard),
            Effect::If {
                cond: Cond::Compare(
                    Value::Count(Box::new(ObjSet::MovedWhere(
                        0,
                        Box::new(Filter::Type(CardType::Creature)),
                    ))),
                    Cmp::Ge,
                    Value::Fixed(1),
                ),
                then: vec![make],
                otherwise: Vec::new(),
            },
        ],
        ..Default::default()
    };
    assert!(
        has_flag(&the_card),
        "ObjSet::Top(1) -> Graveyard followed by 'if it is a creature card' sets FOUND_IN_PUBLIC"
    );

    // 2. "Exile all cards in graveyard. Draw a card for each creature card exiled this way."
    let this_way = Body {
        effects: vec![
            Effect::Move(
                ObjSet::Zone {
                    zone: Zone::Graveyard,
                    players: Some(PlayerSet::One(PlayerRef::You)),
                    filter: Filter::Any,
                },
                Destination::Exile,
            ),
            Effect::Draw(
                PlayerSet::One(PlayerRef::You),
                Value::Count(Box::new(ObjSet::MovedWhere(
                    0,
                    Box::new(Filter::Type(CardType::Creature)),
                ))),
            ),
        ],
        ..Default::default()
    };
    assert!(
        !has_flag(&this_way),
        "'for each creature card exiled this way' must NOT set FOUND_IN_PUBLIC"
    );

    // 3. Target card from graveyard -> hand; "if you return a nonland card to your hand this way..."
    let to_hand = Body {
        targets: vec![Target {
            kind: TargetKind::Object(Zone::Graveyard),
            filter: Filter::Any,
            players: gx_ir::effect::Players::All,
        }],
        effects: vec![
            Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Hand),
            Effect::If {
                cond: Cond::Compare(
                    Value::Count(Box::new(ObjSet::MovedWhere(
                        0,
                        Box::new(Filter::Not(Box::new(Filter::Type(CardType::Land)))),
                    ))),
                    Cmp::Ge,
                    Value::Fixed(1),
                ),
                then: vec![Effect::Draw(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(1),
                )],
                otherwise: Vec::new(),
            },
        ],
        ..Default::default()
    };
    assert!(
        !has_flag(&to_hand),
        "Move to hidden zone Hand must NOT set FOUND_IN_PUBLIC"
    );
}
