//! Lowering and compilation for `Mechanic::Multikicker` (CR 702.33c): a
//! mana-only multikicker lowers to `Casting::Multikicker(Pips)` and compiles
//! to one `flag::MULTI` casting record; a face with a kicker beside it
//! refuses `engine:kicker count`; a coloured multikicker pip joins the colour
//! identity (CR 903.4).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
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

/// A `Mechanic` ability named `mechanic` with a mana cost of `mana` (the
/// `Mana` array's JSON).
fn mech(mechanic: &str, mana: &str) -> String {
    format!(
        r#"{{
            "kind": "Mechanic",
            "args": {{
                "mechanic": "{mechanic}",
                "cost": {{"parts": [{{"Mana": [{mana}]}}]}},
                "amount": null,
                "filter": null
            }}
        }}"#
    )
}

/// A green 2/2 creature with these abilities.
fn creature(abilities: &[String]) -> FaceRec {
    face_rec(&format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Beast"],
                "mana_cost": [{{"Generic": 1}}, {{"Color": "Green"}}],
                "power_toughness": [2, 2]
            }},
            "abilities": [{}]
        }}"#,
        abilities.join(",")
    ))
}

/// CR 702.33c: one multikicker record with the cost's pips; CR 903.4: its
/// coloured pip joins the colour identity.
#[test]
fn a_multikicker_compiles_to_one_multi_record() {
    let f = creature(&[mech("Multikicker", r#"{"Generic": 1}, {"Color": "Blue"}"#)]);
    let card = lower::lower(&f).expect("a multikicker creature lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("it compiles");
    assert_eq!(row.casting.records.len(), 1);
    assert_eq!(row.casting.records[0].flags, flag::MULTI);
    assert!(row.casting.records[0].multikicker());
    assert!(!row.casting.records[0].kicker());
    assert_eq!(row.casting.records[0].pips, [0, 1, 0, 0, 0, 0, 0, 1]);
    // Green (bit 4) from the mana cost, blue (bit 1) from the multikicker.
    assert_eq!(row.identity, (1 << 1) | (1 << 4));
}

/// CR 702.33: a card has a kicker or a multikicker, never both; the engine
/// reads one or the other, so a face with both refuses, in either order.
#[test]
fn a_kicker_beside_a_multikicker_refuses() {
    let k = mech("Kicker", r#"{"Color": "Red"}"#);
    let m = mech("Multikicker", r#"{"Generic": 1}"#);
    for abilities in [[k.clone(), m.clone()], [m.clone(), k.clone()]] {
        let card = lower::lower(&creature(&abilities)).expect("both lower");
        assert_eq!(
            layout::compile(&card, &Subtypes::default()).unwrap_err(),
            "engine:kicker count"
        );
    }
    let two = lower::lower(&creature(&[m.clone(), m])).expect("two multikickers lower");
    assert_eq!(
        layout::compile(&two, &Subtypes::default()).unwrap_err(),
        "engine:kicker count"
    );
}
