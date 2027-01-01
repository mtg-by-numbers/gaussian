//! Compiling the reads of a set several objects moved (CR 608.2c, 608.2h,
//! 400.7j): the total power of every player's sacrifice, a count of a sacrifice
//! of every match, the total mana value of what a destroy destroyed, a count of
//! an exile read past a token creation, and a count of moved objects by their
//! card types and token status as they last existed.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::arith::Expr;
use gx_ir::each::ForEachObj;
use gx_ir::effect::{Body, Counter, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::library::{Dest, Library, Rest};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value;

fn zone(filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    }
}

fn creatures() -> ObjSet {
    zone(Filter::Type(CardType::Creature))
}

fn body(effects: Vec<Effect>) -> Body {
    Body {
        effects,
        ..Default::default()
    }
}

fn you() -> PlayerSet {
    PlayerSet::One(PlayerRef::You)
}

fn gain(v: Value) -> Effect {
    Effect::GainLife(you(), v)
}

fn sum(p: Prop, k: u8) -> Value {
    Value::Expr(Box::new(Expr::Sum(p, ObjSet::Moved(k))))
}

fn count(s: ObjSet) -> Value {
    Value::Count(Box::new(s))
}

fn tokens(n: Value) -> Effect {
    Effect::CreateTokens(Box::new(CreateTokens {
        count: n,
        who: PlayerRef::You,
        face: TokenFace::default(),
    }))
}

fn compile(effects: Vec<Effect>) -> Result<routine::Compiled, String> {
    routine::compile(&body(effects), &Subtypes::default())
}

fn assert_ops(effects: Vec<Effect>, expect: &str) {
    let want = assemble_text(&format!("{expect}\nRET")).expect("expected text assembles");
    let got = compile(effects).expect("compiles");
    assert_eq!(format!("{:?}", got.ops), format!("{want:?}"), "{expect}");
}

/// CR 608.2h: "each player sacrifices a creature; gain life equal to the total
/// power of the creatures sacrificed this way" adds each pick's power before
/// the move (one pick per player, so several members).
#[test]
fn every_players_sacrifice_adds_each_power_before_the_move() {
    let sac = Effect::Sacrifice {
        players: PlayerSet::All,
        set: creatures(),
        one: true,
    };
    assert_ops(
        vec![sac, gain(sum(Prop::Power, 0))],
        "LOAD r0, #255\nCHOOSE_OBJ r0, #0, r0\nLOAD r1, #0\nFOR_EACH_IN r0, s0, #7\n\
         GET r2, r0, #1\nADD r1, r1, r2\nNEXT #3\nMOVE_SET s0, #3, #2\nGAIN_LIFE ctx.controller, r1",
    );
}

/// CR 701.21a, 608.2c: "sacrifice all creatures you control, then make that many
/// tokens" collects the creatures and sacrifices them in one `MOVE_SET`; the
/// same sacrifice nobody reads keeps its per-object moves.
#[test]
fn a_sacrifice_of_every_match_a_count_reads_is_one_set_move() {
    let yours = zone(Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ]));
    let sac = Effect::Sacrifice {
        players: you(),
        set: yours,
        one: false,
    };
    let got = compile(vec![sac.clone(), tokens(count(ObjSet::Moved(0)))]).expect("compiles");
    let text = format!("{:?}", got.ops);
    let want = assemble_text("SET_OP s0, s0, #0\nFOR_EACH_OBJ r0, #0, #4\nSET_ADD s0, r0, #0\nNEXT #1\nMOVE_SET s0, #3, #2\nCOUNT_SET r0, s0, #1\nRET")
        .expect("assembles");
    assert_eq!(format!("{:?}", &got.ops[..6]), format!("{:?}", &want[..6]), "{text}");
    let alone = compile(vec![sac, tokens(Value::Fixed(1))]).expect("compiles");
    assert!(alone.ops.iter().all(|o| o.code() != 0x56), "{:?}", alone.ops);
}

/// CR 608.2c, 701.8a: the total mana value of what a destroy destroyed is folded
/// after the move from each member's last-known image (`MOVE_SET` cause bit 8),
/// so a member the destroy spared adds nothing.
#[test]
fn a_destroy_total_folds_the_images_of_what_it_destroyed() {
    assert_ops(
        vec![Effect::Destroy(creatures()), gain(sum(Prop::ManaValue, 0))],
        &format!(
            "SET_OP s0, s0, #0\nFOR_EACH_OBJ r0, #0, #4\nSET_ADD s0, r0, #0\nNEXT #1\nMOVE_SET s0, #3, #257\n\
             LOAD r0, #0\nFOR_EACH_IN r1, s0, #13\nGET r2, r1, #{}\nEQ r2, r2, #1\nJUMP_IF_NOT r2, #12\nGET r2, r1, #{}\nADD r0, r0, r2\nNEXT #6\n\
             GAIN_LIFE ctx.controller, r0",
            0x8000 | 0x50, // CR 713.8e: a card that stands for its permanent
            0x8000 | 3
        ),
    );
}

