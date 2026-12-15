//! `KeywordAction::TakeExtraTurn` and `KeywordAction::Monstrosity` lower to
//! `KeywordAct` (CR 500.7, 701.37a). The samples are written
//! by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::effect::{Effect, KeywordAct};
use gx_front::ir::filter::{ObjRef, ObjSet, PlayerRef};
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower::ability::effects_of;

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const TARGET: &str = r#"{"kind":"One","args":{"kind":"Target","args":{"slot":0,"index":0}}}"#;

fn keyword(action: &str, actor: &str) -> Value {
    let s = format!(r#"{{"kind":"Keyword","args":{{"action":{action},"actor":{actor}}}}}"#);
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn act(a: KeywordAct) -> Effect {
    Effect::KeywordAct(Box::new(a))
}

/// Red on origin/main: `KeywordAction::TakeExtraTurn` refuses.
#[test]
fn you_take_an_extra_turn() {
    let op = keyword(r#"{"TakeExtraTurn":{"times":null}}"#, YOU);
    assert_eq!(effects_of(&op), Ok(vec![act(KeywordAct::ExtraTurn(PlayerRef::You))]));
}

#[test]
fn a_target_player_takes_it() {
    let op = keyword(r#"{"TakeExtraTurn":{"times":null}}"#, TARGET);
    assert_eq!(
        effects_of(&op),
        Ok(vec![act(KeywordAct::ExtraTurn(PlayerRef::Target(0)))])
    );
}

#[test]
fn two_extra_turns_are_two_actions() {
    let times = r#"{"TakeExtraTurn":{"times":{"kind":"Constant","args":2}}}"#;
    let one = act(KeywordAct::ExtraTurn(PlayerRef::Target(0)));
    assert_eq!(effects_of(&keyword(times, TARGET)), Ok(vec![one.clone(), one]));
}

#[test]
fn a_count_that_is_not_a_constant_refuses() {
    let times = r#"{"TakeExtraTurn":{"times":{"kind":"AnnouncedX"}}}"#;
    assert!(effects_of(&keyword(times, YOU)).is_err());
}

/// Red on origin/main: `KeywordAction::Monstrosity` refuses.
#[test]
fn monstrosity_n_of_the_source() {
    let m = r#"{"Monstrosity":{"amount":{"kind":"Constant","args":3},"subject":null}}"#;
    assert_eq!(
        effects_of(&keyword(m, YOU)),
        Ok(vec![act(KeywordAct::Monstrosity(Num::Fixed(3)))])
    );
}

#[test]
fn monstrosity_x_reads_the_announced_x() {
    let m = r#"{"Monstrosity":{"amount":{"kind":"AnnouncedX"},"subject":null}}"#;
    assert_eq!(
        effects_of(&keyword(m, YOU)),
        Ok(vec![act(KeywordAct::Monstrosity(Num::X))])
    );
}

#[test]
fn monstrosity_of_another_subject_refuses() {
    let m = r#"{"Monstrosity":{"amount":{"kind":"Constant","args":3},"subject":{"kind":"Source"}}}"#;
    assert!(effects_of(&keyword(m, YOU)).is_err());
}

/// Red on origin/main: `ObjectKeywordAction::PhaseOut` refuses.
#[test]
fn one_object_phases_out() {
    let p = r#"{"PhaseOut":{"object":{"kind":"Source"}}}"#;
    let want = act(KeywordAct::PhaseOut(ObjSet::One(ObjRef::Source)));
    assert_eq!(effects_of(&keyword(p, YOU)), Ok(vec![want]));
}

fn each(until: &str, objects: &str) -> Value {
    let s = format!(
        r#"{{"kind":"KeywordEach","args":{{"action":{{"PhaseOut":{{"until":{until}}}}},
        "actor":{YOU},"objects":{objects}}}}}"#
    );
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// Red on origin/main: `Operation::KeywordEach` refuses.
#[test]
fn a_set_of_permanents_phases_out_together() {
    let objects = r#"{"kind":"Zone","args":{"scope":{"Shared":"Battlefield"},"kind":"Permanent",
        "filter":{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}}}"#;
    let got = effects_of(&each("null", objects)).expect("lowers");
    assert!(matches!(
        got.as_slice(),
        [Effect::KeywordAct(a)] if matches!(&**a, KeywordAct::PhaseOut(ObjSet::Zone { .. }))
    ));
}

#[test]
fn the_chosen_targets_phase_out() {
    let got = effects_of(&each("null", r#"{"kind":"Targets","args":0}"#));
    let want = act(KeywordAct::PhaseOut(ObjSet::One(ObjRef::Target(0))));
    assert_eq!(got, Ok(vec![want]));
}

#[test]
fn phasing_out_until_an_event_refuses() {
    let until = r#"{"WhileOnBattlefield":{"kind":"Source"}}"#;
    assert!(effects_of(&each(until, r#"{"kind":"Targets","args":0}"#)).is_err());
}

#[test]
fn becomes_monstrous_event_lowers() {
    let ev = parse(
        br#"{"Object":{"event":"BecomesMonstrous","objects":{"kind":"SameObject","args":{"kind":"Source"}}}}"#,
    )
    .expect("sample JSON parses");
    assert_eq!(
        gx_front::lower::ability::trigger_event(&ev),
        Ok(gx_front::ir::ability::TriggerEvent::BecomesMonstrous(
            gx_front::ir::filter::Filter::SameObject(ObjRef::Source)
        ))
    );
}
