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

fn any_amount(resource: &str, actor: &str) -> Value {
    json(&format!(
        r#"{{"kind":"PayAnyAmount","args":{{"actor":{{"kind":"One","args":{{"kind":"{actor}"}}}},
        "resource":"{resource}"}}}}"#
    ))
}

#[test]
fn a_payment_of_any_amount_of_energy_is_one_pay_of_the_unit() {
    use gx_front::ir::cost::Cost;
    use gx_front::ir::pay::Pay;
    let want = Effect::Pay(Box::new(Pay {
        cost: Cost {
            parts: vec![CostPart::PayEnergyAnyAmount],
        },
    }));
    assert_eq!(
        effects_of(&any_amount("Energy", "AbilityController")),
        Ok(vec![want])
    );
}

#[test]
fn a_payment_of_any_amount_of_another_resource_or_by_another_player_stays_refused() {
    assert!(effects_of(&any_amount("Life", "AbilityController")).is_err());
    assert!(effects_of(&any_amount("Energy", "TargetPlayer")).is_err());
}

#[test]
fn an_optional_payment_of_energy_names_its_counters() {
    use gx_front::ir::cost::Cost;
    use gx_front::ir::pay::Pay;
    let op = json(
        r#"{"kind":"PayCost","args":{"optional":true,"player":{"kind":"AbilityController"},
        "cost":{"parts":[{"Energy":{"kind":"Constant","args":2}}]}}}"#,
    );
    let want = Effect::Pay(Box::new(Pay {
        cost: Cost {
            parts: vec![CostPart::PayEnergy(2)],
        },
    }));
    assert_eq!(effects_of(&op), Ok(vec![want]));
}

/// CR 107.14: "whenever you get {E}" lowers to the one event of getting
/// energy, with the players it names; an object in it is a shape the lowering
/// does not take. On main it refused `PlayerEvent::GetsEnergy`.
#[test]
fn getting_energy_is_one_event_of_its_players() {
    use gx_front::ir::ability::TriggerEvent;
    use gx_front::lower::ability::trigger_event;
    assert!(LOWERED.contains(&"PlayerEvent::GetsEnergy"));
    let you = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
    let ev = json(&format!(
        r#"{{"Player":{{"event":"GetsEnergy","objects":null,"players":{you}}}}}"#
    ));
    assert_eq!(
        trigger_event(&ev),
        Ok(TriggerEvent::GetsEnergy(PlayerSet::One(PlayerRef::You)))
    );
    let with_objects = json(&format!(
        r#"{{"Player":{{"event":"GetsEnergy","objects":{{"kind":"Any"}},"players":{you}}}}}"#
    ));
    assert!(trigger_event(&with_objects).is_err());
}

fn get_energy_replacement(actor: &str, amount: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Replacement","args":{{"active":"Battlefield",
        "event":{{"Player":{{"event":"GetEnergy","players":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}},
        "body":{{"instructions":[
        {{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"ModifyEvent","args":{{"change":"Cancel"}}}}}}}},
        {{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"Keyword","args":{{
        "action":{{"GainEnergy":{{"amount":{amount}}}}},
        "actor":{{"kind":"One","args":{{"kind":"{actor}"}}}}}}}}}}}}]}}}}}}"#
    ))
}

#[test]
fn getting_n_times_the_energy_is_one_replacement() {
    use gx_front::ir::ability::{Ability, Repl};
    let twice = r#"{"kind":"Multiply","args":[{"kind":"Constant","args":2},{"kind":"EventAmount"}]}"#;
    assert_eq!(
        gx_front::lower::ability::ability(&get_energy_replacement("AbilityController", twice)),
        Ok(Ability::Replacement(Repl::GetEnergyTimes(2)))
    );
    // Another actor, or an amount that is not a multiple of the event's, keeps the refusal.
    assert!(gx_front::lower::ability::ability(&get_energy_replacement("TargetPlayer", twice)).is_err());
    let plus = r#"{"kind":"Add","args":[{"kind":"Constant","args":2},{"kind":"EventAmount"}]}"#;
    assert!(gx_front::lower::ability::ability(&get_energy_replacement("AbilityController", plus)).is_err());
}

/// CR 107.14, 118.12: "one or more" keeps its least amount. On main it was the
/// payment of any amount.
#[test]
fn a_payment_of_one_or_more_energy_is_not_a_payment_of_any_amount() {
    use gx_front::ir::cost::Cost;
    use gx_front::ir::pay::Pay;
    let op = r#"{"kind":"PayCost","args":{"optional":true,"player":{"kind":"AbilityController"},
        "cost":{"parts":["EnergyOneOrMore"]}}}"#;
    let want = Effect::Pay(Box::new(Pay {
        cost: Cost {
            parts: vec![CostPart::PayEnergyOneOrMore],
        },
    }));
    assert_eq!(effects_of(&json(op)), Ok(vec![want]));
}

#[test]
fn an_optional_payment_of_any_amount_of_energy_by_a_player_action_is_one_pay_of_the_unit() {
    use gx_front::ir::cost::Cost;
    use gx_front::ir::pay::Pay;
    let op = r#"{"kind":"PayCost","args":{"optional":true,"player":{"kind":"AbilityController"},
        "cost":{"parts":[{"PlayerAction":{"player":{"kind":"AbilityController"},"body":{"instructions":[
        {"kind":"Effect","args":{"result":4294967294,"operation":{"kind":"PayAnyAmount","args":{
        "actor":{"kind":"One","args":{"kind":"AbilityController"}},"resource":"Energy"}}}}]}}}]}}}"#;
    let want = Effect::Pay(Box::new(Pay {
        cost: Cost {
            parts: vec![CostPart::PayEnergyAnyAmount],
        },
    }));
    assert_eq!(effects_of(&json(op)), Ok(vec![want]));
}
