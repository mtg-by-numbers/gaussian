//! What an instruction moved, kept under an id of its own for a read no effect index serves
//! (`gx_front::lower::result_set::kept`; CR 608.2c, 608.2h).
//!
//! The cards below are the release's own JSON, without their names, cited by Oracle id prefix.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

/// A card chosen from a revealed hand is exiled; "if the card's mana value is 1 or less", a
/// token. Oracle id prefix `58f12f0d`.
const TESTS_THE_EXILED: &str = r#"{"abilities":[{"args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"kind":"Any"},"kind":"Player","players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"slot":0}]},"body":{"instructions":[{"args":{"operation":{"args":{"objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"zone":"Hand"}}},"kind":"Zone"}},"kind":"Reveal"},"result":0},"kind":"Effect"},{"args":{"operation":{"args":{"constraints":[],"count":{"AsManyAsCan":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":[{"args":{"args":"Land","kind":"CardType"},"kind":"Not"},{"args":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"kind":"OwnedBy"}],"kind":"AllOf"},"objects":{"args":{"objects":{"args":0,"kind":"Observed"},"zone":"Hand"},"kind":"InZone"}},"kind":"Matching"},"player":{"kind":"AbilityController"}},"kind":"ChooseObjects"},"result":1},"kind":"Effect"},{"args":{"operation":{"args":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"objects":{"args":1,"kind":"Selected"},"qualifiers":[]},"kind":"Move"},"result":2},"kind":"Effect"},{"args":{"condition":{"args":{"filter":{"args":{"property":"ManaValue","test":{"args":{"comparison":"LessOrEqual","value":{"args":1,"kind":"Constant"}},"kind":"Compare"}},"kind":"Property"},"object":{"args":{"index":0,"phase":"After","result":2},"kind":"Result"}},"kind":"ObjectMatches"},"otherwise":{"instructions":[]},"then":{"instructions":[{"args":{"operation":{"args":{"entry":{"controller":null,"counters":[],"states":[],"tapped":false},"players":{"args":{"kind":"AbilityController"},"kind":"One"},"tokens":[{"amount":{"args":1,"kind":"Constant"},"recipe":{"Defined":{"abilities":[{"args":{"kind":"Flying"},"kind":"Keyword"}],"abilities_of":null,"card_types":["Creature"],"chosen_color":false,"chosen_creature_type":false,"colors":["White","Black"],"name":"FromSubtypes","power_toughness":[{"args":1,"kind":"Constant"},{"args":1,"kind":"Constant"}],"subtypes":["Spirit"],"supertypes":[]}},"words":"CreatingEffect"}]},"kind":"CreateTokens"},"result":4294967295},"kind":"Effect"}]}},"kind":"If"}]}},"kind":"Spell"}],"characteristics":{"card_types":["Sorcery"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Color":"White"},{"Color":"Black"}],"power_toughness":null,"subtypes":[],"supertypes":[]}}"#;

/// "You may" search for a card and put it into the hand; "if you don't put a card into your hand
/// this way", a token. Oracle id prefix `049d8b06`.
const TESTS_THE_FOUND: &str = r#"{"abilities":[{"args":{"ability":{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"body":{"instructions":[{"args":{"operation":{"args":{"also":[],"choices":[{"constraints":[],"count":{"UpTo":{"args":1,"kind":"Constant"}},"filter":{"args":"Food","kind":"Subtype"}}],"either":false,"library_owner":{"kind":"AbilityController"},"outside":false,"searcher":{"kind":"AbilityController"},"top":null},"kind":"Search"},"result":0},"kind":"Effect"},{"args":{"operation":{"args":{"objects":{"args":0,"kind":"Selected"}},"kind":"Reveal"},"result":4294967295},"kind":"Effect"},{"args":{"operation":{"args":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"objects":{"args":0,"kind":"Selected"},"qualifiers":[]},"kind":"Move"},"result":1},"kind":"Effect"},{"args":{"operation":{"args":{"excluding":null,"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Shuffle"},"result":4294967294},"kind":"Effect"}]},"decider":{"kind":"AbilityController"}},"kind":"Optional"},{"args":{"condition":{"args":{"left":{"args":{"args":{"phase":"Before","result":1},"kind":"Transition"},"kind":"CountObjects"},"test":{"args":{"comparison":"Equal","value":{"args":0,"kind":"Constant"}},"kind":"Compare"}},"kind":"Compare"},"otherwise":{"instructions":[]},"then":{"instructions":[{"args":{"operation":{"args":{"entry":{"controller":null,"counters":[],"states":[],"tapped":false},"players":{"args":{"kind":"AbilityController"},"kind":"One"},"tokens":[{"amount":{"args":1,"kind":"Constant"},"recipe":{"Defined":{"abilities":[{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"amount":{"args":3,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},"result":4294967295},"kind":"Effect"}]},"cost":{"parts":[{"Mana":[{"Generic":2}]},"TapSymbol",{"Sacrifice":{"choose":null,"objects":{"args":{"kind":"Source"},"kind":"One"}}}]},"limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false},"origin":"Ordinary"},"kind":"Activated"}],"abilities_of":null,"card_types":["Artifact"],"chosen_color":false,"chosen_creature_type":false,"colors":[],"name":"FromSubtypes","power_toughness":null,"subtypes":["Food"],"supertypes":[]}},"words":"Rules"}]},"kind":"CreateTokens"},"result":4294967293},"kind":"Effect"}]}},"kind":"If"}]},"event":{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"},"label":null,"reminder":true},"kind":"WithPresentation"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":1},{"Color":"Green"}],"power_toughness":[1,2],"subtypes":["Human","Citizen"],"supertypes":[]}}"#;

/// The abilities the card `json` lowers to, as text; `None` with no release.
fn lowered(json: &str) -> Option<Result<String, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("kept_moves: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let face = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(json.as_bytes()).expect("sample JSON parses"),
    };
    Some(lower::judge(&schema, &face).map(|l| format!("{:?}", l.card.abilities)))
}

/// The exiled card is kept, and the test of it reads the kept set.
#[test]
fn a_test_of_the_card_a_move_exiled_reads_the_kept_set() {
    let Some(r) = lowered(TESTS_THE_EXILED) else {
        return;
    };
    let s = r.expect("lowers");
    assert!(s.contains("Kept(130, "), "{s}");
    assert!(s.contains("MovedWhere(130, "), "{s}");
}

/// The mover is in the arm of a "may", the read after it.
#[test]
fn a_move_in_an_arm_is_read_after_the_arm() {
    let Some(r) = lowered(TESTS_THE_FOUND) else {
        return;
    };
    let s = r.expect("lowers");
    assert!(s.contains("Kept(129, "), "{s}");
    assert!(!s.contains("Moved(1)"), "{s}");
}

/// The object as it was before the move is another read, and keeps its refusal (CR 608.2h).
#[test]
fn the_card_as_it_was_before_the_move_refuses() {
    let before = TESTS_THE_EXILED.replace(r#""phase":"After""#, r#""phase":"Before""#);
    assert_ne!(before, TESTS_THE_EXILED);
    let Some(r) = lowered(&before) else {
        return;
    };
    r.expect_err("refuses");
}
