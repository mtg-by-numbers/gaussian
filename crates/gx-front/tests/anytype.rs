//! "Spend mana as though it were mana of any type" is any type for the one card
//! the pinned release reads as any colour (#4509; CR 609.4b, 107.4c), and the
//! pool's `spend_as` readings are counted by kind so a new release that changes
//! one is seen.

gx_alloc::install!();

use gx_front::json;
use gx_front::lower::{self, anytype};
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::change::Change;

const NAMED: &str = anytype::MISREAD[0];
const OTHER: &str = "00000000-0000-0000-0000-000000000000";

/// The face of a static that lets its controller cast creature spells from the
/// top of the library and spend mana as `spend` over the same spells.
fn card(id: &str, spend: &str) -> FaceRec {
    let cards = r#"{"args":{"count":{"args":1,"kind":"Constant"},"from":"Top","objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"Affected"},"kind":"One"},"zone":"Library"}}},"kind":"Zone"}},"kind":"Take"}"#;
    let body = format!(
        r#"{{"abilities":[{{"args":{{"affected":{{"Players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}}}},"changes":[{{"args":{{"PlayPermission":{{"action":"CastSpell","cards":{cards},"cast_effects":null,"counter_payment":null,"filter":{{"args":"Creature","kind":"CardType"}},"origins":["Library"],"terms":null}}}},"kind":"PlayerRule"}},{{"args":{{"SpendManaAs":{{"on":{{"Spells":{{"args":"Creature","kind":"CardType"}}}},"spend_as":"{spend}"}}}},"kind":"PlayerRule"}}],"kind":"Ordinary"}},"kind":"Static"}}],"characteristics":{{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Generic":3}},{{"Color":"Green"}}],"power_toughness":[3,4],"subtypes":["Snake"],"supertypes":[]}}}}"#
    );
    FaceRec {
        oracle_id: id.into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(body.as_bytes()).expect("card json"),
    }
}

/// The two flags of the one permission a face lowers to.
fn flags(f: &FaceRec) -> (bool, bool) {
    let l = lower::lower(f).expect("lowers");
    let [Ability::Static(s)] = l.abilities.as_slice() else {
        panic!("one static: {:?}", l.abilities);
    };
    match s.changes.as_slice() {
        [Change::PlayFromTop { any_mana_type, any_colour, .. }] => (*any_mana_type, *any_colour),
        other => panic!("one top permission: {other:?}"),
    }
}

/// The named card's `AnyColor` is read as any type; the same reading of another
/// id stays any colour, and the two lower to different permissions.
#[test]
fn the_named_card_is_any_type_and_others_are_not() {
    let f = card(NAMED, "AnyColor");
    let fixed = anytype::fix(&f).expect("one spend").expect("corrected");
    assert_eq!(fixed.card, card(NAMED, "AnyType").card);
    assert_eq!(flags(&f), (true, false), "lowered through the correction");
    assert!(anytype::fix(&card(OTHER, "AnyColor")).unwrap().is_none());
    assert_eq!(flags(&card(OTHER, "AnyColor")), (false, true), "any colour stays apart");
    assert!(anytype::fix(&card(NAMED, "AnyType")).unwrap().is_none(), "a right reading stays");
}

/// The pool's `spend_as` readings by kind; the named card reads any type.
#[test]
fn pool_counts_spend_as_by_kind() {
    let Some(dir) = gx_front::ogram::default_dir() else {
        println!("anytype: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let rel = gx_front::ogram::Release::open(&dir).expect("pinned release");
    let (mut colour, mut kind, mut named) = (0, 0, 0);
    rel.faces(|f, _| {
        let abs = f.card.get("abilities");
        let c = abs.map_or(0, |a| anytype::count(a, "AnyColor"));
        colour += c;
        kind += abs.map_or(0, |a| anytype::count(a, "AnyType"));
        named += usize::from(c > 0 && anytype::MISREAD.contains(&f.oracle_id.as_str()));
    })
    .expect("faces");
    // From g0.22.4 the data reads the named card as any type: the correction is inert.
    assert_eq!(named, 0, "the data misreads the named card again");
    assert_eq!((colour, kind), (COLOUR, TYPE), "the pinned release's spend_as readings moved");
}

/// `spend_as` nodes of each kind in the pinned release's faces.
const COLOUR: usize = 48;
const TYPE: usize = 43;
