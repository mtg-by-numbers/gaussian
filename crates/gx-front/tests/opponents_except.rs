//! "Each opponent other than <player>": the intersection of `OthersThan(X)`
//! and `OpponentsOf(AbilityController)`, in either order, lowers to
//! `PlayerSet::OpponentsExcept(X)` as a damage recipient (CR 102.3, 603.2);
//! any other intersection refuses `shape:player set Intersection`.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Effect, Recipient};
use gx_front::ir::filter::{PlayerRef, PlayerSet};
use gx_front::ir::value::Value;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

const OTHERS_THAN_SUBJECT: &str = r#"{"kind":"OthersThan","args":{"kind":"EventSubject"}}"#;
const OTHERS_THAN_YOU: &str = r#"{"kind":"OthersThan","args":{"kind":"AbilityController"}}"#;
const MY_OPPONENTS: &str = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;

/// A spell "this deals 4 damage to <recipients>".
fn card(recipients: &str) -> FaceRec {
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Sorcery"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":2}}]}},"abilities":[{{"kind":"Spell","args":{{"announcement":{{"targets":[],"modes":null}},"body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"DealDamage","args":{{"additional":[],"amount":{{"kind":"Constant","args":4}},"preventable":true,"recipients":{{"kind":"Players","args":{recipients}}},"rider":null,"source":{{"kind":"Source"}}}}}}}}}}]}}}}}}]}}"#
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

fn inter(a: &str, b: &str) -> String {
    format!(r#"{{"kind":"Intersection","args":[{a},{b}]}}"#)
}

fn lowered(recipients: &str) -> Result<Vec<Effect>, String> {
    let c = lower::lower(&card(recipients))?;
    match &c.abilities[..] {
        [Ability::Spell(b)] => Ok(b.effects.clone()),
        other => panic!("one spell expected, got {other:?}"),
    }
}

#[test]
fn either_order_lowers_to_the_set() {
    for r in [
        inter(OTHERS_THAN_SUBJECT, MY_OPPONENTS),
        inter(MY_OPPONENTS, OTHERS_THAN_SUBJECT),
    ] {
        let got = lowered(&r).expect("lowers");
        assert_eq!(
            got,
            [Effect::Damage {
                to: Recipient::Players(PlayerSet::OpponentsExcept(PlayerRef::EventSubject)),
                amount: Value::Fixed(4),
            }]
        );
    }
}

/// Everyone other than you, and your opponents, are your opponents.
#[test]
fn others_than_you_is_plain_opponents() {
    let got = lowered(&inter(OTHERS_THAN_YOU, MY_OPPONENTS)).expect("lowers");
    assert!(
        matches!(
            &got[..],
            [Effect::Damage {
                to: Recipient::Players(PlayerSet::Opponents(PlayerRef::You)),
                ..
            }]
        ),
        "{got:?}"
    );
}

#[test]
fn other_intersections_still_refuse() {
    for r in [
        inter(OTHERS_THAN_SUBJECT, OTHERS_THAN_SUBJECT),
        inter(
            OTHERS_THAN_SUBJECT,
            r#"{"kind":"OpponentsOf","args":{"kind":"EventSubject"}}"#,
        ),
        format!(r#"{{"kind":"Intersection","args":[{OTHERS_THAN_SUBJECT}]}}"#),
    ] {
        let err = lowered(&r).expect_err("refused");
        assert!(err.contains("player set Intersection"), "{err}");
    }
}
