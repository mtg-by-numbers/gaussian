//! A player-rule prohibition of the game's end (CR 101.2, 104.3a, 104.2b):
//! "you can't lose the game" and "your opponents can't win the game" lower to
//! one `StaticAbility` each over a player scope, carrying
//! `Change::ProhibitGameEnd`. The release's two `Ordinary` shapes are used
//! here as literals; the `reason` field of `LoseGame` and a subject that is
//! neither "you" nor your opponents keep their refusals.

gx_alloc::install!();

use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::statics::{Scope, StaticAbility};

fn parse(s: &str) -> Value {
    json::parse(s.as_bytes()).expect("sample JSON parses")
}

/// "You can't lose the game".
const CANT_LOSE: &str = r#"{"kind":"Static","args":{"kind":"Ordinary",
    "affected":{"Players":{"kind":"One","args":{"kind":"AbilityController"}}},
    "changes":[{"kind":"PlayerRule","args":{"Prohibit":{"LoseGame":{"reason":null}}}}]}}"#;

/// "Your opponents can't win the game".
const OPPONENTS_CANT_WIN: &str = r#"{"kind":"Static","args":{"kind":"Ordinary",
    "affected":{"Players":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}},
    "changes":[{"kind":"PlayerRule","args":{"Prohibit":"WinGame"}}]}}"#;

/// An invented creature whose two abilities are the two release statics.
fn face() -> FaceRec {
    let card = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":[],
            "color_indicator":[],"mana_cost":[{{"Generic":3}}],
            "power_toughness":[3,3]}},
            "abilities":[{CANT_LOSE},{OPPONENTS_CANT_WIN}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-4000-8000-000000000000".into(),
        name: "Stub Dawnward Warden".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: parse(&card),
    }
}

/// The card's static abilities, in printed order.
fn statics(f: &FaceRec) -> Vec<StaticAbility> {
    lower::lower(f)
        .expect("the face lowers")
        .abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Static(s) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

/// The refusal lowering the one static `s` gives.
fn refusal(s: &str) -> String {
    let card = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":[],
            "color_indicator":[],"mana_cost":[{{"Generic":1}}],
            "power_toughness":[1,1]}},
            "abilities":[{s}]}}"#
    );
    let f = FaceRec {
        oracle_id: "00000000-0000-4000-8000-000000000000".into(),
        name: "Stub Refused Static".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: parse(&card),
    };
    lower::lower(&f).expect_err("the static refuses")
}

#[test]
fn you_cannot_lose_lowers_to_a_player_prohibition() {
    let s = statics(&face());
    assert_eq!(s[0].scope, Scope::Players(PlayerSet::One(PlayerRef::You)));
    assert_eq!(s[0].changes, vec![Change::ProhibitGameEnd { win: false }]);
    assert_eq!(s[0].cond, None);
}

#[test]
fn your_opponents_cannot_win_lowers_to_a_player_prohibition() {
    let s = statics(&face());
    assert_eq!(
        s[1].scope,
        Scope::Players(PlayerSet::Opponents(PlayerRef::You))
    );
    assert_eq!(s[1].changes, vec![Change::ProhibitGameEnd { win: true }]);
    assert_eq!(s[1].cond, None);
}

/// CR 101.2: a loss with a reason is a shape no card in the decks fills, so
/// it keeps its own refusal rather than dropping the reason.
#[test]
fn a_reason_on_lose_game_refuses() {
    let s = r#"{"kind":"Static","args":{"kind":"Ordinary",
        "affected":{"Players":{"kind":"One","args":{"kind":"AbilityController"}}},
        "changes":[{"kind":"PlayerRule","args":{"Prohibit":{"LoseGame":{"reason":"NonpositiveLife"}}}}]}}"#;
    assert_eq!(refusal(s), "shape:prohibition reason");
}

/// The subject must be "you" or your opponents: "players can't lose" for
/// every seat has no home in this static.
#[test]
fn a_subject_for_every_seat_refuses() {
    let s = r#"{"kind":"Static","args":{"kind":"Ordinary",
        "affected":{"Players":{"kind":"All"}},
        "changes":[{"kind":"PlayerRule","args":{"Prohibit":{"LoseGame":{"reason":null}}}}]}}"#;
    assert_eq!(refusal(s), "shape:prohibition subject");
}
