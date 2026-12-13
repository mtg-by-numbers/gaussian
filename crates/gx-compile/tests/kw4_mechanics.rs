//! Real evolve, undying and persist cards lower and compile (CR 702.100a,
//! 702.93a, 702.79a): the cards the scenarios name, and every lowered card
//! naming one of these mechanics. Prints `kw4: <mechanic> compiled <n> refused
//! <m>` and the refusals, kind names only. A refusal fails the test, except a
//! card's other ability: an undying or persist card that refuses must compile
//! with its return trigger alone, and a plot card (CR 702.170a) with its plot
//! keyword alone.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile_card;
use gx_front::{lower, ogram};
use gx_ir::card::Card;
use std::collections::BTreeMap;

/// The scenario cards by Oracle id: evolve.
const SCENARIO_CARDS: [&str; 3] = [
    "4061572b-b7ff-4d06-9f71-9e66e064593d",
    UNDYING_CARD,
    PERSIST_CARD,
];

/// The undying scenario's card (a 1/1 with undying alone).
const UNDYING_CARD: &str = "8b492764-10b6-4506-be11-22daa9220a91";
/// The persist scenario's card (a 2/2 with persist alone).
const PERSIST_CARD: &str = "27faa94b-c7a7-45e7-8630-80126fab74ba";

/// Whether `a` is the return trigger of undying or persist.
fn returns(a: &gx_ir::ability::Ability) -> bool {
    matches!(a, gx_ir::ability::Ability::Triggered { body, .. }
        if body.effects.iter().any(|e| matches!(e, gx_ir::effect::Effect::PutWithCounter { .. })))
}

/// Whether `a` is mechanic `m`'s own ability: plot's keyword (CR 702.170a),
/// else the return trigger of undying or persist.
fn own(m: &str, a: &gx_ir::ability::Ability) -> bool {
    if m == "Plot" {
        return matches!(
            a,
            gx_ir::ability::Ability::Keyword(gx_ir::keyword::Keyword::Plot(_))
        );
    }
    returns(a)
}

/// The mechanics `gx_front::lower::mech::kw3::kw4` lowers.
const MECHANICS_N: usize = gx_front::lower::mech::kw3::kw4::MECHANICS.len();

#[test]
fn real_keyword_trigger_cards_compile() {
    let Some(dir) = ogram::default_dir() else {
        panic!("{}", ogram::ABSENT);
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let mut tally: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let mut refusals: BTreeMap<String, usize> = BTreeMap::new();
    for l in cards.iter() {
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
            Err(k) if *m != "Evolve" => {
                e.1 += 1;
                println!("kw4: other ability {k}");
                let mut alone = l.card.clone();
                alone.abilities.retain(|a| own(m, a));
                // A spell that only grants the mechanic ("any number of target
                // creatures gain persist", CR 601.2c) has none of its own.
                if alone.abilities.is_empty() {
                    continue;
                }
                assert_eq!(alone.abilities.len(), 1, "{m}: one ability of its own");
                if let Err(k) = compile_card(&[&alone], l.layout, &st) {
                    *refusals.entry(k).or_default() += 1;
                }
            }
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
