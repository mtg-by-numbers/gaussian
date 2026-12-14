//! The counted attack declaration's lowering (M1Z-14; CR 508.1, 508.3a,
//! 508.3d): `Batch { count, event: Attack { by: set, defenders: Any } }` lowers
//! to `TriggerEvent::AttacksWith`, "one or more" when the count is null; any
//! other count, defender, `per` or `including` refuses by shape, and a batch
//! whose `by` is null keeps today's lowering.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

/// An enchantment whose one trigger waits for `event` and draws a card.
fn card(event: &str) -> FaceRec {
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Enchantment"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":2}}]}},"abilities":[{{"kind":"Triggered","args":{{"event":{event},"body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Draw","args":{{"amount":{{"kind":"Constant","args":1}},"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}}}}}}]}}}}}}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(body.as_bytes()).expect("card json"),
    }
}

/// The batch event with these members.
fn batch(count: &str, by: &str, defenders: &str, per: &str, including: &str) -> String {
    format!(
        r#"{{"Batch":{{"count":{count},"event":{{"Attack":{{"attackers":{{"kind":"CardType","args":"Creature"}},"by":{by},"defenders":{defenders}}}}},"including":{including},"per":"{per}"}}}}"#
    )
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const OTHERS: &str = r#"{"kind":"OthersThan","args":{"kind":"AbilityController"}}"#;
const TWO: &str = r#"["GreaterOrEqual",{"kind":"Constant","args":2}]"#;

/// The lowered trigger event, or the refusal.
fn event(ev: &str) -> Result<TriggerEvent, String> {
    let c = lower::lower(&card(ev))?;
    match &c.abilities[..] {
        [Ability::Triggered { event, .. }] => Ok(event.clone()),
        other => panic!("one trigger expected, got {other:?}"),
    }
}

fn with(players: PlayerSet, min: u8) -> TriggerEvent {
    TriggerEvent::AttacksWith {
        players,
        attackers: Filter::Type(CardType::Creature),
        min,
    }
}

/// CR 508.1, 508.3a: "you attack with two or more creatures" and "another
/// player attacks with two or more creatures" (every other seat, CR 102.3).
#[test]
fn a_counted_declaration_lowers_with_its_player_and_count() {
    assert_eq!(
        event(&batch(TWO, YOU, r#""Any""#, "Whole", "null")),
        Ok(with(PlayerSet::One(PlayerRef::You), 2))
    );
    assert_eq!(
        event(&batch(TWO, OTHERS, r#""Any""#, "Whole", "null")),
        Ok(with(PlayerSet::Opponents(PlayerRef::You), 2))
    );
}

/// CR 508.3d: with no count, "whenever you attack with one or more" is a
/// count of one.
#[test]
fn no_count_is_one_or_more() {
    assert_eq!(
        event(&batch("null", YOU, r#""Any""#, "Whole", "null")),
        Ok(with(PlayerSet::One(PlayerRef::You), 1))
    );
}

/// Any other count, defender, `per` or `including` refuses by shape.
#[test]
fn every_other_shape_refuses() {
    let exactly = r#"["Equal",{"kind":"Constant","args":2}]"#;
    let zero = r#"["GreaterOrEqual",{"kind":"Constant","args":0}]"#;
    let you_def = r#"{"Players":{"kind":"One","args":{"kind":"AbilityController"}}}"#;
    for (ev, why) in [
        (
            batch(exactly, YOU, r#""Any""#, "Whole", "null"),
            "attacks with count",
        ),
        (
            batch(zero, YOU, r#""Any""#, "Whole", "null"),
            "attacks with count",
        ),
        (
            batch(TWO, YOU, you_def, "Whole", "null"),
            "attacks with defenders",
        ),
        (
            batch(TWO, YOU, r#""Any""#, "Defender", "null"),
            "attacks with batch",
        ),
        (
            batch(TWO, YOU, r#""Any""#, "Whole", r#"{"kind":"Source"}"#),
            "attacks with batch",
        ),
    ] {
        let err = event(&ev).expect_err("refused");
        assert!(err.contains(why), "{err} does not name {why}");
    }
}

/// A batch whose `by` is null lowers in `m1p_combat` for `GreaterOrEqual`
/// counts (`PlayerSet::All`), while an `Equal` count still refuses `batch count`.
#[test]
fn a_batch_with_no_attacking_player_lowers_ge_and_refuses_equal() {
    assert_eq!(
        event(&batch(TWO, "null", r#""Any""#, "Whole", "null")),
        Ok(with(PlayerSet::All, 2))
    );
    let exactly = r#"["Equal",{"kind":"Constant","args":2}]"#;
    let err = event(&batch(exactly, "null", r#""Any""#, "Whole", "null")).expect_err("refused");
    assert!(err.contains("batch count"), "{err}");
}
