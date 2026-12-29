//! Lowering for a die rolled once and its result (CR 706.1a, 706.2, 706.3a,
//! 706.4): the roll is kept as one number, and each row of a table reads it.

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower::ability;
use gx_ir::arith::Expr;
use gx_ir::effect::{Dice, Effect};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const RESULT: &str = r#"{"kind":"DieResult","args":0}"#;

fn roll(times: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"Keyword","args":{{
            "action":{{"RollDie":{{"sides":20,"times":{times}}}}},"actor":{YOU}}}}}}}}}"#
    )
}

fn gain(amount: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"GainLife","args":{{
            "amount":{amount},"players":{YOU}}}}}}}}}"#
    )
}

/// "`left` at least 15: gain `amount`."
fn row(left: &str, amount: &str) -> String {
    format!(
        r#"{{"kind":"If","args":{{"condition":{{"kind":"Compare","args":{{"left":{left},
            "test":{{"kind":"Compare","args":{{"comparison":"GreaterOrEqual",
            "value":{{"kind":"Constant","args":15}}}}}}}}}},
            "then":{{"instructions":[{}]}},"otherwise":{{"instructions":[]}}}}}}"#,
        gain(amount)
    )
}

fn plus(n: u8) -> String {
    format!(r#"{{"kind":"Add","args":[{RESULT},{{"kind":"Constant","args":{n}}}]}}"#)
}

fn lower(ins: &[String]) -> Result<Vec<Effect>, String> {
    let body = format!(r#"{{"instructions":[{}]}}"#, ins.join(","));
    let v = parse(body.as_bytes()).expect("sample JSON parses");
    ability::body(Some(&v), Vec::new()).map(|b| b.effects)
}

fn d20() -> Value {
    Value::Expr(Box::new(Expr::RollDie(20)))
}

fn life(n: Value) -> Effect {
    Effect::GainLife(PlayerSet::One(PlayerRef::You), n)
}

#[test]
fn a_roll_is_one_number_its_table_and_its_effects_read() {
    let e = lower(&[roll("null"), row(RESULT, r#"{"kind":"Constant","args":2}"#), gain(RESULT)]);
    let e = e.expect("lowers");
    assert_eq!(e[0], Effect::BindValue(128, d20()));
    let Effect::If { cond, then, .. } = &e[1] else {
        panic!("a row is one test: {:?}", e[1]);
    };
    let kept = Value::Bound(128);
    assert_eq!(*cond, Cond::Compare(kept.clone(), Cmp::Ge, Value::Fixed(15)));
    assert_eq!(*then, vec![life(Value::Fixed(2))]);
    assert_eq!(e[2], life(kept));
}

/// CR 706.2, 706.3b: what is added is part of the result, once.
#[test]
fn what_is_added_to_a_roll_is_kept_with_it() {
    let two = r#"{"kind":"Constant","args":2}"#;
    let e = lower(&[roll("null"), row(&plus(3), two), row(&plus(3), two)]).expect("lowers");
    let sum = Expr::Add(d20(), Value::Fixed(3));
    assert_eq!(e[0], Effect::BindValue(128, Value::Expr(Box::new(sum))));
    assert_eq!(e[1], e[2]);
}

/// CR 706.1: several dice of one instruction are one roll, and nothing is kept that nothing reads.
#[test]
fn several_dice_of_one_instruction_are_one_roll() {
    let two = r#"{"kind":"Constant","args":2}"#;
    let e = lower(&[roll(two), gain(two)]).expect("lowers");
    let dice = Dice {
        who: PlayerRef::You,
        sides: 20,
        times: Value::Fixed(2),
        keep: Vec::new(),
    };
    assert_eq!(e, vec![Effect::RollDice(Box::new(dice)), life(Value::Fixed(2))]);
}

#[test]
fn other_rolls_are_refused_by_name() {
    let two = r#"{"kind":"Constant","args":2}"#;
    // How many dice there are is read from another roll, and a roll that follows several dice.
    let counted = lower(&[roll(r#"{"kind":"Dice","args":"Total"}"#)]);
    assert_eq!(counted, Err("shape:roll several dice".into()));
    let again = lower(&[roll(two), roll("null")]);
    assert_eq!(again, Err("shape:roll after a roll".into()));
    // Two modifiers of one roll, and a modified roll read without its own.
    for other in [row(&plus(4), two), row(RESULT, two), gain(RESULT)] {
        let e = lower(&[roll("null"), row(&plus(3), two), other]);
        assert_eq!(e, Err("shape:roll modifier".into()));
    }
}
