//! A continuous effect "for as long as the source stays on the battlefield"
//! lowers to `Duration::WhileSourcePhasedIn` (CR 611.2b, 400.7); every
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
    grant_and(duration, "")
}

/// [`grant`], with the changes `first` before the keyword, each with its comma.
fn grant_and(duration: &str, first: &str) -> Value {
    parse(
        format!(
            r#"{{"source":{{"kind":"Source"}},"duration":{duration},"evaluation":"Snapshot",
            "affected":{{"Objects":{TARGET}}},
            "changes":[{first}{{"kind":"GrantKeyword","args":{{"kind":"Reach"}}}}]}}"#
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
    assert_eq!(duration, Duration::WhileSourcePhasedIn);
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
/// long as the source stays, and permanents phased out until it leaves (CR 610.4). Stay refused, each by its own reader: the other containers.
const LOWER: [&str; 4] = [
    "5881aac2-4f31-45cb-bdb5-64a29ec23316",
    "5ad8963b-8091-4787-9147-20a1fe7bf0fb",
    "6e51a0b2-e07f-4c9d-b055-dd1dcd2e29d4",
    "8491de1e-dc37-4a89-b4f7-56a2c668f0fc",
];
const REFUSE: [&str; 2] = [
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
        assert!(!v[id].is_empty(), "{id} keeps a refusal: {:?}", v[id]);
    }
    // PR 3: while the source remains tapped lowers; a target staying tapped keeps its refusal.
    assert!(
        v["0cd5eef6-6830-4c6d-8578-2726900c39a5"].is_empty(),
        "0cd5eef6-6830-4c6d-8578-2726900c39a5 lowers: {:?}",
        v["0cd5eef6-6830-4c6d-8578-2726900c39a5"]
    );
    assert!(
        v["693c071a-d6b5-4a96-8fe3-8c61fa9406bc"]
            .iter()
            .any(|r| r == "Duration::WhileMatches"),
        "693c071a-d6b5-4a96-8fe3-8c61fa9406bc keeps its refusal: {:?}",
        v["693c071a-d6b5-4a96-8fe3-8c61fa9406bc"]
    );
    // PR 4: while the affected object has a counter lowers for the two that
    // name a kind the engine has; the third keeps its cost refusal.
    for id in [
        "1e8d9d0c-185b-4149-9ec9-74a2f2fe8764",
        "867dbd5a-c3cf-41ce-980b-c9babc6f30f2",
    ] {
        assert!(v[id].is_empty(), "{id} lowers: {:?}", v[id]);
    }
}

