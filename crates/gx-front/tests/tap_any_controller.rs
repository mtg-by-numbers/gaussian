//! `gx-front::lower::lanes::m1p_choose::lower_tap_any` controller-clause guard
//! (CR 109.5, 110.2, 608.2d, 701.26a): a `ChooseObjects` -> `SetTapped` pair
//! lowered to `Effect::TapAnyNumber` must carry `Filter::Controller(Relation::You)`
//! so `CHOOSE_OBJS` never offers permanents controlled by another player.
//! Stand-in parser JSON only; no card names or card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{Filter, ObjSet, Relation, Zone};
use gx_front::json::{Value, parse};
use gx_front::lower::ability::ability;

const YOU_ONE: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const OPP_SET: &str = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;

/// Stand-in attack trigger: "Whenever this creature attacks, tap any number of
/// <filter>. This creature gets +1/+1 until end of turn for each creature tapped
/// this way."
fn attack_tap_any(filter_json: &str) -> Value {
    let s = format!(
        r#"{{"kind":"Triggered","args":{{"announcement":{{"modes":null,"targets":[]}},
        "event":{{"Object":{{"event":"Attacks","objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}}}}}},
        "intervening_if":null,
        "limits":{{"per_turn":null,"total":null}},
        "body":{{"instructions":[
          {{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"ChooseObjects","args":{{
            "constraints":[],"count":"AnyNumber","player":{{"kind":"AbilityController"}},
            "objects":{{"kind":"Zone","args":{{"filter":{filter_json},"kind":"Permanent",
              "scope":{{"Shared":"Battlefield"}}}}}}}}}}}}}},
          {{"kind":"Effect","args":{{"result":1,"operation":{{"kind":"SetTapped","args":{{
            "objects":{{"kind":"Selected","args":0}},"tapped":true}}}}}}}},
          {{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"CreateContinuousEffect","args":{{
            "affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},
            "changes":[{{"kind":"Pump","args":{{
              "power":{{"kind":"CountObjects","args":{{"kind":"Transition","args":{{"phase":"Before","result":1}}}}}},
              "toughness":{{"kind":"CountObjects","args":{{"kind":"Transition","args":{{"phase":"Before","result":1}}}}}}}}}}],
            "duration":"EndOfTurn","evaluation":"Snapshot","source":{{"kind":"Source"}}}}}}}}}}
        ]}}}}}}"#
    );
    parse(s.as_bytes()).expect("stand-in JSON parses")
}

fn contains_controller_you(f: &Filter) -> bool {
    match f {
        Filter::Controller(Relation::You) => true,
        Filter::AllOf(xs) => xs.iter().any(contains_controller_you),
        _ => false,
    }
}

/// Red on origin/main: a `ChooseObjects` -> `TapAnyNumber` body whose filter
/// omits `ControlledBy` lowered without a controller clause, letting
/// `CHOOSE_OBJS` offer an opponent's untapped creatures (CR 109.5, 110.2).
#[test]
fn tap_any_number_missing_controller_refuses() {
    let missing = r#"{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"Not","args":{"kind":"Tapped"}}]}"#;
    let err = ability(&attack_tap_any(missing))
        .expect_err("a TapAnyNumber filter lacking ControlledBy must refuse");
    assert_eq!(err, "shape:tap any controller");
}

/// A controller clause naming opponents or negating `You` does not restrict
/// candidates to the ability's controller and must refuse.
#[test]
fn tap_any_number_non_you_controller_refuses() {
    let opp = format!(
        r#"{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},{{"kind":"ControlledBy","args":{OPP_SET}}},{{"kind":"Not","args":{{"kind":"Tapped"}}}}]}}"#
    );
    let err = ability(&attack_tap_any(&opp))
        .expect_err("a TapAnyNumber filter controlled by opponents must refuse");
    assert_eq!(err, "shape:tap any controller");

    let not_you = format!(
        r#"{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},{{"kind":"Not","args":{{"kind":"ControlledBy","args":{YOU_ONE}}}}},{{"kind":"Not","args":{{"kind":"Tapped"}}}}]}}"#
    );
    let err = ability(&attack_tap_any(&not_you))
        .expect_err("a negated ControlledBy(You) filter must refuse");
    assert_eq!(err, "shape:tap any controller");
}

/// When `ControlledBy(One(AbilityController))` is present, the attack trigger
/// lowers cleanly to `Effect::TapAnyNumber` carrying `Filter::Controller(You)`.
#[test]
fn tap_any_number_with_controller_you_lowers() {
    let with_ctl = format!(
        r#"{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},{{"kind":"ControlledBy","args":{YOU_ONE}}},{{"kind":"Not","args":{{"kind":"Tapped"}}}}]}}"#
    );
    let lowered = ability(&attack_tap_any(&with_ctl)).expect("valid TapAnyNumber lowers");
    let Ability::Triggered { body, .. } = lowered else {
        panic!("expected triggered ability, got {lowered:?}");
    };
    let [Effect::TapAnyNumber { set, .. }, Effect::Continuous(_)] = body.effects.as_slice() else {
        panic!("expected [TapAnyNumber, Continuous], got {:?}", body.effects);
    };
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = set
    else {
        panic!("expected battlefield zone set, got {set:?}");
    };
    assert!(
        contains_controller_you(filter),
        "expected Filter::Controller(Relation::You), got {filter:?}"
    );
}
