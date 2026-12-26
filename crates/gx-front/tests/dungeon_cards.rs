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
use gx_front::ir::filter::{ObjSet, PlayerRef};
use gx_front::ir::library::{Library, Rest, Take};
use gx_front::ir::value::Value;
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

/// Every Dungeon face of the release lowers whole (all four dungeons).
#[test]
fn each_release_dungeon_is_lowered_or_left_out_by_name() {
    let Some(rel) = release() else { return };
    let ds = dungeon::cards(&rel).expect("the faces read");
    assert!(ds.left_out.is_empty(), "left out: {:?}", ds.left_out);
    assert_eq!(ds.cards.len(), 4);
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

/// The initiative's dungeon (Oracle id 36b61021-72f0-4c22-a41d-9b2f093d7ca8) lowers
/// whole: its last room reveals ten cards, one creature card among them enters with
/// three +1/+1 counters, the creature gains hexproof until its controller's next turn
/// and the library is shuffled (CR 701.20a, 122.6, 608.2c, 611.2c, 701.24a).
#[test]
fn the_initiatives_dungeon_lowers_with_its_last_room() {
    let Some(rel) = release() else { return };
    let ds = dungeon::cards(&rel).expect("the faces read");
    let id = "36b61021-72f0-4c22-a41d-9b2f093d7ca8";
    let l = ds.cards.iter().find(|l| l.oracle_id == id).expect("it lowers");
    let Some(Ability::Triggered { body, .. }) = l.card.abilities.last() else {
        panic!("a room is the last ability");
    };
    let [Effect::Library(reveal), Effect::Continuous(grant), Effect::Library(shuffle)] =
        body.effects.as_slice()
    else {
        panic!("{:?}", body.effects);
    };
    let Library::RevealArrangeCounters { n, take, count, rest, .. } = &**reveal else {
        panic!("{reveal:?}");
    };
    assert_eq!((n, take, count, rest), (&Value::Fixed(10), &Take::Exactly(1), &Value::Fixed(3), &Rest::Stay));
    assert_eq!(
        grant.on,
        gx_front::ir::effect::Recipient::Objects(ObjSet::Created(0))
    );
    assert!(matches!(&**shuffle, Library::Shuffle(_)));
}

/// CR 701.49a: a game whose cards venture holds the release's dungeons or does not start; a
/// game with no such card never reads the release.
#[test]
fn a_venture_without_a_readable_release_is_an_error() {
    let Some(rel) = release() else { return };
    let schema = Schema::new(&rel.schema).expect("schema");
    let nowhere = std::path::Path::new("no/such/release");
    for word in ["Venture", "TakeInitiative"] {
        let op = VENTURE.replace("\"Venture\"", &format!("\"{word}\""));
        let l = lower::judge(&schema, &face(&[room("Only", &[], &op)])).expect("lowers");
        let e = dungeon::outside(&[&l], nowhere).expect_err(word);
        assert!(e.starts_with("dungeons: Io"), "{e}");
        assert_eq!(dungeon::outside(&[&l], rel.dir()).expect("reads").cards.len(), 4);
    }
    assert!(dungeon::outside(&[], nowhere).expect("not read").cards.is_empty());
}
