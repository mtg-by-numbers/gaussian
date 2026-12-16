//! A condition that tests whether a look put any card into the hand
//! (CR 608.2c, 701.20a) lowers and compiles: the
//! look is the lane's arrange effect, which keeps the cards it took in a set
//! register the count walks.
//!
//! The card is the release's own JSON, without its name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

const LOOK_THEN_DRAW: &str = r#"{"abilities":[{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"objects":{"args":{"count":{"args":5,"kind":"Constant"},"from":"Top","objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Library"}}},"kind":"Zone"}},"kind":"Take"},"player":{"kind":"AbilityController"}},"kind":"LookAt"},"result":0},"kind":"Effect"},{"args":{"operation":{"args":{"constraints":[{"CanMoveTo":{"destination":{"OwnersHand":{"counters":[],"states":[]}}}}],"count":{"UpTo":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Creature","kind":"CardType"},"objects":{"args":{"objects":{"args":0,"kind":"Observed"},"zone":"Library"},"kind":"InZone"}},"kind":"Matching"},"player":{"kind":"AbilityController"}},"kind":"ChooseObjects"},"result":1},"kind":"Effect"},{"args":{"operation":{"args":{"objects":{"args":1,"kind":"Selected"}},"kind":"Reveal"},"result":4294967295},"kind":"Effect"},{"args":{"operation":{"args":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"objects":{"args":1,"kind":"Selected"},"qualifiers":[]},"kind":"Move"},"result":2},"kind":"Effect"},{"args":{"operation":{"args":{"chooser":{"kind":"AbilityController"},"end":"Bottom","library_owner":{"kind":"AbilityController"},"objects":{"args":{"objects":{"args":{"excluding":{"args":[{"args":{"phase":"Before","result":2},"kind":"Transition"}],"kind":"Union"},"objects":{"args":0,"kind":"Observed"}},"kind":"Difference"},"zone":"Library"},"kind":"InZone"},"order":"Random"},"kind":"ReorderLibrary"},"result":4294967294},"kind":"Effect"},{"args":{"condition":{"args":{"args":{"left":{"args":{"args":[{"args":{"phase":"Before","result":2},"kind":"Transition"}],"kind":"Union"},"kind":"CountObjects"},"test":{"args":{"comparison":"Greater","value":{"args":0,"kind":"Constant"}},"kind":"Compare"}},"kind":"Compare"},"kind":"Not"},"otherwise":{"instructions":[]},"then":{"instructions":[{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Draw"},"result":4294967293},"kind":"Effect"}]}},"kind":"If"}]}},"kind":"Spell"}],"characteristics":{"card_types":["Sorcery"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":1},{"Color":"Green"}],"power_toughness":null,"subtypes":[],"supertypes":[]}}"#;

#[test]
fn a_draw_for_a_look_that_took_nothing_compiles() {
    let card = json::parse(LOOK_THEN_DRAW.as_bytes()).expect("sample JSON parses");
    let face = FaceRec {
        oracle_id: "test-compile-look-taken".into(),
        face_index: 0,
        name: "Standin Spell".into(),
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        printed_pt: "NotCreature".into(),
        meld: None,
        pool: true,
        card,
    };
    let lowered = lower::lower(&face).expect("the look and its condition lower");
    let row = compile(&lowered, &Subtypes::default()).expect("the count of the take compiles");
    assert!(!row.ops.is_empty());
}
