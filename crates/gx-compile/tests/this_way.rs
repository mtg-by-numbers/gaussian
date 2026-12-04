//! Compiling "for each creature sacrificed (destroyed) this way" (CR 608.2c,
//! 400.7j): `ObjSet::Moved(i)` counted as `COUNT_SET` over the set register the
//! move of effect `i` left. A sacrifice already fills `s0` through `MOVE_SET`;
//! a destroy a later instruction counts is compiled through the set path
//! (`MOVE_SET .., #3, #1`, which spares an indestructible member); any other
//! destroy keeps today's batch loop.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value;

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
    // The sacrifice's own three ops are untouched; `COUNT_SET r1, s0, #0` follows.
    assert_eq!(
        format!("{:?}", &got.ops[..3]),
        format!("{:?}", &own.ops[..3])
    );
    let want = assemble_text("COUNT_SET r1, s0, #0\nRET").expect("assembles");
    assert_eq!(format!("{:?}", got.ops[3]), format!("{:?}", want[0]));
    assert_eq!(got.regs >> 4, 1, "one set register");
}

/// CR 608.2c, 701.8a: "destroy all creatures with flying; a counter for each
/// destroyed this way" compiles the destroy through the set path.
#[test]
fn a_destroy_count_goes_through_the_set_path() {
    let got = compile(vec![destroy(), counters(moved(0))]).expect("compiles");
    let f = got.ops.iter().filter(|o| o.opcode == 0x07).count();
    assert_eq!(f, 1, "one loop filling the set: {}", text(&got));
    let kinds: Vec<u16> = got.ops.iter().map(|o| u16::from(o.opcode)).collect();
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
        got.ops.iter().all(|o| o.opcode != 0x2E && o.opcode != 0x56),
        "{}",
        text(&got)
    );
}

/// A count of what no earlier effect moved refuses by name, as does a moved set
/// read anywhere but a count.
#[test]
fn a_count_with_no_mover_refuses() {
    for e in [
        compile(vec![sacrifice(), tokens(moved(1))]),
        compile(vec![counters(moved(0))]),
        compile(vec![sacrifice(), Effect::Destroy(ObjSet::Moved(0))]),
    ] {
        assert_eq!(e.expect_err("refuses"), "compile:this way set");
    }
}

/// A second sacrifice takes the next set register, so effect 0's set stays
/// intact and its count still reads it.
#[test]
fn a_later_sacrifice_takes_the_next_set_register() {
    let c = compile(vec![sacrifice(), sacrifice(), tokens(moved(0))]).expect("compiles");
    assert_eq!(c.regs >> 4, 2, "two set registers");
    let counts: Vec<_> = c.ops.iter().filter(|o| o.opcode == 0x2E).collect();
    assert_eq!(counts.len(), 1);
    assert_eq!(counts[0].b, 0, "it reads s0, effect 0's set");
}

/// A later line that names the register (here the collect of the tokens just
/// made) leaves the set unreliable: the read refuses.
#[test]
fn a_set_a_later_line_names_refuses() {
    let made = Effect::AddCounters {
        on: ObjSet::Created(1),
        counter: Counter::PlusOne,
        count: moved(0),
    };
    let got = compile(vec![sacrifice(), tokens(Value::Fixed(1)), made]);
    assert_eq!(got.expect_err("refuses"), "compile:this way set");
}
