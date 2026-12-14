//! Lowering for "draw up to N" (CR 121.2, 608.2d): `Operation::DrawUpTo` of one
//! player is `Effect::DrawUpTo`; a set of players stays refused.

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower::index::Index;
use gx_front::lower::{self};
use gx_front::ogram::{self, FaceRec, Release};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;
use gx_ir::value::Value as Num;

/// Each player but the controller chooses up to three cards, on entering.
const OTHERS_UP_TO_THREE: &str = "8ccb3bca-73da-450d-a9d0-61d3e2bd05a5";
/// Every player chooses up to seven cards, in a spell's second loop.
const ALL_UP_TO_SEVEN: &str = "f9b02a7c-c122-4282-90e2-81fcfa663193";

fn face(players: &str) -> FaceRec {
    let s = format!(
        r#"{{"characteristics":{{"card_types":["Sorcery"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":1}}],"power_toughness":null}},"abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"DrawUpTo","args":{{"amount":{{"kind":"Constant","args":2}},"players":{players}}}}}}}}}]}}}}}}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000004793".into(),
        name: "Stub Standin".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Absent".into(),
        meld: None,
        card: parse(s.as_bytes()).expect("sample JSON parses"),
    }
}

#[test]
fn draw_up_to_one_player_lowers_and_a_set_refuses() {
    let one = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
    let Ability::Spell(b) = lower::lower(&face(one)).expect("lowers").abilities.remove(0) else {
        panic!("expected spell");
    };
    assert_eq!(
        b.effects,
        vec![Effect::DrawUpTo {
            player: PlayerRef::You,
            n: Num::Fixed(2)
        }]
    );
    for set in [r#"{"kind":"All"}"#, r#"{"kind":"OthersThan","args":{"kind":"AbilityController"}}"#] {
        assert!(lower::lower(&face(set)).is_err(), "must refuse {set}");
    }
}

#[test]
fn real_draw_up_to_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("draw_up_to: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).unwrap();
    for id in [OTHERS_UP_TO_THREE, ALL_UP_TO_SEVEN] {
        let got = ix.lower_one(id).unwrap().expect("card should lower");
        assert!(format!("{:?}", got.card.abilities).contains("DrawUpTo"), "{id}");
    }
}
