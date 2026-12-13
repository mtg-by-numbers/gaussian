//! Prepare cards lower as whole cards (CR 723.1): face 0 the main face, the
//! prepare spell in `Lowered::faces`; "becomes prepared" lowers to
//! `Effect::Prepare` (CR 723.3a). Real faces of the pinned release (skips,
//! saying so, without it).

gx_alloc::install!();

use gx_front::ir::card::Layout;
use gx_front::lower::{self, index::Index};
use gx_front::ogram::{self, Release};

/// A creature whose triggered ability makes it prepared; its spell is a sorcery.
const COLLECTOR: &str = "84bb960c-c34e-4979-8c0f-893c85cee27d";

fn release() -> Option<Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("prepare_cards: SKIP: {}", ogram::ABSENT);
        return None;
    };
    Some(Release::open(&dir).expect("the pinned release checks"))
}

#[test]
fn a_prepare_card_lowers_with_its_prepare_spell() {
    let Some(rel) = release() else { return };
    let cards = lower::cached_shared(&rel).expect("census");
    let l = cards
        .iter()
        .find(|l| l.oracle_id == COLLECTOR)
        .cloned()
        .expect("a prepare card lowers");
    assert_eq!(l.layout, Layout::Prepare);
    assert_eq!(l.faces.len(), 1);
    assert!(
        format!("{:?}", l.faces[0].types).contains("Sorcery"),
        "the second face is the prepare spell"
    );
    // CR 723.3a: "becomes prepared" with the source as its object.
    assert!(
        format!("{:?}", l.card.abilities).contains("Prepare(One(Source))"),
        "{:?}",
        l.card.abilities
    );
}

#[test]
fn the_cache_round_trips_a_prepare_card() {
    let Some(rel) = release() else { return };
    let want = lower::cached_shared(&rel)
        .expect("census")
        .iter()
        .find(|l| l.oracle_id == COLLECTOR)
        .cloned()
        .expect("lowers");
    let idx = Index::open(&rel).expect("index");
    let got = idx.lower_one(COLLECTOR).expect("read").expect("indexed");
    assert_eq!(got.layout, Layout::Prepare);
    assert_eq!(got.card, want.card);
    assert_eq!(got.faces, want.faces);
}

#[test]
fn prepare_cards_lower_over_the_release() {
    let Some(rel) = release() else { return };
    let n = lower::cached_shared(&rel)
        .expect("census")
        .iter()
        .filter(|c| c.layout == Layout::Prepare)
        .count();
    println!("prepare_cards: lowered Prepare {n}");
    assert!(n > 0);
}

/// A creature whose own ability makes it enter prepared.
const EATER: &str = "02125db4-4507-467a-ac0c-406de2c7d533";

#[test]
fn an_enters_prepared_card_lowers_to_the_entry_ability() {
    let Some(rel) = release() else { return };
    let l = lower::cached_shared(&rel)
        .expect("census")
        .iter()
        .find(|l| l.oracle_id == EATER)
        .cloned()
        .expect("an enters-prepared card lowers");
    assert_eq!(l.layout, Layout::Prepare);
    // CR 723.3a, 614.1c.
    assert!(
        format!("{:?}", l.card.abilities).contains("EntersPrepared"),
        "{:?}",
        l.card.abilities
    );
}
