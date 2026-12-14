//! Dungeons lower as cards (CR 309.1, 309.2): a face with one `Room` triggered
//! ability per room, in order, and "venture into the dungeon" lowers to
//! `Effect::Venture` (CR 701.49a). A dungeon is outside the census pool, so
//! `lower::dungeon::cards` reads the release's faces. A hand-written face
//! checks the lowering; the release's own dungeons are each lowered or left out
//! by name. Skips, saying so, without the release.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::PlayerRef;
use gx_front::ir::keyword::Keyword;
use gx_front::lower::{self, dungeon};
use gx_front::ogram::{self, FaceRec, Release};
use gx_front::json;

const VENTURE: &str = r#"{"args":{"operation":{"args":{"action":"Venture","actor":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Keyword"},"result":4294967295},"kind":"Effect"}"#;
const LIFE: &str = r#"{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},"result":4294967295},"kind":"Effect"}"#;

fn room(name: &str, leads: &[&str], effect: &str) -> String {
    let leads: Vec<String> = leads.iter().map(|l| format!("\"{l}\"")).collect();
    format!(
        r#"{{"args":{{"body":{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{effect}]}}}},"kind":"Spell"}},"leads_to":[{}],"name":"{name}"}},"kind":"DungeonRoom"}}"#,
        leads.join(",")
    )
}

fn face(rooms: &[String]) -> FaceRec {
    let card = format!(
        r#"{{"abilities":[{}],"characteristics":{{"card_types":["Dungeon"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":null,"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#,
        rooms.join(",")
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: false,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Absent".into(),
        meld: None,
        card: json::parse(card.as_bytes()).expect("sample JSON parses"),
    }
}

fn release() -> Option<Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("dungeon_cards: SKIP: {}", ogram::ABSENT);
        return None;
    };
    Some(Release::open(&dir).expect("the pinned release checks"))
}

#[test]
fn every_room_lowers_in_order_and_a_venture_is_an_effect() {
    let Some(rel) = release() else { return };
    let schema = Schema::new(&rel.schema).expect("schema");
    let f = face(&[
        room("First", &["Second", "Third"], LIFE),
        room("Second", &["Third"], VENTURE),
        room("Third", &[], LIFE),
    ]);
    let l = lower::judge(&schema, &f).expect("the dungeon lowers");
    let rooms: Vec<_> = l
        .card
        .abilities
        .iter()
        .map(|a| match a {
            Ability::Triggered {
                event: TriggerEvent::Room { name, leads_to },
                body,
            } => (name.as_str(), leads_to.len(), body.effects.clone()),
            other => panic!("not a room: {other:?}"),
        })
        .collect();
    assert_eq!(rooms.len(), 3);
    assert_eq!((rooms[0].0, rooms[0].1), ("First", 2));
    assert_eq!(rooms[1].2, vec![Effect::Venture(PlayerRef::You)]);
}

#[test]
fn a_room_that_does_not_lower_leaves_its_dungeon_out() {
    let Some(rel) = release() else { return };
    let schema = Schema::new(&rel.schema).expect("schema");
    let bad = r#"{"args":{"operation":{"args":{"action":"Venture","actor":{"args":{"kind":"EachPlayer"},"kind":"All"}},"kind":"Keyword"},"result":4294967295},"kind":"Effect"}"#;
    let f = face(&[room("Only", &[], bad)]);
    assert!(lower::judge(&schema, &f).is_err());
}

/// Every Dungeon face of the release is lowered or named as left out.
#[test]
fn each_release_dungeon_is_lowered_or_left_out_by_name() {
    let Some(rel) = release() else { return };
    let ds = dungeon::cards(&rel).expect("the faces read");
    assert_eq!(ds.cards.len() + ds.left_out.len(), 4);
    for (name, kinds) in &ds.left_out {
        assert!(!name.is_empty() && !kinds.is_empty(), "{name}: {kinds:?}");
    }
}

/// The release's flag of a dungeon a free venture never begins (CR 701.49d), on a
/// face of the layout the initiative's dungeon has, lowers to its own ability.
#[test]
fn the_flag_of_a_dungeon_begun_only_by_name_lowers() {
    let Some(rel) = release() else { return };
    let schema = Schema::new(&rel.schema).expect("schema");
    let flag = r#"{"args":"VentureOnlyByName","kind":"Unique"}"#;
    let mut f = face(&[flag.to_owned(), room("Only", &[], LIFE)]);
    f.layout = "double_faced_token".into();
    let l = lower::judge(&schema, &f).expect("the flagged dungeon lowers");
    assert_eq!(l.card.abilities[0], Ability::Keyword(Keyword::VentureOnlyByName));
    assert_eq!(l.card.abilities.len(), 2);
    // Another face of that layout is no dungeon: still refused.
    let mut other = face(&[room("Only", &[], LIFE)]);
    other.layout = "double_faced_token".into();
    other.card = json::parse(
        br#"{"abilities":[],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":null,"power_toughness":[1,1],"subtypes":[],"supertypes":[]}}"#,
    )
    .expect("json");
    assert!(lower::judge(&schema, &other).is_err());
}

/// "Take the initiative" is an effect of its actor (CR 727.2).
#[test]
fn taking_the_initiative_is_an_effect() {
    let Some(rel) = release() else { return };
    let schema = Schema::new(&rel.schema).expect("schema");
    let take = VENTURE.replace("\"Venture\"", "\"TakeInitiative\"");
    let l = lower::judge(&schema, &face(&[room("Only", &[], &take)])).expect("lowers");
    match &l.card.abilities[0] {
        Ability::Triggered { body, .. } => {
            assert_eq!(body.effects, vec![Effect::TakeInitiative(PlayerRef::You)]);
        }
        other => panic!("{other:?}"),
    }
}
