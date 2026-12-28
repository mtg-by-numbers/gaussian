//! "Its owner puts it on the top or bottom of their library" through the
//! census (`lower::judge`; CR 401.4, 400.3).
//!
//! The release names the choice by `position: { TopOrBottom: { chooser:
//! Owners } }` on a plain library destination in the default order; it lowers
//! to `Destination::LibraryTopOrBottom`, and with the ability's controller as the chooser
//! to `Destination::LibraryTopOrBottomYours`. Any other chooser, or an order other
//! than the default, keeps its refusal by name.
//!
//! The card is the release's own JSON of an instant, without its name.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

/// An instant: target creature, its owner puts it on the top or bottom of
/// their library.
const CARD: &str = r#"{"abilities":[{"args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":"Creature","kind":"CardType"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}]},"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"Library":{"arrival":{"counters":[],"states":[]},"order":"DestinationDefault","position":{"TopOrBottom":{"chooser":"Owners"}}}},"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":4294967295},"kind":"Effect"}]}},"kind":"Spell"}],"characteristics":{"card_types":["Instant"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":3},{"Color":"Blue"}],"power_toughness":null,"subtypes":[],"supertypes":[]}}"#;

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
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
    }
}

/// The census verdict of the card `json`, `None` with no release.
fn judge(json: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("top_or_bottom: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(json)))
}

/// `card` with its one `from` text replaced by `to`.
fn edited(card: &str, from: &str, to: &str) -> String {
    assert_eq!(card.matches(from).count(), 1, "{from} is in the card once");
    card.replace(from, to)
}

/// CR 401.4, 400.3: one target moved to the library at its owner's choice.
#[test]
fn the_owner_chooses_top_or_bottom_of_one_target() {
    let Some(r) = judge(CARD) else {
        return;
    };
    let l = r.expect("the move lowers through the census");
    let s = format!("{:?}", l.card.abilities);
    assert!(
        s.contains("Move(One(Target(0)), LibraryTopOrBottom)"),
        "{s}"
    );
}

/// Another chooser keeps its refusal by name.
#[test]
fn another_chooser_refuses() {
    let card = edited(CARD, r#""chooser":"Owners""#, r#""chooser":"Controller""#);
    let Some(r) = judge(&card) else {
        return;
    };
    let e = r.expect_err("a chooser that is not the owners refuses");
    assert!(!e.is_empty(), "{e:?}");
}

/// A destination arriving in another order keeps its refusal.
#[test]
fn another_order_refuses() {
    let card = edited(CARD, r#""DestinationDefault""#, r#""Random""#);
    let Some(r) = judge(&card) else {
        return;
    };
    assert!(r.is_err(), "an order of its own refuses");
}

/// CR 608.2d: "on your choice of the top or bottom" is the controller's choice.
#[test]
fn the_controller_chooses_top_or_bottom() {
    let you = r#""chooser":{"Players":{"args":{"kind":"AbilityController"},"kind":"One"}}"#;
    let Some(r) = judge(&edited(CARD, r#""chooser":"Owners""#, you)) else {
        return;
    };
    let s = format!("{:?}", r.expect("lowers").card.abilities);
    assert!(s.contains("LibraryTopOrBottomYours"), "{s}");
}

/// CR 401.7, 608.2h: "beneath the top X cards" binds the number, then moves; one that is no "that many and one"
/// refuses.
#[test]
fn beneath_a_counted_number_of_cards_binds_it_first() {
    let at = r#"{"TopOrBottom":{"chooser":"Owners"}}"#;
    let sum = |n: u32| {
        format!(
            r#"{{"FromTop":{{"kind":"Add","args":[{{"kind":"AnnouncedX"}},{{"kind":"Constant","args":{n}}}]}}}}"#
        )
    };
    let Some(r) = judge(&edited(CARD, at, &sum(1))) else {
        return;
    };
    let s = format!("{:?}", r.expect("lowers").card.abilities);
    assert!(
        s.contains("BindValue(254, X), Move(One(Target(0)), LibraryBeneath(254))"),
        "{s}"
    );
    let r = judge(&edited(CARD, at, &sum(2))).expect("a release");
    assert!(r.is_err(), "two more than X is another place");
}
