//! The arith family's routine shapes (`gx_compile::routine::arith`): each
//! computed number (CR 107.1) compiles to the ops its module table lists.
//! A subtraction is clamped at 0 in an amount (107.1b), a division by zero
//! gives 0 and never stalls (107.2), a greatest or total is a loop over the
//! set (an empty one gives 0), a count of players a loop over seats, a life
//! total a `GET`. Invented effects; each routine is compared with the
//! assembled expected text. The arith family edits this file alone.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{assemble_text, compile};
use gx_ir::arith::{Expr, Round};
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::value::Value;
use gx_prog::filter::prop;

fn ex(e: Expr) -> Value {
    Value::Expr(Box::new(e))
}

/// Creatures you control.
fn mine() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
        ]),
    }
}

/// Other creatures you control (CR 109.2: not the source).
fn others() -> ObjSet {
    let ObjSet::Zone {
        zone,
        players,
        filter: Filter::AllOf(mut v),
    } = mine()
    else {
        unreachable!("mine is a zone set");
    };
    v.push(Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))));
    ObjSet::Zone {
        zone,
        players,
        filter: Filter::AllOf(v),
    }
}

/// The compile of "you gain life equal to `n`".
fn gain(n: Value) -> Result<gx_compile::routine::Compiled, String> {
    let b = Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(PlayerSet::One(PlayerRef::You), n)],
        ..Default::default()
    };
    compile(&b, &Subtypes::default())
}

/// Asserts `n` compiles, in "you gain life equal to n", to `expect`.
fn is(n: Value, expect: &str) {
    let c = gain(n).expect("compiles");
    let want = assemble_text(&format!("{expect}\nRET")).expect("the expected text assembles");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"), "{expect}");
}

const POWER: u8 = prop::POWER;
const TOUGHNESS: u8 = prop::TOUGHNESS;
const LIFE: u8 = prop::LIFE;

/// CR 107.1: a product and a sum compute into a register of their own, with
/// `X` and a count as operands.
#[test]
fn a_product_and_a_sum_compute_into_registers() {
    is(
        ex(Expr::Mul(Value::Fixed(2), Value::X)),
        "MUL r0, #2, ctx.x\nGAIN_LIFE ctx.controller, r0",
    );
    is(
        ex(Expr::Add(Value::Fixed(1), Value::Count(Box::new(mine())))),
        "COUNT r0, #0\nADD r1, #1, r0\nGAIN_LIFE ctx.controller, r1",
    );
}

/// CR 107.1: a number nests; each node's operands are computed first.
#[test]
fn nested_numbers_compute_inner_first() {
    let twice = ex(Expr::Mul(Value::Fixed(2), Value::X));
    is(
        ex(Expr::Add(twice, Value::Fixed(3))),
        "MUL r0, #2, ctx.x\nADD r1, r0, #3\nGAIN_LIFE ctx.controller, r1",
    );
}

/// CR 107.1b: a negative result in an amount is 0.
#[test]
fn a_subtraction_is_clamped_at_zero() {
    is(
        ex(Expr::Sub(Value::X, Value::Fixed(3))),
        "SUB r0, ctx.x, #3\nMAX r0, r0, #0\nGAIN_LIFE ctx.controller, r0",
    );
}

/// CR 107.1a, 107.2: a division rounds as stated; a constant divisor needs
/// no guard, a divisor read at run time is tested for 0, and a divisor of 0
/// gives 0.
#[test]
fn a_division_rounds_and_never_divides_by_zero() {
    let half_life = |r| {
        ex(Expr::Div(
            ex(Expr::Life(PlayerRef::You)),
            Value::Fixed(2),
            r,
        ))
    };
    is(
        half_life(Round::Up),
        "GET r0, ctx.controller, #6\nLOAD r1, #0\nDIV_UP r1, r0, #2\nGAIN_LIFE ctx.controller, r1",
    );
    is(
        half_life(Round::Down),
        "GET r0, ctx.controller, #6\nLOAD r1, #0\nDIV r1, r0, #2\nGAIN_LIFE ctx.controller, r1",
    );
    is(
        ex(Expr::Div(Value::Fixed(6), Value::X, Round::Down)),
        "LOAD r0, #0\nEQ r1, ctx.x, #0\nJUMP_IF r1, #4\nDIV r0, #6, ctx.x\n\
         GAIN_LIFE ctx.controller, r0",
    );
    is(
        ex(Expr::Div(Value::X, Value::Fixed(0), Round::Up)),
        "LOAD r0, #0\nGAIN_LIFE ctx.controller, r0",
    );
}

/// The `prop` code `GET` reads for a life total is the one the op text names.
#[test]
fn life_is_the_get_property_six() {
    assert_eq!(LIFE, 6);
    is(
        ex(Expr::Life(PlayerRef::Target(0))),
        "GET r1, r0, #6\nGAIN_LIFE ctx.controller, r1",
    );
}

