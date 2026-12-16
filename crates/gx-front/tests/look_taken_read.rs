//! A test that a look put no card into the hand, after a look that took cards
//! (CR 608.2c, 400.7j, 701.20a): the count of the cards the take moved, read
//! by the next condition, is `MovedWhere(i, Any)` of the look's effect.
//!
//! The card below is the release's own JSON, without its name.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

/// A look at five cards, an optional take of a creature card into the hand, the
/// rest to the bottom at random, and a draw when no card was taken.
const LOOK_THEN_DRAW: &str = r#"{"abilities":[{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"objects":{"args":{"count":{"args":5,"kind":"Constant"},"from":"Top","objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Library"}}},"kind":"Zone"}},"kind":"Take"},"player":{"kind":"AbilityController"}},"kind":"LookAt"},"result":0},"kind":"Effect"},{"args":{"operation":{"args":{"constraints":[{"CanMoveTo":{"destination":{"OwnersHand":{"counters":[],"states":[]}}}}],"count":{"UpTo":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Creature","kind":"CardType"},"objects":{"args":{"objects":{"args":0,"kind":"Observed"},"zone":"Library"},"kind":"InZone"}},"kind":"Matching"},"player":{"kind":"AbilityController"}},"kind":"ChooseObjects"},"result":1},"kind":"Effect"},{"args":{"operation":{"args":{"objects":{"args":1,"kind":"Selected"}},"kind":"Reveal"},"result":4294967295},"kind":"Effect"},{"args":{"operation":{"args":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"objects":{"args":1,"kind":"Selected"},"qualifiers":[]},"kind":"Move"},"result":2},"kind":"Effect"},{"args":{"operation":{"args":{"chooser":{"kind":"AbilityController"},"end":"Bottom","library_owner":{"kind":"AbilityController"},"objects":{"args":{"objects":{"args":{"excluding":{"args":[{"args":{"phase":"Before","result":2},"kind":"Transition"}],"kind":"Union"},"objects":{"args":0,"kind":"Observed"}},"kind":"Difference"},"zone":"Library"},"kind":"InZone"},"order":"Random"},"kind":"ReorderLibrary"},"result":4294967294},"kind":"Effect"},{"args":{"condition":{"args":{"args":{"left":{"args":{"args":[{"args":{"phase":"Before","result":2},"kind":"Transition"}],"kind":"Union"},"kind":"CountObjects"},"test":{"args":{"comparison":"Greater","value":{"args":0,"kind":"Constant"}},"kind":"Compare"}},"kind":"Compare"},"kind":"Not"},"otherwise":{"instructions":[]},"then":{"instructions":[{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Draw"},"result":4294967293},"kind":"Effect"}]}},"kind":"If"}]}},"kind":"Spell"}],"characteristics":{"card_types":["Sorcery"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":1},{"Color":"Green"}],"power_toughness":null,"subtypes":[],"supertypes":[]}}"#;

fn judge(card: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("look_taken_read: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let rec = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card.as_bytes()).expect("sample JSON parses"),
    };
    Some(lower::judge(&schema, &rec))
}

/// CR 608.2c, 701.20a: the draw reads the cards the look took, not the rest.
#[test]
fn a_look_that_took_nothing_is_read_by_the_next_condition() {
    let Some(r) = judge(LOOK_THEN_DRAW) else {
        return;
    };
    let l = r.expect("the look and its condition lower");
    let s = format!("{:?}", l.card.abilities);
    assert!(s.contains("MovedWhere(0, Any)"), "{s}");
}

/// A condition naming a result no instruction made keeps its refusal.
#[test]
fn a_condition_of_no_move_refuses() {
    let card = LOOK_THEN_DRAW.replace(r#""phase":"Before","result":2"#, r#""phase":"Before","result":9"#);
    assert_ne!(card, LOOK_THEN_DRAW);
    if let Some(r) = judge(&card) {
        assert!(r.is_err(), "a result nothing made refuses");
    }
}
