//! An ability that works in the command zone alone (CR 113.6b, 903.6) or a
//! cost reduction that works there or on the battlefield compiles: a trigger
//! to a row marked `COMMAND_ALONE`, an activated ability to a row whose zone is
//! the command zone's bit, a reduction to a cost row flagged `COMMAND` and
//! `OTHER`. The real cards by Oracle id; no card text.

gx_alloc::install!();

use gx_compile::cycling::{COMMAND, COMMAND_ALONE};
use gx_compile::filter::Subtypes;
use gx_compile::layout::{Row, compile_card};
use gx_front::{lower, ogram};
use gx_prog::costmod::flag;

const TRIGGER: &str = "620ff5f2-7d3f-467f-943d-3b62c2135023";
const REDUCER: &str = "87b22b09-4f6d-4bc5-9cfc-663e4c7c6981";
const PUTTER: &str = "afa49a09-146f-4439-850e-dd1938c93cef";

/// The compiled rows of the real card `id`.
fn rows(id: &str) -> Vec<Row> {
    let Some(dir) = ogram::default_dir() else {
        panic!("{}", ogram::ABSENT);
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let l = cards
        .iter()
        .find(|l| l.oracle_id == id)
        .unwrap_or_else(|| {
            let why = lower::verdicts_shared(&rel).ok().and_then(|v| v.get(id).cloned());
            panic!("{id} lowers: {why:?}")
        });
    compile_card(&[&l.card], l.layout, &Subtypes::default())
        .unwrap_or_else(|e| panic!("{id} compiles: {e}"))
}

/// One trigger works in the command zone alone; the others stay on the battlefield.
#[test]
fn a_trigger_of_the_command_zone_alone_is_marked() {
    let rows = rows(TRIGGER);
    let zones: Vec<u8> = rows.iter().flat_map(|r| r.triggers.iter().map(|t| t.zone)).collect();
    assert_eq!(zones.iter().filter(|&&z| z == COMMAND_ALONE).count(), 1);
    assert!(zones.iter().all(|&z| z == 0 || z == COMMAND_ALONE));
}

/// The activated ability's row works from the command zone and nowhere else.
#[test]
fn an_activated_ability_of_the_command_zone_alone_has_only_that_zone() {
    let rows = rows(PUTTER);
    let zones: Vec<u8> = rows.iter().flat_map(|r| r.abilities.iter().map(|a| a.zone)).collect();
    assert_eq!(zones, [COMMAND]);
}

/// The reduction is one cost row that works from both zones and spares its own card.
#[test]
fn a_cost_reduction_of_both_zones_is_flagged() {
    let rows = rows(REDUCER);
    let mods: Vec<u16> = rows.iter().flat_map(|r| r.cost_mods.mods.iter().map(|m| m.flags)).collect();
    assert_eq!(mods.len(), 1);
    assert_eq!(mods[0] & (flag::COMMAND | flag::OTHER), flag::COMMAND | flag::OTHER);
    assert_eq!(mods[0] & flag::INCREASE, 0);
}
