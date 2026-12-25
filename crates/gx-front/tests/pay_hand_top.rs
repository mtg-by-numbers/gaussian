//! "Put a card from your hand on top of your library" as an ability cost
//! (`gx_front::lower::ability::costs`, CR 118.3, 400.3, 602.2b, 608.2c): the
//! release spells it as a `PlayerAction` cost part whose body chooses one card
//! from the controller's hand and moves the selected card to the top of its
//! owner's library. It lowers to `CostPart::Move` with `Destination::LibraryTop`;
//! every other player, zone, count, position or arrival keeps `CostPart::PlayerAction`.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::fields;
use gx_front::json;
use gx_front::lower::{self, ability};
use gx_front::ogram::{self, FaceRec};
use gx_ir::cost::CostPart;
use gx_ir::effect::Destination;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};

const LOWERED: [&str; 3] = [
    "7818d6e0-74d8-46ae-94f6-d2a349c9507b",
    "8460abd9-ab5d-4a7e-8132-185b4a310190",
    // Its effect, prevention of one target spell's damage (CR 615.1), lowers too.
    "a116329a-343e-4f10-a122-38bf8b5ac2c8",
];
fn action_part(player: &str, zone: &str, count: u32, position: &str, order: &str) -> String {
    format!(
        r#"{{"PlayerAction":{{"body":{{"instructions":[
            {{"args":{{"operation":{{"args":{{"constraints":[],"count":{{"AsManyAsCan":{{"args":{count},"kind":"Constant"}}}},
            "objects":{{"args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Players":{{"players":{{"args":{player},"kind":"One"}},"zone":"{zone}"}}}}}},"kind":"Zone"}},
            "player":{player}}},"kind":"ChooseObjects"}},"result":0}},"kind":"Effect"}},
            {{"args":{{"operation":{{"args":{{"destination":{{"Library":{{"arrival":{{"counters":[],"states":[]}},"order":"{order}","position":"{position}"}}}},
            "objects":{{"args":0,"kind":"Selected"}},"qualifiers":[]}},"kind":"Move"}},"result":4294967295}},"kind":"Effect"}}
        ]}},"player":{player}}}}}"#
    )
}

fn cost_json(part: &str) -> gx_front::json::Value {
    json::parse(format!(r#"{{"parts":[{part}]}}"#).as_bytes()).expect("sample JSON")
}

/// CR 118.3, 400.3, 602.2b: putting one card from your hand on top of your
/// library as a cost lowers to `CostPart::Move` with `Destination::LibraryTop`
/// and reads every field.
#[test]
fn put_hand_card_on_top_of_library_lowers_with_no_unread_fields() {
    let you = r#"{"kind":"AbilityController"}"#;
    let c = cost_json(&action_part(you, "Hand", 1, "Top", "DestinationDefault"));
    let (res, ledger) = fields::armed(&c, || ability::cost(&c));
    let got = res.expect("cost lowers");
    assert_eq!(
        got.parts,
        vec![CostPart::Move {
            set: ObjSet::Zone {
                zone: Zone::Hand,
                players: Some(PlayerSet::One(PlayerRef::You)),
                filter: Filter::Any,
            },
            count: 1,
            to: Destination::LibraryTop,
        }]
    );
    let unread = ledger.unread(&c);
    assert!(unread.is_empty(), "unread fields: {unread:?}");
}

/// Another player, another zone, another library position, another order or a
/// count over one keeps the `CostPart::PlayerAction` refusal.
#[test]
fn other_shapes_keep_their_refusal() {
    let you = r#"{"kind":"AbilityController"}"#;
    let opp = r#"{"kind":"Opponent"}"#;
    let bad = [
        action_part(opp, "Hand", 1, "Top", "DestinationDefault"),
        action_part(you, "Graveyard", 1, "Top", "DestinationDefault"),
        action_part(you, "Hand", 2, "Top", "DestinationDefault"),
        action_part(you, "Hand", 1, "Bottom", "DestinationDefault"),
        action_part(you, "Hand", 1, "Top", "Random"),
    ];
    for p in bad {
        let c = cost_json(&p);
        let err = ability::cost(&c).expect_err("must refuse");
        assert_eq!(err, "CostPart::PlayerAction", "{p}");
    }
}

/// Three real faces with this cost lower in full.
#[test]
fn real_faces_of_hand_to_top_of_library_cost_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("pay_hand_top: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let mut found: Vec<FaceRec> = Vec::new();
    rel.faces(|f, _| {
        if LOWERED.contains(&f.oracle_id.as_str()) {
            found.push(f.clone());
        }
    })
    .expect("faces");
    assert!(LOWERED.iter().all(|id| found.iter().any(|f| f.oracle_id == *id)));
    let schema = Schema::new(&rel.schema).expect("schema");
    for f in &found {
        let id = f.oracle_id.as_str();
        assert_eq!(lower::judge(&schema, f).map(|_| ()), Ok(()), "{id}");
    }
}
