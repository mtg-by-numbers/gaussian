//! Real evolve cards lower and compile (CR 702.100a):
//! the cards the scenarios name, and every lowered card naming one of these
//! mechanics. Prints `kw4: <mechanic> compiled <n> refused <m>` and the
//! refusals, kind names only; a refusal fails the test.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile_card;
use gx_front::{lower, ogram};
use gx_ir::card::Card;
use std::collections::BTreeMap;

/// The scenario cards by Oracle id: evolve.
const SCENARIO_CARDS: [&str; 1] = ["4061572b-b7ff-4d06-9f71-9e66e064593d"];

/// The mechanics `gx_front::lower::mech::kw3::kw4` lowers.
const MECHANICS_N: usize = gx_front::lower::mech::kw3::kw4::MECHANICS.len();

#[test]
fn real_keyword_trigger_cards_compile() {
    let Some(dir) = ogram::default_dir() else {
        panic!("{}", ogram::ABSENT);
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let mut tally: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let mut refusals: BTreeMap<String, usize> = BTreeMap::new();
    for l in &cards {
        let Some(m) = gx_front::lower::mech::kw3::kw4::MECHANICS
            .iter()
            .find(|m| l.kinds.contains(&format!("Mechanic::{m}")))
        else {
            continue;
        };
        let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        let e = tally.entry(m).or_default();
        match compile_card(&faces, l.layout, &st) {
            Ok(_) => e.0 += 1,
            Err(k) => {
                e.1 += 1;
                *refusals.entry(k).or_default() += 1;
            }
        }
    }
    for (m, (ok, no)) in &tally {
        println!("kw4: {m} compiled {ok} refused {no}");
    }
    for (k, n) in &refusals {
        println!("kw4: refusal {k}\t{n}");
    }
    assert!(
        refusals.is_empty(),
        "every lowered card compiles: {refusals:?}"
    );
    assert_eq!(
        tally.len(),
        MECHANICS_N,
        "each mechanic names a lowered card"
    );
    for id in SCENARIO_CARDS {
        let l = cards
            .iter()
            .find(|l| l.oracle_id == id)
            .unwrap_or_else(|| panic!("{id} lowers"));
        let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        compile_card(&faces, l.layout, &st).unwrap_or_else(|e| panic!("{id} compiles: {e}"));
    }
}
