//! When a read of the cards an earlier instruction moved is compiled (CR 608.2i): right after
//! the move when an instruction between can move the cards on, else where it stands; an
//! instruction that acts on the cards always looks for them as it runs (CR 400.7j).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::arith::Expr;
use gx_ir::discard::Discard;
use gx_ir::effect::{Body, Destination, Effect, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::modal::Modal;
use gx_ir::value::Value;

fn you() -> PlayerSet {
    PlayerSet::One(PlayerRef::You)
}

fn discard() -> Effect {
    Effect::Discard(Box::new(Discard::Cards {
        players: you(),
        count: Value::Fixed(2),
        random: false,
    }))
}

fn draw() -> Effect {
    Effect::Draw(you(), Value::Fixed(2))
}

fn lands() -> Box<ObjSet> {
    Box::new(ObjSet::MovedWhere(
        0,
        Box::new(Filter::Type(CardType::Land)),
    ))
}

fn lose(n: Value) -> Effect {
    Effect::LoseLife(you(), n)
}

/// The op codes of the routine of `effects`.
fn codes(effects: Vec<Effect>) -> Vec<u16> {
    let body = Body {
        effects,
        ..Default::default()
    };
    let c = routine::compile(&body, &Subtypes::default()).expect("compiles");
    c.ops.iter().map(|o| o.code()).collect()
}

/// Where the first op written `text` stands in `ops`.
fn at(ops: &[u16], text: &str) -> usize {
    let code = assemble_text(text).expect("assembles")[0].code();
    ops.iter()
        .position(|c| *c == code)
        .unwrap_or_else(|| panic!("no {text} in {ops:?}"))
}

const LOOP: &str = "FOR_EACH_IN r0, s0, #1\nNEXT #0";
const DRAW: &str = "DRAW ctx.controller, #2";
const LOSE: &str = "LOSE_LIFE ctx.controller, #1";

/// Discard, draw, "for each land card discarded this way": counted before the draw.
#[test]
fn a_count_is_made_before_a_draw_can_move_the_cards() {
    let ops = codes(vec![discard(), draw(), lose(Value::Count(lands()))]);
    assert!(at(&ops, LOOP) < at(&ops, DRAW), "{ops:?}");
}

/// Nothing between that moves a card: the count stands at its read, one loop.
#[test]
fn a_count_with_no_move_between_stands_where_it_is_read() {
    let ops = codes(vec![
        discard(),
        lose(Value::Fixed(1)),
        lose(Value::Count(lands())),
    ]);
    assert!(at(&ops, LOSE) < at(&ops, LOOP), "{ops:?}");
}

/// The total mana value of milled cards, a draw between: folded before the draw.
#[test]
fn a_total_of_milled_cards_is_made_before_the_draw() {
    let sum = Value::Expr(Box::new(Expr::Sum(Prop::ManaValue, ObjSet::Moved(0))));
    let mill = Effect::Mill(you(), Value::Fixed(2));
    let ops = codes(vec![mill, draw(), lose(sum)]);
    assert!(at(&ops, LOOP) < at(&ops, DRAW), "{ops:?}");
}

/// "For each card discarded this way", a draw between: a card the draw brings back leaves the
/// set, so its size too is read before the draw (CR 608.2i, 702.52a).
#[test]
fn the_size_of_the_set_is_read_before_the_draw() {
    let size = Value::Count(Box::new(ObjSet::Moved(0)));
    let ops = codes(vec![discard(), draw(), lose(size)]);
    assert!(at(&ops, "COUNT_SET r1, s1, #0") < at(&ops, DRAW), "{ops:?}");
}

/// The same discard, draw and count as one mode's own effects (CR 700.2a).
#[test]
fn a_mode_keeps_the_count_of_its_own_discard() {
    let mode = vec![discard(), draw(), lose(Value::Count(lands()))];
    let ops = codes(vec![Effect::Modal(Box::new(Modal {
        modes: vec![(0, vec![lose(Value::Fixed(1))]), (0, mode)],
    }))]);
    assert!(at(&ops, LOOP) < at(&ops, DRAW), "{ops:?}");
}

/// A later instruction of the same walk that acts on the cards finds them as it runs.
#[test]
fn a_move_of_the_cards_looks_for_them_as_it_runs() {
    let back = Effect::Move(*lands(), Destination::Hand);
    let ops = codes(vec![discard(), draw(), back]);
    assert!(at(&ops, DRAW) < at(&ops, LOOP), "{ops:?}");
}

/// A kept count read twice is compiled once, and no op between writes over it.
#[test]
fn a_kept_count_is_read_twice() {
    let twice = Value::Expr(Box::new(Expr::Mul(
        Value::Fixed(2),
        Value::Count(lands()),
    )));
    let ops = codes(vec![
        discard(),
        draw(),
        lose(twice),
        lose(Value::Count(lands())),
    ]);
    let test = assemble_text("TEST r0, #0, r0").expect("assembles")[0].code();
    assert_eq!(ops.iter().filter(|c| **c == test).count(), 1, "{ops:?}");
}

/// "Exile [`what`]. Lose life for each land [card] exiled this way", its target in `from`.
fn exile(what: ObjSet, from: Zone, tests: Vec<Filter>) -> Result<Vec<u16>, String> {
    let read = ObjSet::MovedWhere(0, Box::new(Filter::AllOf(tests)));
    let body = Body {
        targets: vec![Target {
            kind: TargetKind::Object(from),
            filter: Filter::Any,
            players: gx_ir::effect::Players::All,
        }],
        effects: vec![
            Effect::Move(what, Destination::Exile),
            lose(Value::Count(Box::new(read))),
        ],
        ..Default::default()
    };
    let c = routine::compile(&body, &Subtypes::default())?;
    Ok(c.ops.iter().map(|o| o.code()).collect())
}

fn land() -> Vec<Filter> {
    vec![Filter::Type(CardType::Land), Filter::Zone(Zone::Exile)]
}

const TEST: &str = "TEST r0, #0, r0";
const MOVE: &str = "MOVE_SET s0, #5, #3";

/// A permanent is tested as it last existed (CR 109.2, 608.2i): before the move.
#[test]
fn a_described_permanent_is_tested_before_it_moves() {
    let one = ObjSet::One(ObjRef::Target(0));
    let ops = exile(one, Zone::Battlefield, land()).expect("compiles");
    assert!(at(&ops, TEST) < at(&ops, MOVE), "{ops:?}");
}

/// A description that says "card", and a card of a graveyard, are tested where the card went.
#[test]
fn a_described_card_is_tested_where_it_went() {
    let one = || ObjSet::One(ObjRef::Target(0));
    let mut card = land();
    card.push(Filter::Card);
    for (from, tests) in [(Zone::Battlefield, card), (Zone::Graveyard, land())] {
        let ops = exile(one(), from, tests).expect("compiles");
        assert!(at(&ops, MOVE) < at(&ops, TEST), "{ops:?}");
    }
}

/// Several permanents have no such test here: refused, not read as cards.
#[test]
fn several_described_permanents_refuse() {
    let all = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Any,
    };
    let e = exile(all, Zone::Battlefield, land()).expect_err("refuses");
    assert_eq!(e, "compile:this way set");
}

