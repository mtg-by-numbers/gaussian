//! Cache-key and custom-variant unit tests for [`super`].

use super::*;

#[test]
fn a_custom_subtype_refuses_by_name() {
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

/// What `text` lowers to as a printed ability.
fn printed(text: &str) -> Result<Vec<Ability>, Refusal> {
    let mut card = Card::default();
    let a = crate::json::parse(text.as_bytes()).expect("json");
    dedup::push_printed(&mut card, false, &a).map(|()| card.abilities)
}

/// The three words of a Planechase game alone do nothing (CR 701.31a, 901.1). Any other instruction that nothing
/// reads refuses, alone, beside one of them and under a "you may"; so does a replacement of any other event.
#[test]
fn only_the_words_of_a_planechase_game_do_nothing() {
    let you = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
    let act = |action: &str| {
        format!(
            r#"{{"kind":"Effect","args":{{"result":9,"operation":{{"kind":"Keyword","args":{{"actor":{you},"action":{action}}}}}}}}}"#
        )
    };
    let tap = |steps: &str| {
        printed(&format!(
            r#"{{"kind":"Activated","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{steps}]}},"cost":{{"parts":["TapSymbol"]}},"limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},"origin":"Ordinary"}}}}"#
        ))
    };
    let may = |steps: &str| {
        format!(
            r#"{{"kind":"Optional","args":{{"decider":{{"kind":"AbilityController"}},"body":{{"instructions":[{steps}]}}}}}}"#
        )
    };
    let instead = |event: &str| {
        printed(&format!(
            r#"{{"kind":"Replacement","args":{{"active":"Battlefield","body":{{"instructions":[{}]}},"event":{{"Player":{{"event":{event},"players":{you}}}}}}}}}"#,
            act(r#""Planeswalk""#)
        ))
    };
    let words = [r#""Planeswalk""#, r#""ChaosEnsues""#, r#""RollPlanarDie""#];
    for w in words {
        for steps in [act(w), may(&act(w))] {
            let got = tap(&steps).expect("a word that does nothing");
            let [Ability::Activated { body, .. }] = &got[..] else {
                panic!("{w}: {got:?}");
            };
            assert!(body.effects.is_empty(), "{w}: {body:?}");
        }
        assert_eq!(instead(w), Ok(Vec::new()), "{w}");
    }
    let refused = |steps: &str, what: &str| match tap(steps) {
        Err(why) => assert!(why.starts_with("KeywordAction::"), "{what}: {why}"),
        Ok(got) => panic!("{what}: {got:?}"),
    };
    for other in [
        r#""Planeswalks""#,
        r#""planeswalk""#,
        r#""SetSchemeInMotion""#,
        r#""Unheard""#,
        r#""""#,
        "null",
        r#"{"Planeswalk":{}}"#,
        r#"{"Unheard":{"times":null}}"#,
    ] {
        let steps = act(other);
        refused(&steps, &format!("{other}"));
        refused(&may(&steps), &format!("may {other}"));
        for w in words {
            let both = format!("{},{steps}", act(w));
            refused(&both, &format!("{w}, {other}"));
            refused(&may(&both), &format!("may {w}, {other}"));
        }
        assert!(instead(other).is_err(), "instead of {other}");
    }
}
