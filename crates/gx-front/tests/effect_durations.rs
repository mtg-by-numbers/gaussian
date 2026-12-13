//! A continuous effect "until your next turn" lowers to
//! `Duration::UntilYourNextTurn` (CR 611.2a, 500.1); the same duration of
//! another player stays refused by name. Invented shapes, and real cards when
//! the release is linked.

gx_alloc::install!();

use gx_front::ir::continuous::{Continuous, Duration};
use gx_front::ir::effect::{Effect, Recipient};
use gx_front::json::{Value, parse};
use gx_front::lower::effects::{effect, effects_of};
use gx_front::lower::{self};
use gx_front::ogram::{self, Release};

const TARGET: &str = r#"{"kind":"One","args":{"kind":"Target","args":{"slot":0,"index":0}}}"#;

/// A keyword given to target 0 for `duration`.
fn grant(duration: &str) -> Value {
    parse(
        format!(
            r#"{{"source":{{"kind":"Source"}},"duration":{duration},"evaluation":"Snapshot",
            "affected":{{"Objects":{TARGET}}},
            "changes":[{{"kind":"GrantKeyword","args":{{"kind":"Reach"}}}}]}}"#
        )
        .as_bytes(),
    )
    .expect("sample JSON parses")
}

/// The ability's controller's next turn: the duration of the effect.
#[test]
fn your_next_turn_lowers_to_its_own_duration() {
    let a = grant(r#"{"UntilNextTurn":{"kind":"AbilityController"}}"#);
    let r = effect(&a);
    let Ok(Effect::Continuous(Continuous { duration, on, .. })) = r else {
        panic!("lowers: {r:?}");
    };
    assert_eq!(duration, Duration::UntilYourNextTurn);
    assert_eq!(on, Recipient::Target(0));
    let all = effects_of(&a).expect("lowers");
    let [Effect::Continuous(c)] = all.as_slice() else {
        panic!("one effect");
    };
    assert_eq!(c.duration, Duration::UntilYourNextTurn);
    for d in [r#""EndOfTurn""#, r#""Indefinite""#] {
        let Ok(Effect::Continuous(c)) = effect(&grant(d)) else { panic!("lowers") };
        assert_ne!(c.duration, Duration::UntilYourNextTurn, "{d}");
    }
}

/// Another player's turn, or an extra argument, is not "your next turn".
#[test]
fn another_players_next_turn_stays_refused() {
    for d in [
        r#"{"UntilNextTurn":{"kind":"TargetPlayer"}}"#,
        r#"{"UntilNextTurn":{"kind":"AbilityController","args":{"x":1}}}"#,
        r#"{"UntilNextTurn":null}"#,
    ] {
        assert_eq!(
            effect(&grant(d)),
            Err("Duration::UntilNextTurn".to_owned()),
            "{d}"
        );
    }
}

/// Cards of the issue's table that lower with this duration: a size change on
/// a target, on some or on all creatures; a keyword; a created token and a
/// returned card as the subject; an attack tax.
const CARDS: [&str; 8] = [
    "1d00e54a-5897-43dc-9c38-a0e2ce6a7433",
    "832fbb1f-0ff5-4d6c-b1ee-2231923a6f64",
    "00ba96e0-42a7-432a-a500-5e607d75a358",
    "66b46257-b64c-4672-bf47-12bf0bcd6f8f",
    "de6e4aa2-23f1-46e5-a061-05522944e0c6",
    "62cca25f-3bf7-4b67-97d5-280bf2544722",
    "e9fa3e3c-4a7e-4a18-b2ef-15d53ff55321",
    "efd8dc6c-8233-45b2-99bd-e38ca2e0b35f",
];

#[test]
fn real_cards_lower_with_the_duration() {
    let Some(dir) = ogram::default_dir() else {
        println!("effect_durations: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached_shared(&rel).expect("census");
    for id in CARDS {
        assert!(all.iter().any(|l| l.oracle_id == id), "{id} lowers");
    }
}
