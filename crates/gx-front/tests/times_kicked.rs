//! "The number of times it was kicked" (`TimesKicked` of `Source`) lowers to
//! `Value::Kicks` (CR 702.33d), alone or as an operand; of any other object
//! it refuses as `Expr::TimesKicked`.

gx_alloc::install!();

use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::effect::Effect;
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::value::Value as Num;

fn face_rec(card_json: &str) -> FaceRec {
    let v = json::parse(card_json.as_bytes()).expect("valid json");
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: v,
    }
}

/// A sorcery with multikicker {1} whose spell gains `amount` (its JSON) life.
fn sorcery(amount: &str) -> FaceRec {
    face_rec(&format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{{"Color": "White"}}],
                "power_toughness": null
            }},
            "abilities": [
                {{"kind": "Mechanic", "args": {{"mechanic": "Multikicker",
                    "cost": {{"parts": [{{"Mana": [{{"Generic": 1}}]}}]}},
                    "amount": null, "filter": null}}}},
                {{"kind": "Spell", "args": {{
                    "announcement": {{"modes": null, "targets": []}},
                    "body": {{"instructions": [
                        {{"kind": "Effect", "args": {{"result": 0, "operation": {{"kind": "GainLife", "args": {{
                            "amount": {amount},
                            "players": {{"kind": "One", "args": {{"kind": "AbilityController"}}}}}}}}}}}}
                    ]}}}}}}
            ]
        }}"#
    ))
}

const KICKS: &str = r#"{"args":{"kind":"Source"},"kind":"TimesKicked"}"#;

/// The life amount of the sorcery's spell.
fn gained(f: &FaceRec) -> Result<Num, String> {
    let card = lower::lower(f)?;
    for a in &card.abilities {
        if let Ability::Spell(b) = a
            && let [Effect::GainLife(PlayerSet::One(PlayerRef::You), n)] = b.effects.as_slice()
        {
            return Ok(n.clone());
        }
    }
    panic!("no GainLife spell: {card:?}");
}

/// CR 702.33d: "gain life equal to the number of times it was kicked".
#[test]
fn times_kicked_lowers_to_the_kick_count() {
    assert_eq!(gained(&sorcery(KICKS)), Ok(Num::Kicks));
}

/// "Three times the number of times it was kicked": the count is an operand.
#[test]
fn times_kicked_nests_as_an_operand() {
    let mul = format!(r#"{{"args":[{{"args":3,"kind":"Constant"}},{KICKS}],"kind":"Multiply"}}"#);
    assert_eq!(
        gained(&sorcery(&mul)),
        Ok(Num::Expr(Box::new(Expr::Mul(Num::Fixed(3), Num::Kicks))))
    );
}

/// The kicks of another object (an event's subject) are not built.
#[test]
fn times_kicked_of_another_object_refuses() {
    let other = r#"{"args":{"kind":"EventSubject"},"kind":"TimesKicked"}"#;
    assert_eq!(gained(&sorcery(other)), Err("Expr::TimesKicked".to_owned()));
}
