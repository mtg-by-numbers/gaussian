//! Split cards lower as whole cards (CR 709): face 0 combines the halves
//! (CR 709.4), the halves ride in `Lowered::faces`; a Room (CR 709.5) lowers
//! the same way as `Layout::Room`.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::card::Layout;
use gx_front::ir::filter::CardType;
use gx_front::lower::{self, index::Index};
use gx_front::ogram::{self, Release};

/// An instant/instant split card.
const INSTANTS: &str = "087018b6-6355-4534-9a35-9336b4b7fccc";
/// An instant/sorcery split card.
const MIXED: &str = "19053c47-97ce-4a25-a92c-1f4061e85bf3";
/// A Room (CR 709.5).
const ROOM: &str = "f7574379-d10e-4bbf-b0b1-13feee753d8b";

fn release() -> Option<Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("split: SKIP: {}", ogram::ABSENT);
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

#[test]
fn a_split_card_combines_its_halves_in_face_zero() {
    let Some(rel) = release() else { return };
    let l = lowered(&rel, INSTANTS);
    assert_eq!(l.layout, Layout::Split);
    assert_eq!(l.faces.len(), 2);
    // CR 709.4b: the combined mana cost is the sum of the halves'.
    let sum = |f: fn(&gx_front::ir::cost::ManaCost) -> u32| {
        l.faces
            .iter()
            .map(|h| h.cost.as_ref().map_or(0, f))
            .sum::<u32>()
    };
    let c = l.card.cost.as_ref().expect("a combined cost");
    assert_eq!(u32::from(c.generic), sum(|m| u32::from(m.generic)));
    assert_eq!(u32::from(c.value()), sum(|m| u32::from(m.value())));
    // CR 709.4a: both halves' types; 709.3: a half's spell is its own.
    assert!(l.card.is(CardType::Instant));
    assert!(l.card.pt.is_none());
    assert!(
        !l.card
            .abilities
            .iter()
            .any(|a| matches!(a, Ability::Spell(_)))
    );
    assert!(
        l.faces
            .iter()
            .all(|h| h.abilities.iter().any(|a| matches!(a, Ability::Spell(_))))
    );
}

#[test]
fn a_mixed_split_card_has_both_types() {
    let Some(rel) = release() else { return };
    let l = lowered(&rel, MIXED);
    assert_eq!(l.layout, Layout::Split);
    assert!(l.card.is(CardType::Instant) && l.card.is(CardType::Sorcery));
}

#[test]
fn a_room_lowers_as_two_enchantment_halves() {
    let Some(rel) = release() else { return };
    let l = lowered(&rel, ROOM);
    assert_eq!(l.layout, Layout::Room);
    assert_eq!(l.faces.len(), 2);
    assert!(l.card.is(CardType::Enchantment));
    assert!(l.faces.iter().all(|h| h.is(CardType::Enchantment)));
    let m = l.card.cost.expect("a combined cost");
    assert_eq!((m.generic, m.pips[0]), (3, 2));
}

#[test]
fn the_cache_round_trips_a_split_card() {
    let Some(rel) = release() else { return };
    let want = lowered(&rel, INSTANTS);
    let idx = Index::open(&rel).expect("index");
    let got = idx.lower_one(INSTANTS).expect("read").expect("indexed");
    assert_eq!(got.layout, Layout::Split);
    assert_eq!(got.card, want.card);
    assert_eq!(got.faces, want.faces);
    assert_eq!(got.kinds, want.kinds);
    assert_eq!(got.name, want.name);
}

#[test]
fn split_cards_lower_over_the_release() {
    let Some(rel) = release() else { return };
    let cards = lower::cached_shared(&rel).expect("census");
    let n = cards.iter().filter(|c| c.layout == Layout::Split).count();
    println!("split: lowered Split {n}");
    assert!(n > 0);
}