/// "For as long as it has a counter" on the one object the effect affects
/// lowers to its own duration; another object, another comparison, a count
/// above zero and a counter kind the engine has no id for stay refused.
#[test]
fn the_affected_object_having_a_counter_lowers_to_its_own_duration() {
    let when = |obj: &str, cmp: &str, n: u8, k: &str| {
        format!(
            r#"{{"WhileMatches":{{"object":{obj},"filter":{{"kind":"Counters","args":{{"comparison":"{cmp}","kind":{{"Named":"{k}"}},"value":{{"kind":"Constant","args":{n}}}}}}}}}}}"#
        )
    };
    let tgt = r#"{"kind":"Target","args":{"slot":0,"index":0}}"#;
    let ok = when(r#"{"kind":"Affected"}"#, "Greater", 0, "PageCounter");
    for d in [ok.clone(), when(tgt, "Greater", 0, "PageCounter")] {
        let r = effect(&grant(&d));
        let Ok(Effect::Continuous(Continuous { duration, .. })) = r else {
            panic!("lowers: {d}: {r:?}");
        };
        assert_eq!(
            duration,
            Duration::WhileAffectedHasCounter(gx_front::ir::effect::Counter::Page)
        );
    }
    for d in [
        when(r#"{"kind":"Source"}"#, "Greater", 0, "PageCounter"),
        when(
            r#"{"kind":"Target","args":{"slot":1,"index":0}}"#,
            "Greater",
            0,
            "PageCounter",
        ),
        when(r#"{"kind":"Affected"}"#, "Less", 0, "PageCounter"),
        when(r#"{"kind":"Affected"}"#, "Greater", 1, "PageCounter"),
        when(r#"{"kind":"Affected"}"#, "Greater", 0, "NoSuchCounter"),
    ] {
        assert!(effect(&grant(&d)).is_err(), "{d}");
    }
}

/// "For as long as you control the source" lowers to its own duration; another
/// player's control, or another object, stays refused (CR 611.2b, 800.4a).
#[test]
fn you_controlling_the_source_lowers_to_its_own_duration() {
    let ok =
        r#"{"WhileControlled":{"object":{"kind":"Source"},"player":{"kind":"AbilityController"}}}"#;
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

/// "For as long as the source remains tapped" lowers to its own duration; a
/// target staying tapped, another filter, or extra fields stay refused (CR 611.2b).
#[test]
fn the_source_staying_tapped_lowers_to_its_own_duration() {
    let ok = r#"{"WhileMatches":{"object":{"kind":"Source"},"filter":{"kind":"Tapped"}}}"#;
    let r = effect(&grant(ok));
    let Ok(Effect::Continuous(Continuous { duration, .. })) = r else {
        panic!("lowers: {r:?}");
    };
    assert_eq!(duration, Duration::WhileSourceTapped);
    let tgt = r#"{"WhileMatches":{"object":{"kind":"Target","args":{"slot":0,"index":0}},"filter":{"kind":"Tapped"}}}"#;
    let Ok(Effect::Continuous(Continuous { duration: tdur, .. })) = effect(&grant(tgt)) else {
        panic!("target tapped lowers");
    };
    assert_eq!(tdur, Duration::WhileAffectedTapped);
    for d in [
        r#"{"WhileMatches":{"object":{"kind":"Source"},"filter":{"kind":"Untapped"}}}"#,
        r#"{"WhileMatches":null}"#,
    ] {
        assert!(effect(&grant(d)).is_err(), "{d}");
    }
}

/// "You may pay to end this effect" lowers with its cost, for an effect that takes the ability itself away; one
/// that keeps the ability, another payer and a cost that is not mana are refused (CR 116.2c, 611.2a, 613.1f).
#[test]
fn a_payment_that_ends_the_effect_lowers_with_its_cost() {
    const GONE: &str = r#"{"kind":"LosesAbility","args":{"kind":"Term","args":{"family":"CheckHasable","form":"ThisAbility","operands":[]}}},"#;
    let mana = r#"{"parts":[{"Mana":[{"Color":"White"}]}]}"#;
    let node = |lost: &str, who: &str, cost: &str| {
        let until = format!(r#"{{"UntilPaid":{{"cost":{cost},"player":{{"kind":"{who}"}}}}}}"#);
        grant_and(&until, lost)
    };
    let r = effect(&node(GONE, "AbilityController", mana));
    let Ok(Effect::Continuous(x)) = r else {
        panic!("lowers: {r:?}");
    };
    let Duration::UntilPaid(cost) = x.duration else {
        panic!("{:?}", x.duration);
    };
    assert_eq!((cost.pips, cost.generic), ([1, 0, 0, 0, 0, 0], 0));
    assert_eq!(x.changes.len(), 1, "the loss is the duration's: {x:?}");
    let life = r#"{"parts":[{"PayLife":1}]}"#;
    for (lost, who, cost) in [
        ("", "AbilityController", mana),
        (GONE, "ActivePlayer", mana),
        (GONE, "AbilityController", life),
    ] {
        assert!(
            effect(&node(lost, who, cost)).is_err(),
            "{lost} {who} {cost}"
        );
    }
}

/// "Until this card is cast from exile" lowers to its own duration; until another card is cast stays
/// refused (CR 611.2a).
#[test]
fn the_source_being_cast_lowers_to_its_own_duration() {
    let r = effect(&grant(r#"{"UntilCast":{"kind":"Source"}}"#));
    let Ok(Effect::Continuous(Continuous { duration, .. })) = r else {
        panic!("lowers: {r:?}");
    };
    assert_eq!(duration, Duration::UntilSourceCast);
    for d in [
        r#"{"UntilCast":{"kind":"Target","args":{"slot":0,"index":0}}}"#,
        r#"{"UntilCast":null}"#,
    ] {
        assert!(effect(&grant(d)).is_err(), "{d}");
    }
}