fn dynamic_sac(by: PlayerRef) -> Effect {
    use gx_ir::effect::{KEPT, Pick};
    use gx_ir::flow::Cond;
    let creatures = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)]),
    };
    Effect::If {
        cond: Cond::All(vec![]),
        then: vec![
            Effect::Pick(Box::new(Pick {
                by,
                from: creatures,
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

/// CR 608.2i, 109.2: a dynamic sacrifice (single-player or `ForEachPlayer`)
/// captures `COUNT_SET` before a later draw and refuses `MovedWhere` over a
/// permanent filter.
#[test]
fn dynamic_sacrifice_look_back_and_permanent_filter() {
    use gx_ir::players::{ForEach, Seats};
    let each = Effect::ForEachPlayer(Box::new(ForEach {
        binding: 7,
        seats: Seats::All,
        body: vec![dynamic_sac(PlayerRef::Bound(7))],
    }));
    let count_all = Value::Count(Box::new(ObjSet::Moved(0)));
    let count_creatures = Value::Count(Box::new(ObjSet::MovedWhere(
        0,
        Box::new(Filter::Type(CardType::Creature)),
    )));
    for sac in [dynamic_sac(PlayerRef::You), each] {
        let ops = codes(vec![sac.clone(), draw(), lose(count_all.clone())]);
        let count_set = assemble_text("COUNT_SET r0, s0, #0").expect("assembles")[0].code();
        let pos = ops
            .iter()
            .position(|c| *c == count_set)
            .unwrap_or_else(|| panic!("no COUNT_SET in {ops:?}"));
        assert!(pos < at(&ops, DRAW), "{ops:?}");

        let body = Body {
            effects: vec![sac, lose(count_creatures.clone())],
            ..Default::default()
        };
        let err = routine::compile(&body, &Subtypes::default()).expect_err("refuses");
        assert_eq!(err, "compile:this way set");
    }
}
