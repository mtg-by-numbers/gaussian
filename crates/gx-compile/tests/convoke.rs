//! Convoke and improvise compile to `flag::TAP_PAY` casting records with the
//! creature / artifact bits from `gx_compile::layout::types` and the pip masks
//! of CR 702.51a / 702.126a (leaving lane 5 `{C}` at 0 so convoke never pays
//! `{C}`), and duplicate instances keep one record (CR 702.51d, 702.126c).

gx_alloc::install!();

use gx_compile::filter::{Subtypes, type_bit};
use gx_compile::layout::{self, types};
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::filter::CardType;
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
                "subtypes": ["Beast"],
                "mana_cost": [{mana_cost}],
                "power_toughness": [4, 4]
            }},
            "abilities": [{abs}]
        }}"#
    ))
}

#[test]
fn convoke_creature_spell_compiles_to_tap_pay_record() {
    let card = lower::lower(&creature_face(
        r#"{"Generic": 3}, {"Color": "Green"}"#,
        &["Convoke"],
    ))
    .expect("convoke creature lowers");
    assert!(
        card.abilities
            .contains(&Ability::Casting(Box::new(Casting::Convoke)))
    );
    let row = layout::compile(&card, &Subtypes::default()).expect("convoke creature compiles");
    assert_eq!(row.casting.records.len(), 1);
    let r = row.casting.records[0];
    assert_eq!(r.flags, flag::TAP_PAY);
    assert!(r.tap_pay());
    assert_eq!(1u16 << type_bit(CardType::Creature), types::CREATURE);
    assert_eq!(r.per_types, types::CREATURE);
    assert_eq!(r.pips, [1, 1, 1, 1, 1, 0, 0, 1]);
    // CR 903.4: convoke adds no colour identity past the mana cost (Green = bit 4).
    assert_eq!(row.identity, 1 << 4);
}

#[test]
fn convoke_with_colourless_pip_compiles() {
    let card = lower::lower(&creature_face(
        r#"{"Generic": 2}, {"Color": "Colorless"}, {"Color": "Green"}"#,
        &["Convoke"],
    ))
    .expect("convoke creature with colourless pip lowers");
    let row = layout::compile(&card, &Subtypes::default())
        .expect("convoke creature with colourless pip compiles");
    assert_eq!(row.casting.records.len(), 1);
    let r = row.casting.records[0];
    assert_eq!(r.flags, flag::TAP_PAY);
    assert_eq!(r.per_types, types::CREATURE);
    // CR 702.51a: convoke pays coloured and generic mana only, never `{C}` (lane 5 == 0).
    assert_eq!(r.pips, [1, 1, 1, 1, 1, 0, 0, 1]);
}

#[test]
fn improvise_compiles_to_generic_only_tap_pay_record() {
    let card = lower::lower(&creature_face(
        r#"{"Generic": 3}, {"Color": "Blue"}"#,
        &["Improvise"],
    ))
    .expect("improvise creature lowers");
    assert!(
        card.abilities
            .contains(&Ability::Casting(Box::new(Casting::Improvise)))
    );
    let row = layout::compile(&card, &Subtypes::default()).expect("improvise creature compiles");
    assert_eq!(row.casting.records.len(), 1);
    let r = row.casting.records[0];
    assert_eq!(r.flags, flag::TAP_PAY);
    assert!(r.tap_pay());
    assert_eq!(1u16 << type_bit(CardType::Artifact), types::ARTIFACT);
    assert_eq!(r.per_types, types::ARTIFACT);
    assert_eq!(r.pips, [0, 0, 0, 0, 0, 0, 0, 1]);
    assert_eq!(row.identity, 1 << 1);
}

#[test]
fn duplicate_convoke_or_improvise_keeps_one_record() {
    let st = Subtypes::default();

    let two_convoke = lower::lower(&creature_face(r#"{"Generic": 4}"#, &["Convoke", "Convoke"]))
        .expect("two convoke lower");
    let row = layout::compile(&two_convoke, &st).expect("two convoke compile");
    assert_eq!(row.casting.records.len(), 1);
    assert_eq!(row.casting.records[0].per_types, types::CREATURE);

    let two_improvise = lower::lower(&creature_face(
        r#"{"Generic": 4}"#,
        &["Improvise", "Improvise"],
    ))
    .expect("two improvise lower");
    let row = layout::compile(&two_improvise, &st).expect("two improvise compile");
    assert_eq!(row.casting.records.len(), 1);
    assert_eq!(row.casting.records[0].per_types, types::ARTIFACT);

    let both = lower::lower(&creature_face(
        r#"{"Generic": 4}"#,
        &["Convoke", "Improvise"],
    ))
    .expect("convoke and improvise lower");
    let row = layout::compile(&both, &st).expect("convoke and improvise compile");
    assert_eq!(row.casting.records.len(), 2);
    assert_eq!(row.casting.records[0].per_types, types::CREATURE);
    assert_eq!(row.casting.records[1].per_types, types::ARTIFACT);
}
