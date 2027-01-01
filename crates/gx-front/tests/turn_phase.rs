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

/// CR 500.7, 608.2h: a number that the effect finds as it resolves is that many turns.
#[test]
fn a_count_that_is_not_a_constant_repeats_the_turn() {
    let times = r#"{"TakeExtraTurn":{"times":{"kind":"AnnouncedX"}}}"#;
    let one = act(KeywordAct::ExtraTurn(PlayerRef::You));
    assert_eq!(
        effects_of(&keyword(times, YOU)),
        Ok(vec![Effect::Repeat(Num::X, vec![one])])
    );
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

/// CR 610.4: until the ability's own source leaves; until any other object does refuses.
#[test]
fn phasing_out_until_the_source_leaves_is_its_own_act() {
    let targets = r#"{"kind":"Targets","args":0}"#;
    let got = effects_of(&each(r#"{"WhileOnBattlefield":{"kind":"Source"}}"#, targets));
    let want = act(KeywordAct::PhaseOutUntilLeaves {
        objects: ObjSet::One(ObjRef::Target(0)),
        tapped: false,
    });
    assert_eq!(got, Ok(vec![want]));
    let other = r#"{"WhileOnBattlefield":{"kind":"EventSubject"}}"#;
    assert!(effects_of(&each(other, targets)).is_err());
}

/// An action done to each of a set is read by its own name or refused by it, never taken for another
/// (CR 702.99a, 701.15b, 701.50a). The reader alone is asked: the lists of kinds have no part in it.
#[test]
fn an_action_to_each_that_is_not_read_refuses_by_its_name() {
    for name in ["Ungoad", "TurnFaceDown", "Connive", "UnlockDoor", "PhaseIn"] {
        let s = format!(
            r#"{{"kind":"KeywordEach","args":{{"action":"{name}","actor":{YOU},"objects":{{"kind":"Targets","args":0}}}}}}"#
        );
        let op = parse(s.as_bytes()).expect("sample JSON parses");
        assert_eq!(effects_of(&op), Err(format!("ObjectKeywordAction::{name}")));
    }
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

#[test]
fn skip_next_lowers_supported_parts_and_actors() {
    for (part, code) in [
        ("UntapStep", 0),
        ("DrawStep", 2),
        ("CombatPhase", 3),
        ("Turn", 4),
    ] {
        let op = keyword(&format!(r#"{{"Skip":{{"part":"{part}","times":null}}}}"#), YOU);
        assert_eq!(
            effects_of(&op),
            Ok(vec![act(KeywordAct::SkipNext {
                player: PlayerRef::You,
                part: code,
            })])
        );
    }
    let op = keyword(r#"{"Skip":{"part":"DrawStep","times":null}}"#, TARGET);
    assert_eq!(
        effects_of(&op),
        Ok(vec![act(KeywordAct::SkipNext {
            player: PlayerRef::Target(0),
            part: 2,
        })])
    );
    let twice = keyword(
        r#"{"Skip":{"part":"Turn","times":{"kind":"Constant","args":2}}}"#,
        YOU,
    );
    let one = act(KeywordAct::SkipNext {
        player: PlayerRef::You,
        part: 4,
    });
    assert_eq!(effects_of(&twice), Ok(vec![one.clone(), one]));
}

#[test]
fn the_combat_phases_of_one_turn_are_a_rule_of_the_player_for_that_turn() {
    use gx_ir::ability::{Ability, Repl};
    use gx_ir::continuous::Duration;
    let of = |part: &str, times: &str| {
        let skip = format!(r#"{{"Skip":{{"part":"{part}","times":{times}}}}}"#);
        effects_of(&keyword(&skip, YOU))
    };
    for (part, next, until) in [
        ("CombatPhaseThisTurn", true, Duration::EndOfTurn),
        (
            "AllCombatPhasesNextTurn",
            false,
            Duration::DuringNextTurnOf(PlayerRef::You),
        ),
    ] {
        let rule = Effect::SeatAbility(Box::new(gx_ir::effect::SeatAbility {
            seat: PlayerRef::You,
            ability: Ability::Replacement(Repl::SkipCombat { next }),
            until,
            next_spell: false,
        }));
        assert_eq!(of(part, "null"), Ok(vec![rule]));
        assert!(of(part, r#"{"kind":"Constant","args":2}"#).is_err());
    }
}

#[test]
fn skip_next_refuses_bad_times_and_non_single_actors() {
    for times in [
        r#"{"kind":"Constant","args":0}"#,
        r#"{"kind":"Constant","args":5}"#,
        r#"{"kind":"AnnouncedX"}"#,
    ] {
        let op = keyword(&format!(r#"{{"Skip":{{"part":"Turn","times":{times}}}}}"#), YOU);
        assert_eq!(effects_of(&op), Err("shape:skip times".to_owned()));
    }
    let op = keyword(r#"{"Skip":{"part":"Turn","times":null}}"#, r#"{"kind":"All"}"#);
    assert_eq!(effects_of(&op), Err("shape:skip actor".to_owned()));
}

#[test]
fn skip_this_turn_lowers_step_parts() {
    for (part, code) in [
        ("UntapStepThisTurn", 0),
        ("UpkeepStepThisTurn", 1),
        ("DrawStepThisTurn", 2),
    ] {
        let op = keyword(&format!(r#"{{"Skip":{{"part":"{part}","times":null}}}}"#), YOU);
        assert_eq!(
            effects_of(&op),
            Ok(vec![act(KeywordAct::SkipThisTurn {
                player: PlayerRef::You,
                part: code,
            })])
        );
    }
}
