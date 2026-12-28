//! Two-faced cards lower as whole cards (CR 712.1, 712.6): a transform or
//! modal double-faced card is judged on both faces and carries its back face
//! in `Lowered::faces`; a colour indicator lowers (CR 204.2); every other
//! multi-face layout keeps its one layout refusal.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::card::Layout;
use gx_front::ir::filter::CardType;
use gx_front::lower::{self, index::Index};
use gx_front::ogram::{self, Release};

/// A modal double-faced card whose back face is a land (CR 712.1).
const MODAL: &str = "0bb73c07-0220-4ba9-8d85-3c357c223833";
/// A transforming card whose back face has a red colour indicator (CR 204.2).
const SIEGE: &str = "2d125ef5-074c-44eb-a1d0-c308d48bfbc2";
/// A transforming card whose back face has two colours in its indicator.
const TWO_COLOURS: &str = "a9855326-8958-4b03-b81b-1f9e4d1335b1";

/// A transforming card with daybound and nightbound (CR 702.145), which lower
/// as the face's entry row, and not refused on its layout.
const DAYBOUND: &str = "10be1b27-bc9f-4c6e-ac85-f1fa8b2a34d6";
/// A flip card (CR 710): still one layout refusal.
const FLIP: &str = "1373fa8d-0a39-4451-a482-ce2071438dc8";

const RED: u8 = 1 << 3;

fn release() -> Option<Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("two_faced: SKIP: {}", ogram::ABSENT);
        return None;
    };
    Some(Release::open(&dir).expect("the pinned release checks"))
}

fn lowered(rel: &Release, id: &str) -> lower::Lowered {
    lower::cached_shared(rel)
        .expect("census")
        .iter()
        .find(|l| l.oracle_id == id)
        .cloned()
        .unwrap_or_else(|| panic!("{id} lowers"))
}

fn indicator(c: &gx_front::ir::card::Card) -> Option<u8> {
    c.abilities.iter().find_map(|a| match a {
        Ability::ColourIndicator(b) => Some(*b),
        _ => None,
    })
}

#[test]
fn a_modal_card_lowers_with_a_land_back_face() {
    let Some(rel) = release() else { return };
    let l = lowered(&rel, MODAL);
    // CR 712.1: the two faces of a modal double-faced card.
    assert_eq!(l.layout, Layout::Modal);
    assert_eq!(l.faces.len(), 1);
    assert!(l.faces[0].is(CardType::Land), "the back face is a land");
}

#[test]
fn a_transforming_card_lowers_with_its_colour_indicator() {
    let Some(rel) = release() else { return };
    let l = lowered(&rel, SIEGE);
    // CR 712.1, 204.2.
    assert_eq!(l.layout, Layout::Transforming);
    assert_eq!(l.faces.len(), 1);
    assert_eq!(indicator(&l.faces[0]), Some(RED));
    assert_eq!(indicator(&l.card), None, "the front face has no indicator");
    let two = lowered(&rel, TWO_COLOURS);
    assert_eq!(indicator(&two.faces[0]).map(u8::count_ones), Some(2));
}

#[test]
fn the_cache_round_trips_a_two_faced_card() {
    let Some(rel) = release() else { return };
    let want = lowered(&rel, MODAL);
    // The census wrote the cache; the index reads it back from disk (CR 712.1).
    let idx = Index::open(&rel).expect("index");
    let got = idx.lower_one(MODAL).expect("read").expect("indexed");
    assert_eq!(got.layout, Layout::Modal);
    assert_eq!(got.card, want.card);
    assert_eq!(got.faces, want.faces);
    assert_eq!(got.kinds, want.kinds);
}

#[test]
fn a_transform_card_with_day_and_night_lowers() {
    let Some(rel) = release() else { return };
    let v = lower::verdicts_shared(&rel).expect("verdicts");
    let ks = &v[DAYBOUND];
    // CR 702.145a: both keywords lower; the card refuses on neither them nor its layout.
    assert!(ks.iter().all(|k| !k.contains("ybound")), "{ks:?}");
    assert!(ks.iter().all(|k| !k.contains("ightbound")), "{ks:?}");
    assert!(ks.iter().all(|k| !k.starts_with("Layout::")), "{ks:?}");
}

#[test]
fn the_lower_half_of_a_flip_card_has_the_cost_of_the_card() {
    let Some(rel) = release() else { return };
    let l = lowered(&rel, FLIP);
    // CR 710.1, 710.1c: two halves on one side, and flipping changes neither cost nor colour.
    assert_eq!(l.layout, Layout::Flip);
    assert_eq!(l.faces.len(), 1);
    assert!(l.card.cost.is_some());
    assert_eq!(l.faces[0].cost, l.card.cost);
}

#[test]
fn two_faced_cards_lower_over_the_release() {
    let Some(rel) = release() else { return };
    let cards = lower::cached_shared(&rel).expect("census");
    let n = |l| cards.iter().filter(|c| c.layout == l).count();
    println!(
        "two_faced: lowered Transforming {} Modal {}",
        n(Layout::Transforming),
        n(Layout::Modal)
    );
    assert!(n(Layout::Transforming) > 0 && n(Layout::Modal) > 0);
    // Flip, Adventure, Omen, prepare, split and Room cards carry faces too (CR 710.1, 716.1, 721.1, 723.1, 709).
    assert!(cards.iter().all(|c| !c.faces.is_empty()
        == matches!(
            c.layout,
            Layout::Transforming
                | Layout::Flip
                | Layout::Modal
                | Layout::Adventure
                | Layout::Omen
                | Layout::Prepare
                | Layout::Split
                | Layout::Room
        )));
}
