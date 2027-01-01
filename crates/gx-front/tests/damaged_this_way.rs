//! "Creatures dealt damage this way" in a spell through the census (`lower::judge`;
//! CR 120.3, 608.2c).
//!
//! The release writes the read as `DamagedBy(r)`, `r` the `result` id of the spell's
//! `DealDamage`: it lowers to the objects that instruction dealt damage to,
//! `ObjSet::MovedWhere(k, ..)`, whichever of several it is.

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
        println!("damaged this way: SKIP: {}", ogram::ABSENT);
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

/// The pump's set is what the damage instruction it names hurt, that is effect `k` (CR 120.3, 608.2c).
fn pumps(l: &lower::Lowered, k: u8) -> bool {
    let shown = format!("{:?}", l.card.abilities[0]);
    shown.contains(&format!("MovedWhere({k}, AllOf([Zone(Battlefield)"))
}

#[test]
fn damaged_this_way_lowers_to_what_the_damage_instruction_hurt() {
    let Some(r) = judge(&[HIT, PUMP]) else {
        return;
    };
    let l = r.expect("the damage and its pump lower");
    assert!(pumps(&l, 0), "{l:?}");
}

/// Of two damage instructions the one the text names is read, the first or the second.
#[test]
fn of_two_damage_instructions_the_named_one_is_read() {
    let second = HIT.replace(r#""result":0"#, r#""result":1"#);
    let later = PUMP.replace(r#""args":0,"kind":"DamagedBy""#, r#""args":1,"kind":"DamagedBy""#);
    assert_ne!((second.as_str(), later.as_str()), (HIT, PUMP));
    for (pump, k) in [(PUMP, 0), (later.as_str(), 1)] {
        let Some(r) = judge(&[HIT, &second, pump]) else {
            return;
        };
        let l = r.expect("both damage instructions and the pump lower");
        assert!(pumps(&l, k), "{l:?}");
    }
}

/// "If a creature is dealt damage this way, tap it": the release names the target, which redirected damage
/// was not dealt to (CR 614.9), so the ability is refused.
#[test]
fn an_arm_that_acts_on_the_target_instead_of_what_was_hurt_is_refused() {
    let one = r#"{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}"#;
    let hit = HIT.replace(
        r#"{"args":0,"kind":"Targets"}"#,
        &format!(r#"{{"args":{one},"kind":"Objects"}}"#),
    );
    assert_ne!(hit, HIT);
    let tap = format!(
        r#"{{"args":{{"operation":{{"args":{{"objects":{one},"tapped":true}},"kind":"SetTapped"}},"result":4294967295}},"kind":"Effect"}}"#
    );
    let asks = format!(
        r#"{{"args":{{"condition":{{"args":{{"left":{{"args":{{"args":{{"filter":{{"args":[{{"args":"Creature","kind":"CardType"}},{{"args":0,"kind":"DamagedBy"}}],"kind":"AllOf"}},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}},"kind":"Zone"}},"kind":"CountObjects"}},"test":{{"Compare":{{"comparison":"Greater","value":{{"args":0,"kind":"Constant"}}}}}}}},"kind":"Compare"}},"otherwise":{{"instructions":[]}},"then":{{"instructions":[{tap}]}}}},"kind":"If"}}"#
    );
    let Some(r) = judge(&[&hit, &asks]) else {
        return;
    };
    let why = r.expect_err("the arm names the target");
    assert!(
        why.iter().any(|w| w.contains("target of damage this way")),
        "{why:?}"
    );
}
