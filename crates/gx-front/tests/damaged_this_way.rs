//! "Creatures dealt damage this way" in a spell through the census (`lower::judge`;
//! CR 120.3, 608.2c).
//!
//! The release writes the read as `DamagedBy(r)`, `r` the `result` id of the spell's
//! `DealDamage`. A spell with that one damage instruction lowers it to
//! `WasDealtDamageBy(Source)`; a spell with a second damage instruction, or an
//! ability that is not a spell, names no card.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

/// "Deals 3 damage to any target": a `DealDamage` from the spell, result 0.
const HIT: &str = r#"{"args":{"operation":{"args":{"additional":[],"amount":{"args":3,"kind":"Constant"},"preventable":true,"recipients":{"args":0,"kind":"Targets"},"rider":null,"source":{"kind":"Source"}},"kind":"DealDamage"},"result":0},"kind":"Effect"}"#;

/// "Creatures dealt damage this way get +5/+0 until end of turn."
const PUMP: &str = r#"{"args":{"operation":{"args":{"affected":{"Objects":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":0,"kind":"DamagedBy"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}},"changes":[{"args":{"power":{"args":5,"kind":"Constant"},"toughness":{"args":0,"kind":"Constant"}},"kind":"Pump"}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{"kind":"Source"}},"kind":"CreateContinuousEffect"},"result":4294967295},"kind":"Effect"}"#;

fn instant(instructions: &[&str]) -> String {
    format!(
        r#"{{"abilities":[{{"args":{{"announcement":{{"modes":null,"targets":[{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},"distribute":null,"filter":{{"kind":"Any"}},"kind":"DamageRecipient","players":null,"slot":0}}]}},"body":{{"instructions":[{}]}}}},"kind":"Spell"}}],
"characteristics":{{"card_types":["Instant"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":null,"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#,
        instructions.join(",")
    )
}

/// The census verdict of `instructions` as an instant, `None` with no release.
fn judge(instructions: &[&str]) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("dmgby: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let rec = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Instant".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(instant(instructions).as_bytes()).expect("sample JSON parses"),
    };
    Some(lower::judge(&schema, &rec))
}

/// CR 120.3, 608.2c: the creatures the spell's one damage instruction hurt.
#[test]
fn damaged_this_way_lowers_to_the_spells_own_damage() {
    let Some(r) = judge(&[HIT, PUMP]) else {
        return;
    };
    let l = r.expect("the damage and its pump lower");
    let shown = format!("{:?}", l.card.abilities[0]);
    assert!(shown.contains("WasDealtDamageBy(Source)"), "{shown}");
}

/// CR 120.3: with a second damage instruction the set is not the spell's one.
#[test]
fn a_second_damage_instruction_refuses() {
    let Some(r) = judge(&[HIT, HIT, PUMP]) else {
        return;
    };
    let why = r.expect_err("two damage instructions name no card");
    assert!(why.iter().any(|w| w == "shape:damaged this way"), "{why:?}");
}
