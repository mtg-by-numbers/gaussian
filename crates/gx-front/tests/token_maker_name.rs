//! A card name in an ability of a token (`gx-front::lower::tokens`, CR 111.3, 201.2): the card of
//! that name, also when it is the card that makes the token. Invented JSON literals only.

gx_alloc::install!();

use gx_front::json;
use gx_front::lower::ability::effects_of;
use gx_front::lower::meld::hold_name;

/// "Create a 1/1 creature token with 'When this token dies, exile all cards named Stub from all
/// graveyards.'"
const MAKES: &str = r#"{"kind":"CreateTokens","args":{
  "entry":{"controller":null,"counters":[],"states":[],"tapped":false},
  "players":{"kind":"One","args":{"kind":"AbilityController"}},
  "tokens":[{"amount":{"kind":"Constant","args":1},"words":"CreatingEffect","recipe":{"Defined":{
    "abilities":[{"kind":"Triggered","args":{"announcement":{"modes":null,"targets":[]},
      "body":{"instructions":[{"kind":"Effect","args":{"result":0,"operation":{"kind":"Move","args":{
        "destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},
        "objects":{"kind":"Zone","args":{"kind":"Card","filter":{"kind":"Name","args":"Stub"},
          "scope":{"Players":{"players":{"kind":"All"},"zone":"Graveyard"}}}},
        "qualifiers":[]}}}}]},
      "event":{"ZoneChange":{"from":"Battlefield","objects":{"kind":"SameObject","args":{"kind":"Source"}},
        "to":"Graveyard"}},
      "intervening_if":null,"limits":{"per_turn":null,"total":null}}}],
    "abilities_of":null,"card_types":["Creature"],"chosen_color":false,"chosen_creature_type":false,
    "colors":["White"],"name":"FromSubtypes",
    "power_toughness":[{"kind":"Constant","args":1},{"kind":"Constant","args":1}],
    "subtypes":["Soldier"],"supertypes":[]}}}]}}"#;

#[test]
fn a_name_in_a_tokens_ability_is_the_cards_not_the_tokens() {
    let v = json::parse(MAKES.as_bytes()).expect("sample JSON parses");
    for maker in ["Stub", "Another"] {
        let _name = hold_name(maker);
        let got = format!("{:?}", effects_of(&v).expect("lowers"));
        assert!(got.contains(r#"Named("Stub")"#), "{maker}: {got}");
        assert!(!got.contains("SharesNameWith"), "{maker}: {got}");
    }
}
