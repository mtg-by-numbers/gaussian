//! Cache-key and custom-variant unit tests for [`super`].

use super::*;

#[test]
fn creature_types_lower_but_custom_variants_refuse() {
    assert!(lowered("CreatureType::Stub"));
    assert!(lowered("SubType::Stub"));
    assert!(!lowered("CreatureType::Custom"));
    assert!(!lowered("SubType::Custom"));
    assert!(!lowered("CounterName::Custom"));
    let custom = crate::json::parse(
        br#"{"kind":"Subtype","args":{"Custom":{"domain":"Creature","name":"Stub"}}}"#,
    )
    .expect("json");
    assert_eq!(filter::filter(&custom), Err("SubType::Custom".into()));
}

fn intrinsic_colours(types: Vec<CardType>, subtypes: &[&str]) -> Vec<Mana> {
    let mut card = Card {
        types,
        subtypes: subtypes.iter().map(|s| (*s).to_owned()).collect(),
        ..Card::default()
    };
    intrinsic(&mut card);
    card.abilities
        .iter()
        .map(|a| match a {
            Ability::Activated { cost, body, .. } => {
                assert_eq!(cost.parts, [CostPart::Tap]);
                match body.effects.as_slice() {
                    [Effect::AddMana(v)] if v.len() == 1 && v[0].1 == 1 => v[0].0,
                    other => panic!("unexpected intrinsic effects: {other:?}"),
                }
            }
            other => panic!("unexpected intrinsic ability: {other:?}"),
        })
        .collect()
}

#[test]
fn intrinsic_basic_land_mana_emits_in_canonical_wubrg_order() {
    // Non-WUBRG two-basic-type dual lands emit WUBRG order (CR 305.6).
    assert_eq!(
        intrinsic_colours(vec![CardType::Land], &["Forest", "Plains"]),
        vec![Mana::W, Mana::G]
    );
    assert_eq!(
        intrinsic_colours(vec![CardType::Land], &["Mountain", "Plains"]),
        vec![Mana::W, Mana::R]
    );
    assert_eq!(
        intrinsic_colours(vec![CardType::Land], &["Forest", "Island"]),
        vec![Mana::U, Mana::G]
    );
    // Multi-basic and reversed five-type lands also emit in WUBRG order, once per type.
    assert_eq!(
        intrinsic_colours(vec![CardType::Land], &["Forest", "Plains", "Island"]),
        vec![Mana::W, Mana::U, Mana::G]
    );
    assert_eq!(
        intrinsic_colours(
            vec![CardType::Land],
            &["Forest", "Mountain", "Swamp", "Island", "Plains", "Forest"],
        ),
        vec![Mana::W, Mana::U, Mana::B, Mana::R, Mana::G]
    );
    // Non-lands never gain intrinsic basic-land mana abilities.
    assert_eq!(
        intrinsic_colours(vec![CardType::Creature], &["Forest", "Plains"]),
        vec![]
    );
}

fn token_colours(types: Vec<CardType>, subtypes: &[&str]) -> Vec<Ability> {
    let subtypes: Vec<String> = subtypes.iter().map(|s| (*s).to_owned()).collect();
    basic_land_abilities(types.contains(&CardType::Land), &subtypes)
}

#[test]
fn a_token_face_gets_the_basic_land_mana_of_each_of_its_types() {
    use crate::json::parse;
    let face = |types: &str, subtypes: &str| {
        let d = parse(
            format!(
                r#"{{"name":"FromSubtypes","card_types":[{types}],"subtypes":[{subtypes}],"abilities":[]}}"#
            )
            .as_bytes(),
        )
        .expect("json");
        tokens::face(&d).expect("face")
    };
    let one = face(r#""Creature","Land""#, r#""Forest""#);
    assert_eq!(
        one.abilities,
        token_colours(vec![CardType::Land], &["Forest"])
    );
    assert_eq!(one.abilities.len(), 1);
    let all = face(
        r#""Land""#,
        r#""Forest","Mountain","Swamp","Island","Plains""#,
    );
    assert_eq!(all.abilities.len(), 5);
    // CR 305.6: no land, no ability.
    assert!(face(r#""Creature""#, r#""Forest""#).abilities.is_empty());
}

/// An invented face whose card IR has `layout` `layout` and a stand-in sticker
/// datum, under record layout `normal`.
fn sheet_face(layout: &str) -> FaceRec {
    let s = format!(
        r#"{{"data":[{{"name":"Stickers","value":{{"kind":"Stickers","args":[{{"Name":"Stand"}}]}}}}],"faces":[],"layout":"{layout}","schema_version":240}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000006229".into(),
        face_index: 0,
        layout: "normal".into(),
        pool: true,
        status: "unique".into(),
        readings: 1,
        card: crate::json::parse(s.as_bytes()).expect("sample JSON parses"),
        printed_pt: "Absent".into(),
        name: "Stand In".into(),
        meld: None,
    }
}

#[test]
fn a_sticker_sheet_refuses_by_its_layout() {
    let schema_json = crate::json::parse(br#"{"schema":{"types":{}}}"#).expect("json");
    let schema = Schema::new(&schema_json).expect("schema");
    let sheet = sheet_face("StickerSheet");
    let why = vec![shape("sticker sheet")];
    assert_eq!(judge(&schema, &sheet).err(), Some(why.clone()));
    assert_eq!(faces::judge_card(&schema, &[&sheet]).err(), Some(why));
    // The same face under any other IR layout is not refused as a sheet.
    let other = sheet_face("Normal");
    let kept = judge(&schema, &other).err().unwrap_or_default();
    assert!(!kept.contains(&shape("sticker sheet")), "{kept:?}");
}
