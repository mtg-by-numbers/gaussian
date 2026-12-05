//! A keyword-only Backup card (CR 702.165a, 611.2a, 611.2c) compiles.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile_card;
use gx_front::{lower, ogram};
use gx_ir::card::Card;

const KEYWORD_ONLY: &str = "79c90a68-1c31-4e16-be53-1304132da80f";

#[test]
fn a_keyword_only_backup_card_compiles() {
    let dir = ogram::default_dir().expect(ogram::ABSENT);
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached(&rel).expect("the faces decode");
    let l = cards
        .iter()
        .find(|l| l.oracle_id == KEYWORD_ONLY)
        .expect("lowers");
    let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    let rows = compile_card(&faces, l.layout, &Subtypes::default()).expect("the card compiles");
    assert_eq!(rows.len(), 1);
}
