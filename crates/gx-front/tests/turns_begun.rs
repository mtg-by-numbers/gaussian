//! The turns-begun cast restriction (`gx_front::lower::casting`, CR
//! 601.3, 117.1a): a `Require` on the caster's turns begun, under one `Not`,
//! that refuses exactly the turns 1..=m lowers to
//! `gx_ir::casting::Casting::OnlyAfterTurn(1 + m)`; a bare `Require` (a
//! requirement, not a refusal) and a non-contiguous set are refused by name.
//!
//! The release's own body is the subject: the caster may cast it only from
//! their fourth turn on.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json::{Value, parse};
use gx_front::lower::{self, ability};
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The pinned release's rule body, in the parser's own encoding: the
/// `Casting` ability's `CastingRule` is a one-member object, so
/// `Require(Not(AllOf(PlayerIsActive, Compare(TurnsBegun, AnyOf(1, 2, 3)))))` is
/// `Require` holding the `Not` condition (CR 601.3, 117.1a).
const RELEASE: &str = r#"{"Require":{"kind":"Not","args":{"kind":"AllOf","args":[{"kind":"PlayerIsActive","args":{"kind":"AbilityController"}},{"kind":"Compare","args":{"left":{"kind":"PlayerNumber","args":{"number":"TurnsBegun","player":{"kind":"AbilityController"}}},"test":{"kind":"AnyOf","args":[{"kind":"Compare","args":{"comparison":"Equal","value":{"kind":"Constant","args":1}}},{"kind":"Compare","args":{"comparison":"Equal","value":{"kind":"Constant","args":2}}},{"kind":"Compare","args":{"comparison":"Equal","value":{"kind":"Constant","args":3}}}]}}}]}}}"#;

/// A `Require` of the comparison itself: it requires those turns instead of
/// refusing them, which this restriction cannot mean.
const BARE: &str = r#"{"Require":{"kind":"Compare","args":{"left":{"kind":"PlayerNumber","args":{"number":"TurnsBegun","player":{"kind":"AbilityController"}}},"test":{"kind":"AnyOf","args":[{"kind":"Compare","args":{"comparison":"Equal","value":{"kind":"Constant","args":1}}},{"kind":"Compare","args":{"comparison":"Equal","value":{"kind":"Constant","args":2}}}]}}}}"#;

/// The turns `{1, 3}`: not the contiguous 1..=m the lowering reads.
const GAP: &str = r#"{"Require":{"kind":"Not","args":{"kind":"AllOf","args":[{"kind":"PlayerIsActive","args":{"kind":"AbilityController"}},{"kind":"Compare","args":{"left":{"kind":"PlayerNumber","args":{"number":"TurnsBegun","player":{"kind":"AbilityController"}}},"test":{"kind":"AnyOf","args":[{"kind":"Compare","args":{"comparison":"Equal","value":{"kind":"Constant","args":1}}},{"kind":"Compare","args":{"comparison":"Equal","value":{"kind":"Constant","args":3}}}]}}}]}}}"#;

/// The same set of turns, but of another player (`Affected`).
const OTHER_PLAYER: &str = r#"{"Require":{"kind":"Not","args":{"kind":"AllOf","args":[{"kind":"PlayerIsActive","args":{"kind":"AbilityController"}},{"kind":"Compare","args":{"left":{"kind":"PlayerNumber","args":{"number":"TurnsBegun","player":{"kind":"Affected"}}},"test":{"kind":"AnyOf","args":[{"kind":"Compare","args":{"comparison":"Equal","value":{"kind":"Constant","args":1}}}]}}}]}}}"#;

