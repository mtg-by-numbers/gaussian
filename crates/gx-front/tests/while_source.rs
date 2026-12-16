//! A continuous effect "for as long as the source stays on the battlefield"
//! lowers to `Duration::WhileSourceOnBattlefield` (CR 611.2b, 400.7); every
//! other container of that duration keeps its refusal by name. Invented
//! shapes, and real cards when the release is linked.

gx_alloc::install!();

use gx_front::ir::continuous::{Continuous, Duration};
use gx_front::ir::effect::Effect;
use gx_front::json::{Value, parse};
use gx_front::lower::effects::effect;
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

#[test]
fn the_source_staying_lowers_to_its_own_duration() {
    let r = effect(&grant(r#"{"WhileOnBattlefield":{"kind":"Source"}}"#));
    let Ok(Effect::Continuous(Continuous { duration, .. })) = r else {
        panic!("lowers: {r:?}");
    };
    assert_eq!(duration, Duration::WhileSourceOnBattlefield);
}

/// Another object staying, or an argument beyond the source, is not it.
#[test]
fn another_object_staying_stays_refused() {
    for d in [
        r#"{"WhileOnBattlefield":{"kind":"Target"}}"#,
        r#"{"WhileOnBattlefield":null}"#,
        r#"{"WhileControlled":{"kind":"Source"}}"#,
    ] {
        assert!(effect(&grant(d)).is_err(), "{d}");
    }
}

/// Lower: a control change, a loss of abilities and a play permission for as
/// long as the source stays. Refuse by the same name: the other containers.
const LOWER: [&str; 3] = [
    "5881aac2-4f31-45cb-bdb5-64a29ec23316",
    "5ad8963b-8091-4787-9147-20a1fe7bf0fb",
    "6e51a0b2-e07f-4c9d-b055-dd1dcd2e29d4",
];
const REFUSE: [&str; 3] = [
    "8491de1e-dc37-4a89-b4f7-56a2c668f0fc",
    "d9f01177-2237-475e-ad91-114bfae077ce",
    "00bf9859-d5bf-455a-a4be-965ea4250c7e",
];

#[test]
fn real_cards_lower_or_keep_the_refusal() {
    use gx_front::lower::verdicts;
    let Some(dir) = ogram::default_dir() else {
        println!("while_source: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let v = verdicts(&rel).expect("verdicts");
    for id in LOWER {
        assert!(v[id].is_empty(), "{id} lowers: {:?}", v[id]);
    }
    for id in REFUSE {
        assert!(
            v[id].iter().any(|r| r == "Duration::WhileOnBattlefield"),
            "{id} keeps its refusal: {:?}",
            v[id]
        );
    }
}

/// "For as long as you control the source" lowers to its own duration; another
/// player's control, or another object, stays refused (CR 611.2b, 800.4a).
#[test]
fn you_controlling_the_source_lowers_to_its_own_duration() {
    let ok = r#"{"WhileControlled":{"object":{"kind":"Source"},"player":{"kind":"AbilityController"}}}"#;
    let r = effect(&grant(ok));
    let Ok(Effect::Continuous(Continuous { duration, .. })) = r else {
        panic!("lowers: {r:?}");
    };
    assert_eq!(duration, Duration::WhileYouControlSource);
    for d in [
        r#"{"WhileControlled":{"object":{"kind":"Target"},"player":{"kind":"AbilityController"}}}"#,
        r#"{"WhileControlled":{"object":{"kind":"Source"},"player":{"kind":"Target"}}}"#,
        r#"{"WhileControlled":null}"#,
    ] {
        assert!(effect(&grant(d)).is_err(), "{d}");
    }
}