/// CR 608.2c: "exile all creatures, make a token, put a counter on it for each
/// creature exiled this way": `s0` is named first, so the exile keeps `s1` past
/// the token's collect into `s0`.
#[test]
fn an_exile_count_read_past_a_collected_token_keeps_its_own_register() {
    let got = compile(vec![
        Effect::Move(creatures(), Destination::Exile),
        tokens(Value::Fixed(1)),
        Effect::AddCounters {
            on: ObjSet::Created(0),
            counter: Counter::PlusOne,
            count: count(ObjSet::Moved(0)),
        },
    ])
    .expect("compiles");
    let want = assemble_text(
        "SET_OP s0, s0, #0\nSET_OP s1, s1, #0\nFOR_EACH_OBJ r0, #0, #5\nSET_ADD s1, r0, #0\nNEXT #2\n\
         MOVE_SET s1, #5, #3\nCOLLECT_NEXT s0\nRET",
    )
    .expect("assembles");
    assert_eq!(format!("{:?}", &got.ops[..7]), format!("{:?}", &want[..7]), "{:?}", got.ops);
    assert!(
        format!("{:?}", got.ops).contains(&format!("{:?}", assemble_text("COUNT_SET r0, s1, #1").expect("assembles")[0])),
        "{:?}",
        got.ops
    );
}

/// CR 608.2h, 111.7: "for each nontoken creature you controlled that was destroyed
/// this way" tests the controller and the card types on the last-known image and
/// token status on the member now (a token stays one as it leaves).
#[test]
fn a_count_by_controller_type_and_token_reads_the_images() {
    let f = Filter::AllOf(vec![
        Filter::Controller(Relation::You),
        Filter::Not(Box::new(Filter::Type(CardType::Artifact))),
        Filter::Not(Box::new(Filter::Token)),
    ]);
    let got = compile(vec![
        Effect::Destroy(creatures()),
        tokens(count(ObjSet::MovedBefore(0, Box::new(f)))),
    ])
    .expect("compiles");
    let text = format!("{:?}", got.ops);
    let lki = |p: u16| assemble_text(&format!("GET r2, r1, #{}\nRET", 0x8000 | p)).expect("assembles")[0];
    for p in [4u16, 0x40] {
        assert!(text.contains(&format!("{:?}", lki(p))), "LKI read {p:#x}: {text}");
    }
    let jumps = got.ops.iter().filter(|o| o.code() == 0x04).count();
    assert!(jumps >= 2, "each test but the last skips the member: {text}");
}

/// A test the image cannot answer (a subtype) still refuses by name.
#[test]
fn a_count_by_another_quality_refuses() {
    let f = Filter::AllOf(vec![
        Filter::Controller(Relation::You),
        Filter::Keyword(gx_ir::keyword::Keyword::Flying),
    ]);
    let e = compile(vec![
        Effect::Destroy(creatures()),
        tokens(count(ObjSet::MovedBefore(0, Box::new(f)))),
    ])
    .expect_err("refuses");
    assert_eq!(e, "compile:this way set");
}

/// "For each creature exiled this way, its controller reveals cards until a creature card and puts it
/// onto the battlefield".
fn replaced(set: ObjSet, then: Option<Effect>) -> Effect {
    let whose = PlayerRef::ControllerOf(ObjRef::Bound(0));
    let find = Library::RevealUntilRest {
        player: whose,
        filter: Filter::Type(CardType::Creature),
        to: Dest::BattlefieldUnderOwner,
        rest: Rest::Bottom,
        cast_free: None,
        into: 0,
    };
    Effect::ForEachObject(Box::new(ForEachObj {
        binding: 0,
        set,
        body: [Effect::Library(Box::new(find))].into_iter().chain(then).collect(),
    }))
}

/// CR 101.4, 608.2h: the passes go by player in turn order, each over the objects that player
/// controlled as they left, and read them from a set the search for a card does not write.
#[test]
fn a_loop_that_turns_over_libraries_goes_by_player() {
    let exile = Effect::Move(creatures(), Destination::Exile);
    let got = compile(vec![exile.clone(), replaced(ObjSet::Moved(0), None)]).expect("compiles");
    let want = assemble_text(
        "SET_OP s2, s0, #1\nFOR_EACH_SEAT r0, #0, #9\nFOR_EACH_IN r1, s2, #8\nRET\nRET\nRET\nRET\nRET\nRET\nRET",
    )
    .expect("assembles");
    let codes: Vec<u16> = got.ops.iter().map(|o| o.code()).collect();
    let head: Vec<u16> = want[..3].iter().map(|o| o.code()).collect();
    assert!(codes.windows(3).any(|w| w == head), "{codes:?}");
    // A second instruction in the pass that is no shuffle is no such loop.
    let more = replaced(ObjSet::Moved(0), Some(gain(Value::Fixed(1))));
    let why = compile(vec![exile, more]).expect_err("another step refuses");
    assert_eq!(why, "engine:each object body");
}

/// CR 608.2h: "sacrifice any number of creatures, then gain their total power": the powers are
/// added up before the sacrifice, as the creatures last were.
#[test]
fn a_chosen_sacrifice_adds_up_the_powers_before_the_move() {
    let give = Effect::SacrificeAny {
        players: you(),
        set: creatures(),
    };
    let got = compile(vec![give, gain(sum(Prop::Power, 0))]).expect("compiles");
    let codes: Vec<u16> = got.ops.iter().map(|o| o.code()).collect();
    let at = |line: &str| {
        let op = assemble_text(&format!("{line}\nRET")).expect("assembles")[0].code();
        codes.iter().position(|c| *c == op)
    };
    let (add, moved) = (at("ADD r0, r0, r1"), at("MOVE_SET s0, #3, #2"));
    assert!(add.is_some() && add < moved, "{codes:?}");
}
