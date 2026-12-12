//! `KeywordAction::TakeExtraTurn` and `KeywordAction::Monstrosity` lower to
//! `KeywordAct` (CR 500.7, 701.37a). The samples are written
//! by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::effect::{Effect, KeywordAct};
use gx_front::ir::filter::PlayerRef;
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
