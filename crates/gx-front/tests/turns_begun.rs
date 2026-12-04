//! The turns-begun cast restriction (`gx_front::lower::lanes::m1_s10`, CR
//! 601.3, 117.1a): a `Require` on the caster's turns begun, under one `Not`,
//! that refuses exactly the turns 1..=m lowers to
//! `gx_ir::casting::Casting::OnlyAfterTurn(1 + m)`; a bare `Require` (a
//! requirement, not a refusal) and a non-contiguous set are refused by name.
//!
//! The release's own body is the subject: the caster may cast it only from
//! their fourth turn on.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_front::lower::lanes::m1_s10;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The pinned release's rule body, in the parser's own encoding: the
/// `Casting` ability's `CastingRule` is a one-member object, so
/// `Require(Not(Compare(TurnsBegun, AnyOf(1, 2, 3))))` is `Require` holding the
/// `Not` condition (CR 601.3, 117.1a).
const RELEASE: &str = r#"{"Require":{"kind":"Not","args":{"kind":"Compare","args":{"left":{"kind":"PlayerNumber","args":{"number":"TurnsBegun","player":{"kind":"AbilityController"}}},"test":{"kind":"AnyOf","args":[{"kind":"Compare","args":{"comparison":"Equal","value":{"kind":"Constant","args":1}}},{"kind":"Compare","args":{"comparison":"Equal","value":{"kind":"Constant","args":2}}},{"kind":"Compare","args":{"comparison":"Equal","value":{"kind":"Constant","args":3}}}]}}}}}"#;

/// A `Require` of the comparison itself: it requires those turns instead of
/// refusing them, which this restriction cannot mean.
const BARE: &str = r#"{"Require":{"kind":"Compare","args":{"left":{"kind":"PlayerNumber","args":{"number":"TurnsBegun","player":{"kind":"AbilityController"}}},"test":{"kind":"AnyOf","args":[{"kind":"Compare","args":{"comparison":"Equal","value":{"kind":"Constant","args":1}}},{"kind":"Compare","args":{"comparison":"Equal","value":{"kind":"Constant","args":2}}}]}}}}"#;

/// The turns `{1, 3}`: not the contiguous 1..=m the lowering reads.
const GAP: &str = r#"{"Require":{"kind":"Not","args":{"kind":"Compare","args":{"left":{"kind":"PlayerNumber","args":{"number":"TurnsBegun","player":{"kind":"AbilityController"}}},"test":{"kind":"AnyOf","args":[{"kind":"Compare","args":{"comparison":"Equal","value":{"kind":"Constant","args":1}}},{"kind":"Compare","args":{"comparison":"Equal","value":{"kind":"Constant","args":3}}}]}}}}}"#;

/// The same set of turns, but of another player (`Affected`).
const OTHER_PLAYER: &str = r#"{"Require":{"kind":"Not","args":{"kind":"Compare","args":{"left":{"kind":"PlayerNumber","args":{"number":"TurnsBegun","player":{"kind":"Affected"}}},"test":{"kind":"AnyOf","args":[{"kind":"Compare","args":{"comparison":"Equal","value":{"kind":"Constant","args":1}}}]}}}}}"#;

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

/// The lane's kinds are registered so `lower::judge` accepts the card.
#[test]
fn the_lane_registers_its_kinds() {
    for k in ["CastingRule::Require", "PlayerNumber::TurnsBegun"] {
        assert!(m1_s10::KINDS.contains(&k), "{k}");
        assert!(gx_front::lower::lanes::lowered(k), "{k} is lowered");
    }
    // The `AnyOf` number test is exempted only inside this exact ability, never
    // lowered globally for every other card that carries one.
    assert!(!gx_front::lower::lanes::lowered("NumberTest::AnyOf"));
    assert!(gx_front::lower::lanes::exempt(
        &json(&presented(RELEASE)),
        "NumberTest::AnyOf"
    ));
    // A card that carries an `AnyOf` number test elsewhere is not exempted.
    let elsewhere = r#"{"kind":"Static","args":{}}"#;
    assert!(!gx_front::lower::lanes::exempt(
        &json(elsewhere),
        "NumberTest::AnyOf"
    ));
}

/// A bare `Require` is a requirement, not a refusal, so the polarity is
/// refused by name.
#[test]
fn a_bare_require_refuses_its_polarity() {
    assert_eq!(
        refusal(&casting(BARE)),
        "shape:cast require polarity".to_owned()
    );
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
