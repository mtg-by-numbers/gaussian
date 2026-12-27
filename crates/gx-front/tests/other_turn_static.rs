//! "During turns other than yours" on a `Conditional` static (CR 102.1, 500.1,
//! 611.3a): an `ExistsPlayer` whose bound player is the active player lowers
//! to the negated "during your turn" gate. Invented JSON only.

gx_alloc::install!();

use gx_front::json;
use gx_front::lower::ability;
use gx_ir::ability::Ability;
use gx_ir::filter::PlayerSet;
use gx_ir::statics::StaticCond;

const OTHERS: &str = r#"{"kind":"OthersThan","args":{"kind":"AbilityController"}}"#;
const OPPONENTS: &str = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
const ALL: &str = r#"{"kind":"All"}"#;

/// "Some `players` player is the active player", over bound player `bound`.
fn exists_active(players: &str, bound: i32) -> String {
    format!(
        r#"{{"kind":"ExistsPlayer","args":{{"binding":0,"players":{players},"condition":{{"kind":"PlayerIsActive","args":{{"kind":"Bound","args":{bound}}}}}}}}}"#
    )
}

/// The condition one `Conditional` around a pump of the source lowers to, or
/// the refusal.
fn lower_cond(condition: &str) -> Result<StaticCond, String> {
    let pump = r#"{"kind":"Static","args":{"kind":"Ordinary","affected":{"Objects":{"kind":"One","args":{"kind":"Source"}}},"changes":[{"kind":"Pump","args":{"power":{"kind":"Constant","args":0},"toughness":{"kind":"Constant","args":2}}}]}}"#;
    let text = format!(
        r#"{{"kind":"WithPresentation","args":{{"ability":{{"kind":"Conditional","args":{{"condition":{condition},"then":[{pump}],"otherwise":[]}}}}}}}}"#
    );
    let v = json::parse(text.as_bytes()).expect("valid json");
    match ability::ability(&v) {
        Ok(Ability::Static(s)) => Ok(s.cond.expect("the conditional carries a condition")),
        Ok(other) => panic!("expected a static ability, got {other:?}"),
        Err(e) => Err(e),
    }
}

/// CR 102.1, 500.1, 611.3a: another player being active is the static's
/// controller not being active: the negated "during your turn" gate.
#[test]
fn another_player_being_active_is_not_your_turn() {
    for players in [OTHERS, OPPONENTS] {
        assert_eq!(
            lower_cond(&exists_active(players, 0)),
            Ok(StaticCond::Not(Box::new(StaticCond::DuringYourTurn)))
        );
    }
}

/// A binding the test does not name, or a set not taken from the controller, is no such reading;
/// of all players, one is asked for whose turn it is.
#[test]
fn a_stray_binding_stays_refused() {
    let some = StaticCond::SomePlayer(PlayerSet::All, Box::new(StaticCond::DuringYourTurn));
    assert_eq!(lower_cond(&exists_active(ALL, 0)), Ok(some));
    for c in [
        exists_active(OTHERS, 1),
        exists_active(r#"{"kind":"OthersThan","args":{"kind":"Source"}}"#, 0),
    ] {
        assert_eq!(lower_cond(&c), Err("Condition::ExistsPlayer".to_owned()));
    }
}