/// The greatest power among a set: a loop over its filter keeping the
/// largest; an empty set leaves the 0 it started with.
#[test]
fn the_greatest_is_a_loop_keeping_the_largest() {
    is(
        ex(Expr::Most(Prop::Power, mine())),
        &format!(
            "LOAD r0, #0\nFOR_EACH_OBJ r1, #0, #5\nGET r2, r1, #{POWER}\nMAX r0, r0, r2\n\
             NEXT #1\nGAIN_LIFE ctx.controller, r0"
        ),
    );
}

/// A total over a set is a loop adding; "other" skips the source ahead of
/// the `GET`.
#[test]
fn a_total_is_a_loop_adding_and_other_skips_the_source() {
    is(
        ex(Expr::Sum(Prop::Toughness, mine())),
        &format!(
            "LOAD r0, #0\nFOR_EACH_OBJ r1, #0, #5\nGET r2, r1, #{TOUGHNESS}\nADD r0, r0, r2\n\
             NEXT #1\nGAIN_LIFE ctx.controller, r0"
        ),
    );
    is(
        ex(Expr::Sum(Prop::ManaValue, others())),
        &format!(
            "LOAD r0, #0\nFOR_EACH_OBJ r1, #0, #8\nEQ r3, r1, ctx.self\nJUMP_IF_NOT r3, #5\n\
             JUMP #7\nGET r2, r1, #{}\nADD r0, r0, r2\nNEXT #1\n\
             GAIN_LIFE ctx.controller, r0",
            prop::MANA_VALUE
        ),
    );
}

/// CR 102.1: a count of players is a loop over seats adding one each.
#[test]
fn a_count_of_players_is_a_loop_over_seats() {
    is(
        ex(Expr::Players(PlayerSet::Opponents(PlayerRef::You))),
        "LOAD r0, #0\nFOR_EACH_SEAT r1, #1, #4\nADD r0, r0, #1\nNEXT #1\n\
         GAIN_LIFE ctx.controller, r0",
    );
    is(
        ex(Expr::Players(PlayerSet::All)),
        "LOAD r0, #0\nFOR_EACH_SEAT r1, #0, #4\nADD r0, r0, #1\nNEXT #1\n\
         GAIN_LIFE ctx.controller, r0",
    );
}

/// "Each opponent loses life equal to the number of opponents": the count
/// is computed before the batch opens.
#[test]
fn a_count_feeds_a_batched_effect() {
    let b = Body {
        targets: Vec::new(),
        effects: vec![Effect::LoseLife(
            PlayerSet::Opponents(PlayerRef::You),
            ex(Expr::Players(PlayerSet::Opponents(PlayerRef::You))),
        )],
        ..Default::default()
    };
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    let want = assemble_text(
        "LOAD r0, #0\nFOR_EACH_SEAT r1, #1, #4\nADD r0, r0, #1\nNEXT #1\nBATCH_OPEN\n\
         FOR_EACH_SEAT r2, #1, #8\nLOSE_LIFE r2, r0\nNEXT #5\nBATCH_CLOSE\nRET",
    )
    .expect("assembles");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"));
}

/// A number the damage effect reads: "twice X" to a target.
#[test]
fn damage_of_twice_x_reads_the_product() {
    let b = Body {
        targets: Vec::new(),
        effects: vec![Effect::Damage {
            to: Recipient::Target(0),
            amount: ex(Expr::Mul(Value::Fixed(2), Value::X)),
        }],
        ..Default::default()
    };
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    assert!(c.x, "it reads X");
    let want =
        assemble_text("MUL r1, #2, ctx.x\nDEAL_DAMAGE ctx.self, r0, r1\nRET").expect("assembles");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"));
}

/// Nine numbers that are all still to be added are more than the engine has registers for.
#[test]
fn a_routine_past_its_registers_refuses() {
    let part = |k| ex(Expr::Mul(Value::Fixed(k), Value::X));
    let mut n = part(2);
    for k in 3..11 {
        n = ex(Expr::Add(part(k), n));
    }
    assert_eq!(gain(n).err(), Some("compile:registers".to_owned()));
}

/// Nine numbers of which each is read by the next one only are written over each other
/// (`gx-compile::routine::fit`): the amount gained is still the last.
#[test]
fn a_long_sum_reuses_its_registers() {
    let mut n = ex(Expr::Mul(Value::Fixed(2), Value::X));
    for _ in 0..8 {
        n = ex(Expr::Add(n, Value::X));
    }
    let c = gain(n).expect("compiles");
    let text: Vec<String> = c
        .ops
        .iter()
        .map(|o| gx_prog::op::Instr::decode(*o).expect("decodes").to_string())
        .collect();
    let mut last = text[0][4..6].to_owned();
    assert_eq!(text[0], format!("MUL {last}, #2, ctx.x"));
    for l in &text[1..9] {
        assert!(l.ends_with(&format!(", {last}, ctx.x")), "{text:?}");
        last = l[4..6].to_owned();
    }
    assert_eq!(text[9], format!("GAIN_LIFE ctx.controller, {last}"));
}
