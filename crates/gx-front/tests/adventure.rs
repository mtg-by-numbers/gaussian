//! Adventure cards lower as whole cards (CR 716.1): face 0 the creature or
//! land, the inset in `Lowered::faces`; an Omen (CR 721.1) lowers the same
//! way as `Layout::Omen`.

gx_alloc::install!();

use gx_front::ir::card::Layout;
use gx_front::lower::{self, index::Index};
use gx_front::ogram::{self, Release};

/// A creature with a sorcery inset.
const ADVENTURER: &str = "04fbb7aa-0dd4-4ac6-837d-822227fb6356";
/// An Adventure card whose main face is a land.
const LAND: &str = "4cc014f3-05e0-442e-9dee-03eab1aa65a3";
/// An Omen card (CR 721.1).
const OMEN: &str = "1fc31651-70fe-4a58-9b7e-7359510bba51";

fn release() -> Option<Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("adventure: SKIP: {}", ogram::ABSENT);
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
fn an_adventurer_lowers_with_its_inset() {
    let Some(rel) = release() else { return };
    for id in [ADVENTURER, LAND] {
        let l = lowered(&rel, id);
        assert_eq!(l.layout, Layout::Adventure);
        assert_eq!(l.faces.len(), 1);
        assert!(l.faces[0].subtypes.iter().any(|s| s == "Adventure"));
    }
}

#[test]
fn an_omen_lowers_with_its_inset() {
    let Some(rel) = release() else { return };
    let l = lowered(&rel, OMEN);
    assert_eq!(l.layout, Layout::Omen);
    assert_eq!(l.faces.len(), 1);
    assert!(l.faces[0].subtypes.iter().any(|s| s == "Omen"));
}

#[test]
fn the_cache_round_trips_an_adventure_card() {
    let Some(rel) = release() else { return };
    let want = lowered(&rel, ADVENTURER);
    let idx = Index::open(&rel).expect("index");
    let got = idx.lower_one(ADVENTURER).expect("read").expect("indexed");
    assert_eq!(got.layout, Layout::Adventure);
    assert_eq!(got.card, want.card);
    assert_eq!(got.faces, want.faces);
    assert_eq!(got.kinds, want.kinds);
}

#[test]
fn adventure_cards_lower_over_the_release() {
    let Some(rel) = release() else { return };
    let cards = lower::cached_shared(&rel).expect("census");
    let n = cards
        .iter()
        .filter(|c| c.layout == Layout::Adventure)
        .count();
    println!("adventure: lowered Adventure {n}");
    assert!(n > 0);
}
