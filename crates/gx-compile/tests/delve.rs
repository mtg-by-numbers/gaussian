//! Delve compiles to a `flag::DELVE` casting record for generic mana only
//! (CR 702.66a), leaves `tap_pay` and `from_yard` unset, adds no colour
//! identity (CR 903.4), and deduplicates multiple instances (CR 702.66c).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, types};
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_prog::casting::flag;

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

fn mechanic_json(name: &str) -> String {
    format!(
        r#"{{"kind":"Mechanic","args":{{"mechanic":"{name}","cost":null,"amount":null,"filter":null}}}}"#
    )
}

fn creature_face(mana_cost: &str, mechanics: &[&str]) -> FaceRec {
    let abs = mechanics
        .iter()
        .map(|m| mechanic_json(m))
        .collect::<Vec<_>>()
        .join(",");
    face_rec(&format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Zombie"],
                "mana_cost": [{mana_cost}],
                "power_toughness": [5, 5]
            }},
            "abilities": [{abs}]
        }}"#
    ))
}

#[test]
fn delve_creature_spell_compiles_to_delve_record() {
    let card = lower::lower(&creature_face(
        r#"{"Generic": 6}, {"Color": "Black"}"#,
        &["Delve"],
    ))
    .expect("delve creature lowers");
    assert!(
        card.abilities
            .contains(&Ability::Casting(Box::new(Casting::Delve)))
    );
    let row = layout::compile(&card, &Subtypes::default()).expect("delve creature compiles");
    assert_eq!(row.casting.records.len(), 1);
    let r = row.casting.records[0];
    assert_eq!(r.flags, flag::DELVE);
    assert!(r.delve());
    assert!(!r.tap_pay());
    assert!(!r.from_yard());
    assert_eq!(r.per_types, 0);
    // CR 702.66a: delve pays generic mana only (lane 7 == 1).
    assert_eq!(r.pips, [0, 0, 0, 0, 0, 0, 0, 1]);
    // CR 903.4: delve adds no colour identity past the mana cost (Black = bit 2).
    assert_eq!(row.identity, 1 << 2);
}

#[test]
fn duplicate_delve_keeps_one_record() {
    let st = Subtypes::default();
    let two_delve = lower::lower(&creature_face(r#"{"Generic": 5}"#, &["Delve", "Delve"]))
        .expect("two delve lower");
    let row = layout::compile(&two_delve, &st).expect("two delve compile");
    assert_eq!(row.casting.records.len(), 1);
    assert!(row.casting.records[0].delve());
}

#[test]
fn delve_beside_convoke_keeps_both_distinct_records() {
    let st = Subtypes::default();
    let both = lower::lower(&creature_face(r#"{"Generic": 5}"#, &["Delve", "Convoke"]))
        .expect("delve and convoke lower");
    let row = layout::compile(&both, &st).expect("delve and convoke compile");
    assert_eq!(row.casting.records.len(), 2);
    assert!(row.casting.records[0].delve());
    assert!(!row.casting.records[0].tap_pay());
    assert!(row.casting.records[1].tap_pay());
    assert!(!row.casting.records[1].delve());
    assert_eq!(row.casting.records[1].per_types, types::CREATURE);
}
