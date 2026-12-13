//! Energy (CR 107.14): `KeywordAction::GainEnergy` lowers to a player-counter
//! placement of kind `Counter::Energy`, and the cost part `Energy` to
//! `CostPart::PayEnergy`. On main both refused by kind. The samples are
//! written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::cost::CostPart;
use gx_front::ir::effect::{Counter, Effect};
use gx_front::ir::filter::{PlayerRef, PlayerSet};
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower::LOWERED;
use gx_front::lower::ability::{cost, effects_of};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn gain(amount: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Keyword","args":{{"action":{{"GainEnergy":{{"amount":{amount}}}}},
        "actor":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}}"#
    ))
}

#[test]
fn both_kinds_are_lowered() {
    assert!(LOWERED.contains(&"CostPart::Energy"));
    assert!(LOWERED.contains(&"KeywordAction::GainEnergy"));
}

#[test]
fn a_gain_puts_energy_counters_on_its_actor() {
    let want = Effect::PutPlayerCounters {
        players: PlayerSet::One(PlayerRef::You),
        counter: Counter::Energy,
        count: Num::Fixed(3),
    };
    let amount = r#"{"kind":"Constant","args":3}"#;
    assert_eq!(effects_of(&gain(amount)), Ok(vec![want]));
}

#[test]
fn a_cost_part_names_its_energy() {
    let c = cost(&json(
        r#"{"parts":["TapSymbol",{"Energy":{"kind":"Constant","args":3}}]}"#,
    ))
    .expect("lowers");
    assert_eq!(c.parts, vec![CostPart::Tap, CostPart::PayEnergy(3)]);
}

#[test]
fn an_energy_cost_of_none_or_too_many_refuses() {
    for n in ["0", "256"] {
        let s = format!(r#"{{"parts":[{{"Energy":{{"kind":"Constant","args":{n}}}}}]}}"#);
        assert!(cost(&json(&s)).is_err(), "{n}");
    }
}
