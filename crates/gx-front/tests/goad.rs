//! Goad on real cards (CR 701.15a to 701.15d): the keyword action and the
//! written-out pair of requirements lower to one effect with `Rule::Goad`
//! that lasts until the controller's next turn (CR 611.2a, 500.1). Invented
//! shapes, and real cards when the release is linked.

gx_alloc::install!();

use gx_front::ir::change::Change;
use gx_front::ir::continuous::{Continuous, Duration};
use gx_front::ir::effect::{Effect, Recipient};
use gx_front::ir::rule::Rule;
use gx_front::json::{Value, parse};
use gx_front::lower::ability::{effect as lower_op, effects};
use gx_front::lower::{self};
use gx_front::ogram::{self, Release};

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const TARGET: &str = r#"{"kind":"Target","args":{"slot":0,"index":0}}"#;

fn json(s: String) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The `Keyword` operation: `actor` goads `object`.
fn goad(actor: &str, object: &str) -> String {
    format!(
        r#"{{"action":{{"Goad":{{"object":{object}}}}},"actor":{actor}}}"#
    )
}

/// One operation of `kind` over the arguments `a` (JSON text).
fn op(kind: &str, a: &str) -> Value {
    json(format!(r#"{{"kind":"{kind}","args":{a}}}"#))
}

fn lowered(a: &str) -> Result<Effect, String> {
    let mut v = effects(&op("Keyword", a))?;
    assert_eq!(v.len(), 1, "one effect");
    Ok(v.remove(0))
}

fn lower_effect(kind: &str, a: &str) -> Result<Effect, String> {
    lower_op(&op(kind, a))
}

/// "Goad target creature": a goad of the target, until your next turn.
#[test]
fn goad_of_a_target_lowers_to_the_rule_until_your_next_turn() {
    let a = goad(&format!(r#"{{"kind":"One","args":{YOU}}}"#), TARGET);
    let Ok(Effect::Continuous(Continuous { duration, changes, on })) = lowered(&a) else {
        panic!("lowers: {:?}", lowered(&a));
    };
    assert_eq!(duration, Duration::UntilYourNextTurn);
    assert_eq!(changes, vec![Change::Rule(Box::new(Rule::Goad))]);
    assert_eq!(on, Recipient::Target(0));
}

/// Another actor, or a key the lowering does not read, refuses by shape.
#[test]
fn another_goader_or_an_unread_key_is_refused() {
    let other = goad(r#"{"kind":"One","args":{"kind":"TargetPlayer"}}"#, TARGET);
    assert_eq!(lowered(&other), Err("shape:goad actor".to_owned()));
    let extra = format!(
        r#"{{"action":{{"Goad":{{"object":{TARGET},"until":"Never"}}}},"actor":{{"kind":"One","args":{YOU}}}}}"#
    );
    assert!(lowered(&extra).is_err());
}

/// An `Attack` requirement of one `RequireCombat` change.
fn require(action: &str) -> String {
    format!(
        r#"{{"kind":"Rule","args":{{"RequireCombat":{{"action":{{"Attack":{action}}},"amount":{{"AtLeast":{{"kind":"Constant","args":1}}}}}}}}}}"#
    )
}

/// The effect of `changes` for `duration`, on each creature the opponents
/// control, read live.
fn pair_effect(changes: &[String], duration: &str) -> String {
    format!(
        r#"{{"source":{{"kind":"Source"}},"duration":{duration},"evaluation":"LiveObjects",
        "affected":{{"Objects":{{"kind":"Zone","args":{{"kind":"Permanent","scope":{{"Shared":"Battlefield"}},
        "filter":{{"kind":"CardType","args":"Creature"}}}}}}}},
        "changes":[{}]}}"#,
        changes.join(",")
    )
}

const ANY: &str = r#""Any""#;

fn others(who: &str) -> String {
    format!(r#"{{"Players":{{"kind":"OthersThan","args":{who}}}}}"#)
}

/// "Attacks each combat if able" and "attacks a player other than you if
/// able" until your next turn are the one goad; either order.
#[test]
fn the_written_out_pair_lowers_to_the_same_rule() {
    let until = format!(r#"{{"UntilNextTurn":{YOU}}}"#);
    for pair in [
        [require(ANY), require(&others(YOU))],
        [require(&others(YOU)), require(ANY)],
    ] {
        let a = pair_effect(&pair, &until);
        let r = lower_effect("CreateContinuousEffect", &a);
        let Ok(Effect::Continuous(c)) = r else {
            panic!("lowers: {r:?}");
        };
        assert_eq!(c.duration, Duration::UntilYourNextTurn);
        assert_eq!(c.changes, vec![Change::Rule(Box::new(Rule::Goad))]);
        assert!(matches!(c.on, Recipient::Live(_)), "{:?}", c.on);
    }
}

/// Another player to avoid, another duration or a lone half is not a goad.
#[test]
fn another_player_duration_or_half_keeps_its_refusal() {
    let until = format!(r#"{{"UntilNextTurn":{YOU}}}"#);
    let target = others(r#"{"kind":"TargetPlayer"}"#);
    let a = pair_effect(&[require(ANY), require(&target)], &until);
    assert!(lower_effect("CreateContinuousEffect", &a).is_err());
    let a = pair_effect(&[require(ANY), require(&others(YOU))], r#""EndOfTurn""#);
    assert_eq!(
        lower_effect("CreateContinuousEffect", &a),
        Err("shape:goad pair duration".to_owned())
    );
    let a = pair_effect(&[require(&others(YOU))], &until);
    assert!(lower_effect("CreateContinuousEffect", &a).is_err());
}

/// The cards of the issue that lower: a goad of a target by a trigger, and the
/// pair on an arrival.
const CARDS: [&str; 2] = [
    "604c581e-c1ba-417c-b9de-182192cc85cb",
    "bc14356c-3a1a-47af-9a6e-2b449de0331f",
];

#[test]
fn real_cards_lower_with_the_goad() {
    let Some(dir) = ogram::default_dir() else {
        println!("goad: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached(&rel).expect("census");
    for id in CARDS {
        let c = all
            .iter()
            .find(|l| l.oracle_id == id)
            .unwrap_or_else(|| panic!("{id} lowers"));
        let text = format!("{:?}", c.card.abilities);
        assert!(text.contains("Goad"), "{id} holds the goad rule");
        assert!(text.contains("UntilYourNextTurn"), "{id} lasts until your next turn");
    }
}
