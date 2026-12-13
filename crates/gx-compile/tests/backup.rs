//! Real Backup cards (CR 702.165a-d, 611.2a, 611.2c) compile: a keyword-only one, and
//! one that grants a triggered ability, whose Backup trigger's effect table names a
//! `GrantTrigger` row appended after the card's own triggers (CR 113.10).

gx_alloc::install!();

use gx_compile::effects::Rows;
use gx_compile::filter::Subtypes;
use gx_compile::layout::compile_card;
use gx_compile::statics::Op;
use gx_front::{lower, ogram};
use gx_ir::card::Card;

const KEYWORD_ONLY: &str = "79c90a68-1c31-4e16-be53-1304132da80f";

#[test]
fn a_keyword_only_backup_card_compiles() {
    let dir = ogram::default_dir().expect(ogram::ABSENT);
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let l = cards
        .iter()
        .find(|l| l.oracle_id == KEYWORD_ONLY)
        .expect("lowers");
    let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    let rows = compile_card(&faces, l.layout, &Subtypes::default()).expect("the card compiles");
    assert_eq!(rows.len(), 1);
}

const WITH_TRIGGERED: &str = "d6c7d7a6-2d38-4c06-ab83-bee9cc18de52";

/// CR 702.165a, 113.10, 702.165c: the Backup trigger's effect table holds a
/// `GrantTrigger(own + k)` and that row is a copy of the printed trigger (702.165d).
#[test]
fn a_backup_card_granting_a_trigger_compiles() {
    let dir = ogram::default_dir().expect(ogram::ABSENT);
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let l = cards
        .iter()
        .find(|l| l.oracle_id == WITH_TRIGGERED)
        .expect("lowers");
    let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    let rows = compile_card(&faces, l.layout, &Subtypes::default()).expect("the card compiles");
    let row = &rows[0];
    let own = usize::from(row.own_triggers);
    assert!(row.triggers.len() > own, "a granted row was appended");
    let (t, k) = row
        .effects
        .triggers
        .iter()
        .enumerate()
        .find_map(|(t, tab)| {
            (0..=u8::MAX).find_map(|p| match Rows::part(tab, p).map(|x| x.op) {
                Some(Op::GrantTrigger(k)) => Some((t, usize::from(k))),
                _ => None,
            })
        })
        .expect("the Backup trigger grants a trigger");
    assert!(t < own, "the grant sits in a printed trigger");
    assert!(k >= own, "the granted row is past the printed ones");
    let printed: Vec<_> = row.triggers[..own].iter().map(|x| x.on).collect();
    assert!(
        printed.contains(&row.triggers[k].on),
        "the granted row's event {:?} is a printed trigger's {printed:?}",
        row.triggers[k].on
    );
}