/// The release's `Casting` ability: the rule body is its whole argument.
fn casting(rule: &str) -> String {
    format!(r#"{{"kind":"Casting","args":{rule}}}"#)
}

/// The release's ability as the card carries it, through its presentation.
fn presented(rule: &str) -> String {
    format!(
        r#"{{"kind":"WithPresentation","args":{{"ability":{},"label":"From the Future","reminder":false}}}}"#,
        casting(rule)
    )
}

fn lowered(x: &str) -> Casting {
    match ability::ability(&json(x)) {
        Ok(Ability::Casting(c)) => *c,
        other => panic!("not a casting ability: {other:?}"),
    }
}

fn refusal(x: &str) -> String {
    match ability::ability(&json(x)) {
        Err(e) => e,
        other => panic!("not refused: {other:?}"),
    }
}

/// CR 601.3, 117.1a: the release's body lowers to "from the caster's fourth
/// turn on", bare and through the card's presentation wrapper.
#[test]
fn the_release_body_lowers_from_the_fourth_turn() {
    assert_eq!(lowered(&casting(RELEASE)), Casting::OnlyAfterTurn(4));
    assert_eq!(lowered(&presented(RELEASE)), Casting::OnlyAfterTurn(4));
}

/// The verdict of a whole card: an instant with the casting ability `cast` that draws a card.
/// `None` with no release.
fn judged(cast: &str) -> Option<Result<(), Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("turns_begun: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let card = json(&format!(
        r#"{{"abilities":[{cast},{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Draw","args":{{"amount":{{"kind":"Constant","args":1}},"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}},"result":4294967295}}}}]}}}}}}],"characteristics":{{"card_types":["Instant"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Color":"Blue"}}],"power_toughness":null,"subtypes":[],"supertypes":[]}},"schema_version":241}}"#
    ));
    let face = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Absent".into(),
        meld: None,
        card,
    };
    Some(lower::judge(&schema, &face).map(|_| ()))
}

/// The whole card with the release's body is accepted; the same turns as a requirement, or as a
/// condition of another player, refuse the whole card by the reader's own name.
#[test]
fn the_whole_card_is_judged_by_its_turns() {
    let Some(v) = judged(&presented(RELEASE)) else {
        return;
    };
    assert_eq!(v, Ok(()));
    for (rule, why) in [
        (BARE, "NumberTest::AnyOf"),
        (GAP, "shape:cast require"),
        (OTHER_PLAYER, "shape:cast require"),
    ] {
        assert_eq!(judged(&casting(rule)), Some(Err(vec![why.to_owned()])));
    }
}

/// A bare `Require` is a requirement, not a refusal: the one condition reader reads it, and
/// refuses the set of turns by its kind.
#[test]
fn a_bare_require_is_read_as_a_condition() {
    assert_eq!(refusal(&casting(BARE)), "NumberTest::AnyOf".to_owned());
}

/// A set of turns with a gap is not "from the caster's n-th turn on".
#[test]
fn a_non_contiguous_set_refuses_by_shape() {
    assert_eq!(refusal(&casting(GAP)), "shape:cast require".to_owned());
}

/// Another player than the caster keeps its refusal: this rule is the
/// caster's own turns begun.
#[test]
fn another_player_refuses_by_shape() {
    assert_eq!(
        refusal(&casting(OTHER_PLAYER)),
        "shape:cast require".to_owned()
    );
}

/// The two halves of "only during the declare attackers step and only if
/// you've been attacked this step" (CR 601.3, 508.1).
const STEP: &str = r#"{"kind":"Window","args":"DeclareAttackers"}"#;
const ATTACKED: &str = r#"{"kind":"PlayerState","args":{"player":{"kind":"AbilityController"},"state":"BeingAttacked"}}"#;

fn all_of(parts: &[&str]) -> String {
    casting(&format!(
        r#"{{"Require":{{"kind":"AllOf","args":[{}]}}}}"#,
        parts.join(",")
    ))
}

#[test]
fn the_attacked_this_step_pair_lowers_in_either_order() {
    for x in [all_of(&[STEP, ATTACKED]), all_of(&[ATTACKED, STEP])] {
        assert_eq!(lowered(&x), Casting::OnlyWhenAttacked);
        assert!(judged(&x).is_none_or(|v| v == Ok(())), "the whole card");
    }
}

/// The attacked half alone, a third condition, another player or another step keeps its refusal,
/// alone and in a whole card. The step alone, said twice, is a condition of its own.
#[test]
fn any_other_attacked_condition_refuses() {
    let other = ATTACKED.replace("AbilityController", "Affected");
    let blocks = STEP.replace("DeclareAttackers", "DeclareBlockers");
    for x in [
        all_of(&[ATTACKED]),
        all_of(&[STEP, ATTACKED, STEP]),
        all_of(&[STEP, &other]),
        all_of(&[&blocks, ATTACKED]),
    ] {
        let refused = Err(vec![refusal(&x)]);
        assert!(judged(&x).is_none_or(|v| v == refused), "the whole card");
    }
    assert!(matches!(lowered(&all_of(&[STEP, STEP])), Casting::OnlyIf(_)));
}
