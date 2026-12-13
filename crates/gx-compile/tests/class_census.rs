//! Class enchantments with level-up triggers compile through the census
//! dispatch path (CR 717.2a, 603.2). Skips, saying so, when the release is
//! absent.

gx_alloc::install!();

use gx_compile::case::CaseBar;
use gx_compile::class::ClassBar;
use gx_compile::filter::Subtypes;
use gx_compile::layout::compile_lowered;
use gx_front::{lower, ogram};
use gx_ir::card::Card;
use gx_prog::spell::On;

/// One of the pool's Class cards whose lowered face carries a level trigger.
const CLASS_WITH_LEVEL_TRIGGER: &str = "00c1788d-c52f-4839-9cd8-11fb86c418b6";

#[test]
fn class_with_level_trigger_compiles_through_census_dispatch() {
    let Some(dir) = ogram::default_dir() else {
        println!("class_census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let l = cards
        .iter()
        .find(|l| l.oracle_id == CLASS_WITH_LEVEL_TRIGGER)
        .expect("the Class card lowers");
    assert!(!l.levels.is_empty(), "the Class card carries level bars");
    let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    let levels: Vec<ClassBar> = l
        .levels
        .iter()
        .map(|lv| ClassBar {
            cost: lv.cost,
            first: lv.first,
        })
        .collect();
    let case = l.case.map(|m| CaseBar {
        to_solve: m.to_solve,
        solved_first: m.solved_first,
    });
    let rows = compile_lowered(&faces, l.layout, &levels, case, &Subtypes::default())
        .expect("the Class card compiles through census dispatch");
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert!(row.class.is_some(), "Class rows are recorded");
    assert!(
        row.triggers.iter().any(|t| t.on == On::ClassLevel),
        "level trigger compiles to On::ClassLevel"
    );
}
